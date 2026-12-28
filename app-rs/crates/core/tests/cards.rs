//! docs/rewrite/fixtures/tool-cards.json (the same cases the JS tests use).

use serde_json::{json, Value};
use std::path::PathBuf;
use studio_core::cards::*;

fn fixture(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/rewrite/fixtures").join(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

fn arr(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}

fn to_json<T: serde::Serialize>(t: T) -> Value {
    serde_json::to_value(t).unwrap()
}

fn run(f: &str, a: &[Value]) -> Value {
    match f {
        "toolMeta" => Value::Array(arr(&a[0]).iter().map(|k| to_json(tool_meta(k.as_str()))).collect()),
        "displayTitle" => json!(display_title(a[0].as_str(), a[1].as_str().unwrap())),
        "diffLines" => to_json(diff_lines(a[0].as_str().unwrap(), a[1].as_str().unwrap())),
        "diffStat" => to_json(diff_stat(arr(&a[0]))),
        "hasContent" => json!(has_content(arr(&a[0]))),
        "toolSections" => to_json(tool_sections(arr(&a[0]))),
        "toolStatus" => Value::Array(arr(&a[0]).iter().map(|s| json!(tool_status(s.as_str().unwrap()))).collect()),
        "toolOutput" => to_json(tool_output(a[0].as_str().unwrap())),
        "thoughtLabel" => json!(thought_label(a[0].as_bool().unwrap(), a[1].as_f64(), a[2].as_f64())),
        "workingRow" => {
            let items: Vec<(&str, &str)> = arr(&a[0]).iter().map(|i| (i["kind"].as_str().unwrap(), i["id"].as_str().unwrap())).collect();
            to_json(working_row(items, a[1].as_bool().unwrap()))
        }
        "planEntries" => to_json(plan_entries(arr(&a[0]))),
        "planText" => json!(plan_text(&a[0])),
        "permissionActions" => to_json(permission_actions(&a[0])),
        "permissionResolved" => json!(permission_resolved(&a[0], a[1].as_str().unwrap())),
        "optionDescription" => to_json(option_description(&a[0])),
        "formFields" => to_json(form_fields(&a[0])),
        "formValues" => {
            let mut v = FormValues::default();
            for st in arr(&a[0]) {
                if let Some(s) = st.get("set") {
                    v.set(s[0].as_str().unwrap(), s[1].clone());
                } else if let Some(t) = st.get("toggle") {
                    v.toggle(t[0].as_str().unwrap(), t[1].as_str().unwrap());
                }
            }
            Value::Object(v.0)
        }
        "elicitationResolved" => Value::Array(arr(&a[0]).iter().map(|x| json!(elicitation_resolved(&json!({ "action": x })))).collect()),
        other => panic!("no subject {other}"),
    }
}

#[test]
fn tool_cards_fixture() {
    let fx = fixture("tool-cards.json");
    let cases = arr(&fx["cases"]);
    assert!(cases.len() >= 50);
    for c in cases {
        let (f, name) = (c["fn"].as_str().unwrap(), c["name"].as_str().unwrap());
        let got = run(f, arr(&c["args"]));
        assert_eq!(got, c["expected"], "{f}: {name}");
    }
}

#[test]
fn chat_media_html_document_cases() {
    let fx = fixture("chat-media.json");
    let mut n = 0;
    for c in arr(&fx["cases"]).iter().filter(|c| c["fn"] == "htmlDocument") {
        let got = studio_core::html::html_document(c["args"][0].as_str().unwrap());
        assert_eq!(json!(got), c["expected"], "{}", c["name"]);
        n += 1;
    }
    assert!(n >= 2);
}

#[test]
fn form_values_accept_shape() {
    let mut v = FormValues::default();
    v.set("question_0", json!("Rust"));
    v.toggle("question_1", "macOS");
    assert_eq!(v.accept(), json!({ "action": "accept", "content": { "question_0": "Rust", "question_1": ["macOS"] } }));
    assert!(v.picked("question_1", "macOS") && !v.picked("question_1", "Linux"));
    assert_eq!(decline(), json!({ "action": "decline" }));
}
