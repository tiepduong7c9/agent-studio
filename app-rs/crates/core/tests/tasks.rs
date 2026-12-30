//! P2-M3 shared fixture app-messages.json: app system lines (CHAT-022),
//! task-update cards (CHAT-023) and the "Open task" route (AGENT-007, NAV-017).

use serde_json::Value;
use std::path::PathBuf;
use studio_core::app_messages::{app_message_view, parse_app_message, task_session};
use studio_core::session::SessionMeta;

fn fixture(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/rewrite/fixtures").join(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

fn session(v: &Value) -> SessionMeta {
    serde_json::from_value(v.clone()).unwrap()
}

#[test]
fn app_messages_fixture() {
    let fx = fixture("app-messages.json");
    let cases = fx["cases"].as_array().unwrap();
    for c in cases {
        let a = c["args"].as_array().unwrap();
        let text = || a[0].as_str().unwrap();
        let meta = || a.get(1).filter(|m| !m.is_null());
        let got = match c["fn"].as_str().unwrap() {
            "parseAppMessage" => serde_json::to_value(parse_app_message(text(), meta())).unwrap(),
            "appMessageView" => serde_json::to_value(parse_app_message(text(), meta()).as_ref().map(app_message_view)).unwrap(),
            "taskSession" => {
                let sessions: Vec<SessionMeta> = a[0].as_array().unwrap().iter().map(session).collect();
                serde_json::to_value(task_session(&sessions, a[1].as_str().unwrap(), a[2].as_str().unwrap())).unwrap()
            }
            other => panic!("unknown fn {other}"),
        };
        assert_eq!(got, c["expected"], "{} / {}", c["fn"], c["name"]);
    }
    assert_eq!(cases.len(), 23);
}
