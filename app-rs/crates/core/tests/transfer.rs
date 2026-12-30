//! P2-M8 shared fixture: agent-transfer.json (AGENT-008…010) — the import /
//! copy dialog's logic (`agent-transfer.ts`) and the dialogs' inline logic
//! (`tests/unit/agent-transfer.mjs`), run against `studio_core::transfer`.

use serde_json::{json, Value};
use std::path::PathBuf;
use studio_core::agents::AgentInfo;
use studio_core::characters::Character;
use studio_core::session::SessionMeta;
use studio_core::transfer::*;

fn fixture(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/rewrite/fixtures").join(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

fn de<T: for<'de> serde::Deserialize<'de>>(v: &Value) -> T {
    serde_json::from_value(v.clone()).unwrap()
}

fn strs(v: &Value) -> Vec<String> {
    de(v)
}

/// The fixture's sessions carry only what busyReason reads.
fn session(v: &Value) -> SessionMeta {
    let mut v = v.clone();
    for (k, d) in [("id", ""), ("name", ""), ("cwd", ""), ("createdAt", ""), ("status", "")] {
        if v.get(k).is_none() {
            v[k] = json!(d);
        }
    }
    de(&v)
}

fn agent(v: &Value) -> AgentInfo {
    let mut v = v.clone();
    if v.get("id").is_none() {
        v["id"] = json!("");
    }
    de(&v)
}

fn opt(v: &Value) -> Option<&str> {
    v.as_str()
}

fn map<T: serde::Serialize>(v: &Value, f: impl Fn(&Value) -> T) -> Value {
    json!(v.as_array().unwrap().iter().map(f).collect::<Vec<_>>())
}

#[test]
fn agent_transfer_fixture() {
    let fx = fixture("agent-transfer.json");
    let cases = fx["cases"].as_array().unwrap();
    for c in cases {
        let a = c["args"].as_array().unwrap();
        let got = match c["fn"].as_str().unwrap() {
            "folderRows" => json!(folder_rows(&de::<Vec<FolderCheck>>(&a[0]))),
            "rowFlagged" => json!(row_flagged(&de(&a[0]))),
            "importBlockers" => json!(import_blockers(a[0].as_str().unwrap(), &strs(&a[1]), &de::<Vec<FolderRow>>(&a[2]))),
            "importOptions" => {
                json!(import_options(a[0].as_str().unwrap(), opt(&a[1]), a[2].as_bool().unwrap(), &de::<Vec<FolderRow>>(&a[3])))
            }
            "copyTargets" => json!(copy_targets(opt(&a[0]), &strs(&a[1]))),
            "busyReason" => {
                let sessions: Vec<SessionMeta> = a[1].as_array().unwrap().iter().map(session).collect();
                json!(busy_reason(a[0]["id"].as_str().unwrap(), a[0]["name"].as_str().unwrap(), opt(&a[0]["host"]), &sessions))
            }
            "hostName" => map(&a[0], |h| host_name(opt(h))),
            "exportFileName" => map(&a[0], |n| export_file_name(n.as_str().unwrap())),
            "sizeLabel" => map(&a[0], |n| size_label(n.as_u64().unwrap())),
            "transferError" => map(&a[0], |m| transfer_error(m.as_str().unwrap())),
            "skippedRow" => map(&a[0], |s| skipped_row(s.as_str().unwrap())),
            "exportTexts" => {
                let done = (!a[2].is_null()).then(|| (a[2]["path"].as_str().unwrap(), a[2]["size"].as_u64().unwrap()));
                json!(export_texts(opt(&a[0]), opt(&a[1]), done))
            }
            "flagText" => json!(flag_text(&de(&a[0]), opt(&a[1]), a[2].as_bool().unwrap())),
            "importChrome" => json!(import_chrome(opt(&a[0]), a[1].as_bool().unwrap(), Phase::parse(a[2].as_str().unwrap()))),
            "importNotes" => json!(import_notes(a[0].as_str().unwrap(), opt(&a[1]), opt(&a[2]), a[3].as_bool().unwrap(), opt(&a[4]))),
            "doneText" => json!(done_text(&agent(&a[0]), opt(&a[1]))),
            "importedCharacter" => {
                let ag = agent(&a[0]);
                let app = (!a[1].is_null()).then_some(&a[1]);
                json!(imported_character(&ag, opt(&a[0]["host"]), app))
            }
            "previewLook" => map(&a[0], |p| preview_look((!p[0].is_null()).then_some(&p[0]), p[1].as_str().unwrap())),
            "appData" => map(&a[0], |c| app_data((!c.is_null()).then(|| de::<Character>(c)).as_ref())),
            f => panic!("unknown fn {f}"),
        };
        assert_eq!(got, c["expected"], "agent-transfer.json: {} / {}", c["fn"], c["name"]);
    }
    assert!(cases.len() >= 54, "{}", cases.len());
}

/// The engine's replies as the transfer contract test sees them.
#[test]
fn replies_parse() {
    let p: ImportPreview = de(&json!({
        "manifest": { "format": "agent-studio-agent", "version": 1, "exportedAt": "2026-12-29T10:00:00.000Z", "engineVersion": "x",
            "source": { "hostname": "mac", "label": null, "home": "/h" }, "includesHistory": true,
            "agent": { "id": "a-1", "name": "Trợ lý 🚀", "role": "", "createdAt": "", "allowedFolders": ["/Users/tiếp/dự-án"],
                "allowGh": true, "accountId": null, "accountName": null, "setupDone": true },
            "permissions": { "ask": [], "deny": ["Bash(rm:*)"] }, "app": { "character": { "look": "panda" } } },
        "suggestedName": "Trợ lý 🚀 (2)", "nameTaken": true, "folders": [{ "path": "/Users/tiếp/dự-án", "exists": false }],
        "accountMatch": null, "files": 12, "bytes": 3400
    }));
    assert_eq!(p.manifest.agent.allowed_folders, ["/Users/tiếp/dự-án"]);
    assert_eq!(
        source_line(Some("Trợ lý.agent-studio-agent"), &p, Some("5m ago")),
        "Trợ lý.agent-studio-agent · from mac · exported 5m ago · with history · 12 files"
    );
    assert_eq!(preview_look(p.manifest.app.as_ref(), "x"), "panda");
    let rows = folder_rows(&p.folders);
    assert!(row_flagged(&rows[0]));
}
