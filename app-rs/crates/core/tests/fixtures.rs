//! Shared JSON fixtures from docs/rewrite/fixtures (the same cases the JS tests use).

use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use studio_core::file_refs::{is_file_shaped, normalize_posix, path_tokens, resolve_all};
use studio_core::thread::{build_thread, model_label, recap_of, Delta, ThreadItem, ThreadModel};

fn fixture(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/rewrite/fixtures").join(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

fn cases(f: &Value) -> &Vec<Value> {
    f["cases"].as_array().unwrap()
}

#[test]
fn build_thread_fixture() {
    let f = fixture("build-thread.json");
    let mut ran = 0;
    for c in cases(&f) {
        let name = c["name"].as_str().unwrap();
        let args = c["args"].as_array().unwrap();
        let got = match c["fn"].as_str().unwrap() {
            "buildThread" => serde_json::to_value(build_thread(args[0].as_array().unwrap())).unwrap(),
            "recapOf" => serde_json::to_value(recap_of(args[0].as_array().unwrap())).unwrap(),
            "modelLabel" => serde_json::to_value(model_label(args[0].as_str())).unwrap(),
            other => panic!("unknown fn {other}"),
        };
        assert_eq!(&got, &c["expected"], "{name}");
        ran += 1;
    }
    assert_eq!(ran, 8);
}

/// Apply event by event: after every prefix the model equals a full build,
/// and a mirror list kept up to date only through the deltas equals it too.
fn check_incremental(name: &str, events: &[Value]) {
    let mut m = ThreadModel::new();
    let mut mirror: Vec<ThreadItem> = Vec::new();
    for n in 0..events.len() {
        let d = m.apply(&events[n]);
        assert!(d.removed.end <= mirror.len(), "{name}: delta {d:?} out of range");
        mirror.splice(d.removed.clone(), m.items[d.inserted_range()].iter().cloned());
        assert_eq!(m.items, build_thread(&events[..=n]), "{name}: prefix {}", n + 1);
        assert_eq!(mirror, m.items, "{name}: mirror after {} events (delta {d:?})", n + 1);
    }
}

#[test]
fn build_thread_fixture_incremental() {
    let f = fixture("build-thread.json");
    let mut ran = 0;
    for c in cases(&f).iter().filter(|c| c["fn"] == "buildThread") {
        let events = c["args"][0].as_array().unwrap();
        check_incremental(c["name"].as_str().unwrap(), events);
        assert_eq!(serde_json::to_value(ThreadModel::from_events(events).items).unwrap(), c["expected"]);
        ran += 1;
    }
    assert_eq!(ran, 2);
}

#[test]
fn streaming_deltas_touch_only_the_tail() {
    let chunk = |t: &str| json!({"type":"acp_update","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":t}}});
    let mut m = ThreadModel::new();
    m.apply(&json!({"type":"acp_user","seq":1,"blocks":[{"type":"text","text":"hi"}]}));
    assert_eq!(m.apply(&chunk("a")), Delta { removed: 1..1, inserted: 1 });
    assert_eq!(m.apply(&chunk("b")), Delta { removed: 1..2, inserted: 1 });
    assert_eq!(m.apply(&json!({"type":"acp_status"})), Delta::NONE);
    // A tool update far back touches just that item.
    m.apply(&json!({"type":"acp_update","update":{"sessionUpdate":"tool_call","toolCallId":"t1","title":"Read","status":"in_progress"}}));
    m.apply(&chunk("c"));
    let d = m.apply(&json!({"type":"acp_update","update":{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed"}}));
    assert_eq!(d, Delta { removed: 2..3, inserted: 1 });
    // Permission bookkeeping.
    m.apply(&json!({"type":"acp_permission","requestId":"r1","request":{}}));
    assert_eq!(m.cancel_open_permissions(), Delta { removed: 4..5, inserted: 1 });
    assert_eq!(m.resolve_permission("nope", None), Delta::NONE);
    assert!(m.resolve_permission("nope", None).is_empty());
}

#[test]
fn file_refs_fixture() {
    let f = fixture("file-refs.json");
    let mut ran = 0;
    for c in cases(&f) {
        let name = c["name"].as_str().unwrap();
        let args = c["args"].as_array().unwrap();
        let exp = &c["expected"];
        match c["fn"].as_str().unwrap() {
            "normalizePosix" => assert_eq!(json!(normalize_posix(args[0].as_str().unwrap())), *exp, "{name}"),
            "pathTokens" => {
                // Rust indexes bytes, JS UTF-16 units: compare in UTF-16 units.
                let s = args[0].as_str().unwrap();
                let got: Vec<Value> =
                    path_tokens(s).into_iter().map(|t| json!({"index": s[..t.index].encode_utf16().count(), "text": t.text})).collect();
                assert_eq!(json!(got), *exp, "{name}");
            }
            "isFileShaped" => assert_eq!(json!(is_file_shaped(args[0].as_str().unwrap())), *exp, "{name}"),
            "makeMatcher" => {
                let o = &args[0];
                let set = |k: &str| -> HashSet<String> {
                    o[k].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default()
                };
                let (files, existing) = (set("files"), set("existing"));
                let tokens: Vec<&str> = args[1].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
                let got: Vec<Value> = resolve_all(&files, o["root"].as_str().unwrap(), o["cwd"].as_str(), &existing, &tokens)
                    .into_iter()
                    .map(|(m, probed)| json!({"match": m.map(|m| json!({"rel": m.rel, "abs": m.abs})), "probed": probed}))
                    .collect();
                assert_eq!(json!(got), *exp, "{name}");
            }
            other => panic!("unknown fn {other}"),
        }
        ran += 1;
    }
    assert!(ran >= 10, "ran {ran}");
}
