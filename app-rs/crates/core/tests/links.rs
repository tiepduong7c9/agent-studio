//! P2-M7 shared fixtures: session-links.json (LINK-001…005, TAG-005/006:
//! link extraction, ticket patterns, captures, the capture store, the links
//! dialog, pill badges, the worktree chip) and git-parse.json's
//! parseWorktreeInfo cases (GIT-011; its status / log parsers belong to the
//! dropped Source Control, D18).

use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use studio_core::board::Capture;
use studio_core::git_info::*;
use studio_core::links::*;

fn fixture(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/rewrite/fixtures").join(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

fn de<T: for<'de> serde::Deserialize<'de>>(v: &Value) -> T {
    serde_json::from_value(v.clone()).unwrap()
}

fn events(v: &Value) -> Vec<Value> {
    v.as_array().unwrap().clone()
}

fn strs(v: &Value) -> Vec<String> {
    de(v)
}

/// The store's state with addPattern's ids named "new:<n>" (as the fixture does).
fn snap(s: &CaptureStore, loaded: &HashSet<String>, ids: &mut Vec<String>) -> Value {
    let mut v = s.state();
    for p in v["patterns"].as_array_mut().unwrap() {
        let id = p["id"].as_str().unwrap().to_string();
        if !loaded.contains(&id) {
            if !ids.contains(&id) {
                ids.push(id.clone());
            }
            let n = ids.iter().position(|x| *x == id).unwrap() + 1;
            p["id"] = json!(format!("new:{n}"));
        }
    }
    v
}

fn store_ops(persisted: &Value, ops: &[Value]) -> Value {
    let mut s = persisted.as_str().map(CaptureStore::from_json).unwrap_or_default();
    let loaded: HashSet<String> = s.patterns.iter().map(|p| p.id.clone()).collect();
    let mut ids: Vec<String> = Vec::new();
    let real = |ids: &Vec<String>, id: &str| match id.strip_prefix("new:") {
        Some(n) => ids[n.parse::<usize>().unwrap() - 1].clone(),
        None => id.to_string(),
    };
    let mut out = vec![snap(&s, &loaded, &mut ids)];
    let mut seq = 0;
    for op in ops {
        let a = op.as_array().unwrap();
        match a[0].as_str().unwrap() {
            "setCaptures" => {
                s.set_captures(a[1].as_str().unwrap(), de::<Vec<Capture>>(&a[2]));
            }
            "pruneCaptures" => {
                s.prune(&de::<Vec<String>>(&a[1]).into_iter().collect());
            }
            "addPattern" => {
                seq += 1;
                let p = &a[1];
                let f = |k: &str| p[k].as_str().unwrap_or("").to_string();
                s.add_pattern(new_pattern_id(1_766_966_400_000, seq), &f("name"), &f("kind"), &f("urlRegex"), &f("label"));
            }
            "updatePattern" => s.update_pattern(&real(&ids, a[1].as_str().unwrap()), &de(&a[2])),
            "removePattern" => s.remove_pattern(&real(&ids, a[1].as_str().unwrap())),
            other => panic!("unknown op {other}"),
        }
        out.push(snap(&s, &loaded, &mut ids));
    }
    json!(out)
}

#[test]
fn session_links_fixture() {
    let fx = fixture("session-links.json");
    let cases = fx["cases"].as_array().unwrap();
    for c in cases {
        let a = c["args"].as_array().unwrap();
        let got = match c["fn"].as_str().unwrap() {
            "extractLinks" => json!(extract_links(&events(&a[0]))),
            "classifyUrl" => json!(classify_url(a[0].as_str().unwrap(), &de::<Vec<CapturePattern>>(&a[1]))),
            "extractCaptures" => json!(extract_captures(&events(&a[0]), &de::<Vec<CapturePattern>>(&a[1]))),
            "isValidRegex" => json!(strs(&a[0]).iter().map(|s| is_valid_regex(s)).collect::<Vec<_>>()),
            "hasCaptureGroup" => json!(strs(&a[0]).iter().map(|s| has_capture_group(s)).collect::<Vec<_>>()),
            "patternHint" => json!(strs(&a[0]).iter().map(|s| pattern_hint(s)).collect::<Vec<_>>()),
            "repoWebUrl" => json!(strs(&a[0]).iter().map(|s| repo_web_url(s)).collect::<Vec<_>>()),
            "linksView" => {
                let repo = a[1].as_str().and_then(repo_web_url);
                json!(links_view(&extract_links(&events(&a[0])), repo.as_deref()))
            }
            "targetMenu" => json!(target_menu(&de::<Vec<BrowserChoice>>(&a[0]))),
            "pillBadges" => json!(pill_badges(&de::<Vec<Capture>>(&a[0]), PILL_BADGES)),
            "worktreeChip" => json!(worktree_chip(de::<Option<GitWorktreeInfo>>(&a[0]).as_ref())),
            "syncCaptures" => json!(sync_captures(&events(&a[0]), a[1].as_str(), &de::<Vec<CapturePattern>>(&a[2]))),
            "captureStoreOps" => store_ops(&a[0], a[1].as_array().unwrap()),
            other => panic!("unknown fn {other}"),
        };
        assert_eq!(got, c["expected"], "session-links.json: {} / {}", c["fn"], c["name"]);
    }
    assert_eq!(cases.len(), 40);
}

#[test]
fn worktree_info_fixture() {
    let fx = fixture("git-parse.json");
    let mut n = 0;
    for c in fx["cases"].as_array().unwrap().iter().filter(|c| c["fn"] == "parseWorktreeInfo") {
        let a = c["args"].as_array().unwrap();
        let got = json!(parse_worktree_info(a[0].as_str().unwrap(), a[1].as_str().unwrap()));
        assert_eq!(got, c["expected"], "git-parse.json: {}", c["name"]);
        n += 1;
    }
    assert_eq!(n, 8);
}

/// The persisted JSON round-trips, and a store without user patterns writes
/// the built-in (Electron's shape: `{ state, version: 0 }`).
#[test]
fn capture_store_round_trip() {
    let mut s = CaptureStore::default();
    s.add_pattern("user:x-1".into(), "Clachan – việc 🚀", "ticket", r"clachan\.example/w/(\d+)", "W-$1");
    let caps = extract_captures(
        &[json!({ "type": "acp_user", "blocks": [{ "type": "text", "text": "xem https://clachan.example/w/42 ⌘" }] })],
        &s.patterns,
    );
    assert_eq!(caps[0].label, "W-42");
    s.set_captures("s1", caps);
    let back = CaptureStore::from_json(&s.to_json());
    assert_eq!(back, s);
    assert_eq!(serde_json::from_str::<Value>(&s.to_json()).unwrap()["version"], 0);
}
