//! P2-M2 shared fixtures: agents.json (AGENT-001…005, ACCT-001, CHAR-003/004,
//! SESS-006, NAV-004, UI-006) and electron-export.json (the Electron export,
//! read and merged by `studio_core::electron_data`; CHAR-007's import, PREF-005).

use serde_json::{json, Value};
use std::path::PathBuf;
use studio_core::agents::*;
use studio_core::characters::{Character, CharacterStore};
use studio_core::electron_data::{self as ed, merge, parse_export, read_values, RustData, Values};
use studio_core::session::SessionMeta;

fn fixture(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/rewrite/fixtures").join(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

fn each(name: &str, mut f: impl FnMut(&str, &[Value]) -> Value) -> usize {
    let fx = fixture(name);
    let cases = fx["cases"].as_array().unwrap();
    for c in cases {
        let got = f(c["fn"].as_str().unwrap(), c["args"].as_array().unwrap());
        assert_eq!(got, c["expected"], "{name}: {} / {}", c["fn"], c["name"]);
    }
    cases.len()
}

fn de<T: for<'de> serde::Deserialize<'de>>(v: &Value) -> T {
    serde_json::from_value(v.clone()).unwrap()
}

fn agent(v: &Value) -> Option<AgentInfo> {
    (!v.is_null()).then(|| de(v))
}

fn edit(v: &Value) -> AgentEdit {
    de(v)
}

fn session(v: &Value) -> SessionMeta {
    let mut v = v.clone();
    v["status"] = json!("running");
    v["createdAt"] = json!("");
    de(&v)
}

fn store(v: &Value) -> CharacterStore {
    CharacterStore { characters: de(&v["characters"]), assignments: de(&v["assignments"]) }
}

#[test]
fn agents_fixture() {
    let n = each("agents.json", |f, a| match f {
        "addFolder" => json!(add_folder(&de::<Vec<String>>(&a[0]), a[1].as_str().unwrap())),
        "settingsChanged" => json!(settings_changed(agent(&a[0]).as_ref(), &edit(&a[1]))),
        "settingsTexts" => json!(settings_texts(agent(&a[0]).as_ref(), a[1].as_str(), a[2].as_bool().unwrap())),
        "trashOf" => json!(a[0].as_array().unwrap().iter().map(|h| trash_of(h.as_str().unwrap())).collect::<Vec<_>>()),
        "deleteTexts" => json!(delete_texts(agent(&a[0]).as_ref(), a[1].as_str(), a[2].as_bool().unwrap())),
        "ipcError" => json!(a[0].as_array().unwrap().iter().map(|m| ipc_error(m.as_str().unwrap())).collect::<Vec<_>>()),
        "newAgent" => json!(new_agent(&de(&a[0]))),
        "accountPicker" => json!(account_picker(&de::<Vec<ClaudeAccount>>(&a[0]), a[1].as_str(), a[2].as_str())),
        "charactersDialog" => json!(characters_dialog(&store(&a[0]), a[1].as_str().unwrap())),
        "characterMenu" => json!(character_menu(&de::<Vec<Character>>(&a[0]), a[1].as_str())),
        "sessionMenu" => json!(session_menu(&session(&a[0]), &de(&a[1]))),
        "gearMenu" => json!(gear_menu()),
        "about" => json!(about(a[0].as_str())),
        other => panic!("unknown fn {other}"),
    });
    assert_eq!(n, 44);
}

/// The Rust app's session menu is Electron's minus the later milestones' items.
#[test]
fn session_menu_now_is_electrons_minus_later_items() {
    let fx = fixture("agents.json");
    for c in fx["cases"].as_array().unwrap().iter().filter(|c| c["fn"] == "sessionMenu") {
        let a = c["args"].as_array().unwrap();
        let s = session(&a[0]);
        let st: SessionMenuState = de(&a[1]);
        let electron: Vec<String> = c["expected"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["label"].as_str().unwrap_or("").to_string())
            .filter(|l| !later_session_item(l))
            .skip_while(String::is_empty)
            .collect();
        let ours: Vec<String> = session_menu_now(&s, &st).iter().map(|e| e.text().to_string()).collect();
        assert_eq!(ours, electron, "{}", c["name"]);
    }
}

#[test]
fn electron_export_fixture() {
    let n = each("electron-export.json", |f, a| match f {
        // The Rust side reads what the TS side writes: re-run through our own
        // reader, then compare our view of the export with the TS output.
        "buildElectronExport" => {
            let storage = a[0].as_object().unwrap();
            let map = ed::KEYS
                .iter()
                .map(|k| (k.to_string(), storage.get(*k).cloned().unwrap_or(Value::Null)))
                .collect::<serde_json::Map<_, _>>();
            json!({
                "format": ed::EXPORT_FORMAT,
                "version": ed::EXPORT_VERSION,
                "exportedAt": iso(a[2].as_f64().unwrap() as i64),
                "appVersion": a[1],
                "localStorage": map,
            })
        }
        "exportKey" => {
            let storage = a[0].as_object().unwrap();
            let map = ed::KEYS
                .iter()
                .map(|k| (k.to_string(), storage.get(*k).cloned().unwrap_or(Value::Null)))
                .collect::<serde_json::Map<_, _>>();
            json!(Value::Object(map).to_string())
        }
        other => panic!("unknown fn {other}"),
    });
    assert_eq!(n, 4);
}

fn iso(ms: i64) -> String {
    // Enough of Date.toISOString for whole-second times after 1970.
    let secs = ms.div_euclid(1000);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (h, m, s) = (rem / 3600, rem % 3600 / 60, rem % 60);
    // Civil from days (Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(mo <= 2);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}.{:03}Z", ms.rem_euclid(1000))
}

fn exported(case: usize) -> Values {
    let fx = fixture("electron-export.json");
    parse_export(&fx["cases"][case]["expected"].to_string()).unwrap()
}

#[test]
fn every_exported_file_parses() {
    let fx = fixture("electron-export.json");
    for c in fx["cases"].as_array().unwrap().iter().filter(|c| c["fn"] == "buildElectronExport") {
        let v = parse_export(&c["expected"].to_string()).unwrap_or_else(|e| panic!("{}: {e}", c["name"]));
        let set = c["expected"]["localStorage"].as_object().unwrap().values().filter(|v| !v.is_null()).count();
        assert_eq!(v.map.len(), set, "{}", c["name"]);
    }
}

#[test]
fn import_into_an_empty_rust_app() {
    let v = exported(0);
    assert_eq!(v.app_version.as_deref(), Some("0.6.6"));
    let src = read_values(&v);
    let mut rust = RustData { fresh_prefs: true, ..Default::default() };
    let r = merge(&mut rust, &src);
    // Characters through the store's v2 → v3 migration (Bo's 3D look mapped).
    assert_eq!(rust.characters.characters.len(), 2);
    assert_eq!(r.characters_added, 2);
    let bo = rust.characters.get("c2").unwrap();
    assert!(studio_core::characters::is_animal(&bo.look));
    assert_eq!(bo.look, studio_core::characters::to_animal(&json!({ "body": "character-a", "head": "head-b" })));
    assert_eq!(rust.characters.get("c1").unwrap().agent.as_ref().unwrap().id, "mia-x1");
    assert_eq!(rust.characters.assignments["s1"], "c1");
    // View prefs: pins / tags per session kept, layout taken (the Rust app had none).
    assert_eq!(rust.prefs.other["pinnedSessions"], json!({ "s1": true }));
    assert_eq!(rust.prefs.other["sessionTag"], json!({ "s1": "bug" }));
    assert!(!rust.prefs.roster_visible);
    assert_eq!(rust.prefs.roster_width, 260.0);
    assert_eq!(rust.prefs.last_viewed["s1"], 1_766_880_000_000);
    assert_eq!(rust.bookmarks.get("s1").len(), 1);
    assert_eq!(rust.recent.recent, ["review", "compact"]);
    assert_eq!(rust.theme.as_deref(), Some("dark-modern"));
    assert!(rust.tags.as_deref().unwrap().contains("\"bug\""));
    assert!(r.prefs && r.recent && r.tags && r.captures && r.theme && r.bookmarks == 1 && r.assignments == 2);
    // A second import of the same data changes nothing.
    assert!(!merge(&mut rust, &src).changed());
}

#[test]
fn import_keeps_rust_side_data() {
    let mut rust = RustData::default();
    rust.characters.characters.push(Character { id: "rust-only".into(), name: "Rusty".into(), look: "crab".into(), ..Default::default() });
    rust.characters.characters.push(Character { id: "c1".into(), name: "Old Mia".into(), look: "fox".into(), ..Default::default() });
    rust.characters.assignments.insert("r1".into(), "rust-only".into());
    rust.characters.assignments.insert("s1".into(), "rust-only".into());
    rust.prefs.roster_visible = true;
    rust.prefs.roster_width = 300.0;
    rust.prefs.last_viewed.insert("s1".into(), 1_766_880_000_000 + 5);
    rust.recent.recent = vec!["compact".into(), "mine".into()];
    let r = merge(&mut rust, &read_values(&exported(0)));
    let ids: Vec<&str> = rust.characters.characters.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["rust-only", "c1", "c2"]);
    assert_eq!(rust.characters.get("c1").unwrap().name, "Mia");
    assert_eq!((r.characters_added, r.characters_updated), (1, 1));
    assert_eq!(rust.characters.assignments["r1"], "rust-only");
    assert_eq!(rust.characters.assignments["s1"], "c1"); // Electron's assignment for its session
                                                         // Layout stays the Rust app's own once it has prefs; the later view time wins.
    assert!(rust.prefs.roster_visible);
    assert_eq!(rust.prefs.roster_width, 300.0);
    assert_eq!(rust.prefs.last_viewed["s1"], 1_766_880_000_000 + 5);
    assert_eq!(rust.recent.recent, ["compact", "mine", "review"]);
    // P2-M6: a theme chosen in the Rust app survives the next import.
    let mut rust = RustData { theme: Some("light-modern".into()), ..RustData::default() };
    let r = merge(&mut rust, &read_values(&exported(0)));
    assert_eq!((rust.theme.as_deref(), r.theme), (Some("light-modern"), false));
}

#[test]
fn fresh_profile_and_non_ascii() {
    let v = exported(1);
    assert_eq!(v.map.len(), 1);
    let mut rust = RustData::default();
    let r = merge(&mut rust, &read_values(&v));
    assert!(r.theme && !r.prefs && r.characters_added == 0);
    let v = exported(2);
    let mut rust = RustData::default();
    merge(&mut rust, &read_values(&v));
    assert_eq!(rust.characters.characters[0].name, "Tiếng Việt ⌘ 日本");
    assert_eq!(rust.characters.characters[0].role, "🚀");
}

#[test]
fn source_line_says_where_from() {
    let st = ed::ImportState {
        source: Some(ed::SourceKind::LevelDb),
        imported_at: 1_000,
        app_version: Some("0.6.6".into()),
        ..Default::default()
    };
    assert_eq!(
        ed::source_line(&st, 1_000 + 5 * 60_000).unwrap(),
        "Imported from Agent Studio (Electron) 0.6.6 · Local Storage (LevelDB) · 5m ago"
    );
    assert!(ed::source_line(&ed::ImportState::default(), 0).is_none());
    let back: ed::ImportState = serde_json::from_str(&serde_json::to_string(&st).unwrap()).unwrap();
    assert_eq!(back, st);
}
