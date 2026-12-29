//! The Electron data import's reader against fixtures: `tests/fixtures/electron-leveldb`
//! is the localStorage LevelDB of a throwaway Electron profile
//! (`make-electron-profile.cjs`: the first case of electron-export.json written
//! from a file:// page, plus overwrites, a removed key and non-export keys).
//! Never a real profile.

use serde_json::Value;
use std::path::{Path, PathBuf};
use studio_core::electron_data::{SourceKind, KEYS};

fn here() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn export_fixture() -> Value {
    let p = here().join("../../../docs/rewrite/fixtures/electron-export.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn fixture_ldb() -> PathBuf {
    here().join("tests/fixtures/electron-leveldb")
}

/// A scratch folder under the system temp dir, removed at the end.
struct Scratch(PathBuf);
impl Scratch {
    fn new(tag: &str) -> Scratch {
        let p = std::env::temp_dir().join(format!("ase-rs-electron-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Scratch(p)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn snapshot(dir: &Path) -> Vec<(String, Vec<u8>, std::time::SystemTime)> {
    let mut out: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| {
            (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap(), e.metadata().unwrap().modified().unwrap())
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        std::fs::copy(e.path(), to.join(e.file_name())).unwrap();
    }
}

#[test]
fn chromium_leveldb_gives_the_exported_values() {
    let before = snapshot(&fixture_ldb());
    let got = host::electron_data::read_leveldb(&fixture_ldb()).unwrap();
    let want = &export_fixture()["cases"][0]["expected"]["localStorage"];
    for k in KEYS {
        assert_eq!(got.get(k), want[k].as_str(), "{k}");
    }
    // Only the exported keys of the file:// origin (not other.*, not the removed one).
    assert_eq!(got.map.len(), KEYS.len());
    // The source folder is untouched: same files, bytes and times; no LOCK made.
    assert_eq!(snapshot(&fixture_ldb()), before);
}

#[test]
fn the_export_wins_and_a_bad_one_falls_back() {
    let s = Scratch::new("pref");
    copy_dir(&fixture_ldb(), &host::electron_data::leveldb_path(&s.0));
    // LevelDB only.
    let r = host::electron_data::read(&s.0).unwrap().unwrap();
    assert_eq!(r.kind, SourceKind::LevelDb);
    assert!(r.values.get("agent-studio.characters").unwrap().contains("mia-x1"));
    // A valid export is preferred.
    let export = &export_fixture()["cases"][2]["expected"];
    std::fs::write(host::electron_data::export_path(&s.0), export.to_string()).unwrap();
    let r = host::electron_data::read(&s.0).unwrap().unwrap();
    assert_eq!(r.kind, SourceKind::Export);
    assert!(r.values.get("agent-studio.characters").unwrap().contains("Tiếng Việt"));
    assert_eq!(r.values.app_version.as_deref(), Some("0.6.6"));
    // A broken export → the LevelDB again.
    std::fs::write(host::electron_data::export_path(&s.0), "{ half").unwrap();
    assert_eq!(host::electron_data::read(&s.0).unwrap().unwrap().kind, SourceKind::LevelDb);
    // Neither → nothing; a broken export alone → the error.
    let empty = Scratch::new("empty");
    assert_eq!(host::electron_data::read(&empty.0).unwrap(), None);
    assert_eq!(host::electron_data::source_stamp(&empty.0), None);
    std::fs::write(host::electron_data::export_path(&empty.0), "nope").unwrap();
    assert!(host::electron_data::read(&empty.0).is_err());
}

/// A long-lived profile has compacted, snappy-compressed tables besides the
/// log: build one with Chromium's key format and read it through the copy.
#[test]
fn compacted_tables_are_read() {
    let s = Scratch::new("tables");
    let ldb = host::electron_data::leveldb_path(&s.0);
    std::fs::create_dir_all(&ldb).unwrap();
    let key = |k: &str| [b"_file://\x00\x01".as_slice(), k.as_bytes()].concat();
    let latin1 = |v: &str| [b"\x01".as_slice(), v.as_bytes()].concat();
    let utf16 = |v: &str| [b"\x00".as_slice(), &v.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>()].concat();
    {
        // Small memtable → tables get written; compressor 1 = snappy (as Chromium's).
        let opts = rusty_leveldb::Options { write_buffer_size: 16 * 1024, compressor: 1, ..Default::default() };
        let mut db = rusty_leveldb::DB::open(&ldb, opts).unwrap();
        db.put(b"VERSION", b"1").unwrap();
        db.put(&key("agent-studio.captures"), &latin1("old")).unwrap();
        // Enough other origins' data to make real tables.
        for i in 0..3000 {
            db.put(format!("_http://localhost:5173\x00\x01k{i}").as_bytes(), &latin1(&"x".repeat(200))).unwrap();
        }
        db.flush().unwrap();
        db.put(&key("agent-studio.captures"), &latin1("new")).unwrap();
        db.put(&key("agent-studio.characters"), &utf16("Tiếng ⌘")).unwrap();
        db.flush().unwrap();
        db.put(&key("studio.colorTheme"), &latin1("dark-modern")).unwrap();
        db.delete(&key("studio.colorTheme")).unwrap();
        db.close().unwrap();
    }
    let tables = std::fs::read_dir(&ldb).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".ldb")).count();
    assert!(tables > 0, "expected table files");
    let got = host::electron_data::read_leveldb(&ldb).unwrap();
    assert_eq!(got.get("agent-studio.captures"), Some("new"));
    assert_eq!(got.get("agent-studio.characters"), Some("Tiếng ⌘"));
    assert_eq!(got.get("studio.colorTheme"), None);
    assert_eq!(got.map.len(), 2);
    assert!(host::electron_data::source_stamp(&s.0).is_some());
}
