//! Reading the Electron app's data for the import (PLAN D10,
//! docs/rewrite/ELECTRON-DATA.md). Read-only: nothing here writes, renames or
//! locks a file in Electron's folder.
//!
//! 1. `<userData>/electron-export.json` (written by the Electron app) when
//!    present and valid;
//! 2. otherwise `<userData>/Local Storage/leveldb`, **copied to a temp dir
//!    first** (without its `LOCK`), so a running Electron's live database is
//!    never opened, locked or modified; the copy is read with `rusty-leveldb`
//!    (opening a LevelDB writes to it — recovery, a new log — which only ever
//!    touches the copy) and deleted afterwards.

use std::path::{Path, PathBuf};
use std::time::SystemTime;
use studio_core::electron_data::{collect_entries, parse_export, SourceKind, Values, EXPORT_FILE, ORIGIN};

/// Electron's userData folder: macOS `~/Library/Application Support/agent-studio`,
/// Linux `$XDG_CONFIG_HOME/agent-studio` (default `~/.config`) — pinned to
/// `agent-studio` by the Electron app (PLAN §2.4).
pub fn default_user_data_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    if cfg!(target_os = "macos") {
        return Some(home.join("Library/Application Support/agent-studio"));
    }
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config"));
    Some(base.join("agent-studio"))
}

pub fn export_path(dir: &Path) -> PathBuf {
    dir.join(EXPORT_FILE)
}

pub fn leveldb_path(dir: &Path) -> PathBuf {
    dir.join("Local Storage").join("leveldb")
}

/// One read of the Electron data and where it came from.
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    pub kind: SourceKind,
    pub path: PathBuf,
    pub values: Values,
}

/// A cheap "did the source change" stamp: the newest mtime and the total size
/// of the export file or the LevelDB folder's files (None = no source).
pub fn source_stamp(dir: &Path) -> Option<(SystemTime, u64)> {
    let stat = |p: &Path| std::fs::metadata(p).ok().map(|m| (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len()));
    if let Some(s) = stat(&export_path(dir)) {
        return Some(s);
    }
    let rd = std::fs::read_dir(leveldb_path(dir)).ok()?;
    let mut newest = SystemTime::UNIX_EPOCH;
    let mut total = 0;
    for e in rd.flatten() {
        if let Some((t, n)) = stat(&e.path()) {
            newest = newest.max(t);
            total += n;
        }
    }
    Some((newest, total))
}

/// Reads the Electron data under `dir` (its userData folder). Ok(None) when
/// neither source exists; an unreadable export falls back to the LevelDB.
pub fn read(dir: &Path) -> Result<Option<Read>, String> {
    let export = export_path(dir);
    let mut export_err = None;
    if let Ok(text) = std::fs::read_to_string(&export) {
        match parse_export(&text) {
            Ok(values) => return Ok(Some(Read { kind: SourceKind::Export, path: export, values })),
            Err(e) => export_err = Some(format!("{}: {e}", export.display())),
        }
    }
    let ldb = leveldb_path(dir);
    if !ldb.is_dir() {
        return match export_err {
            Some(e) => Err(e),
            None => Ok(None),
        };
    }
    let values = read_leveldb(&ldb)?;
    Ok(Some(Read { kind: SourceKind::LevelDb, path: ldb, values }))
}

/// The exported keys of the packaged origin from a Chromium localStorage
/// LevelDB folder, through a temp copy.
pub fn read_leveldb(ldb: &Path) -> Result<Values, String> {
    let tmp = TempDir::new()?;
    copy_db(ldb, &tmp.0)?;
    // Chromium's localStorage uses LevelDB's default bytewise comparator and
    // snappy, both rusty-leveldb's defaults.
    let opts = rusty_leveldb::Options { create_if_missing: false, ..Default::default() };
    let mut db = rusty_leveldb::DB::open(&tmp.0, opts).map_err(|e| format!("{}: {e}", ldb.display()))?;
    let mut it = db.new_iter().map_err(|e| e.to_string())?;
    let mut entries = Vec::new();
    while let Some((k, v)) = rusty_leveldb::LdbIterator::next(&mut it) {
        entries.push((k, v));
    }
    drop(it);
    let _ = db.close();
    Ok(collect_entries(entries.iter().map(|(k, v)| (k.as_slice(), v.as_slice())), ORIGIN))
}

/// Copies the database files (not `LOCK`, not the info logs) into `to`.
fn copy_db(from: &Path, to: &Path) -> Result<(), String> {
    let rd = std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))?;
    for e in rd.flatten() {
        let name = e.file_name();
        let n = name.to_string_lossy();
        if n == "LOCK" || n == "LOG" || n == "LOG.old" || !e.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        std::fs::copy(e.path(), to.join(&name)).map_err(|err| format!("copy {n}: {err}"))?;
    }
    Ok(())
}

/// A private temp folder, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Result<TempDir, String> {
        let nanos = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let p = std::env::temp_dir().join(format!("agent-studio-rs-ldb-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        Ok(TempDir(p))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_dir_goes_away() {
        let p = {
            let t = TempDir::new().unwrap();
            std::fs::write(t.0.join("x"), "1").unwrap();
            t.0.clone()
        };
        assert!(!p.exists());
    }
}
