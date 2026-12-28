//! docs/rewrite/fixtures/composer.json (the same cases the JS tests use).

use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use studio_core::composer::*;
use studio_core::thread::ThreadItem;

fn fixture(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/rewrite/fixtures").join(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap()
}

fn commands(v: &Value) -> Vec<Command> {
    serde_json::from_value(v.clone()).unwrap()
}

fn choice(c: CommandChoice) -> Value {
    match c {
        CommandChoice::Fill(d) => json!({ "draft": d }),
        CommandChoice::Run(r) => json!({ "run": r }),
    }
}

fn key(k: &str) -> Key {
    match k {
        "enter" => Key::Enter,
        "up" => Key::Up,
        "down" => Key::Down,
        "tab" => Key::Tab,
        "escape" => Key::Escape,
        other => panic!("key {other}"),
    }
}

fn key_ctx(v: &Value) -> KeyCtx {
    KeyCtx {
        shift: v["shift"].as_bool().unwrap(),
        working: v["working"].as_bool().unwrap(),
        popup: match v["popup"].as_str() {
            None => None,
            Some("resume") => Some(Popup::Resume),
            Some("mention") => Some(Popup::Mention),
            Some("cmd") => Some(Popup::Command),
            Some(o) => panic!("popup {o}"),
        },
        caret_first: v["caretFirst"].as_bool().unwrap(),
        caret_last: v["caretLast"].as_bool().unwrap(),
    }
}

fn action_name(a: KeyAction) -> &'static str {
    use KeyAction::*;
    match a {
        ResumeNext => "resume-next",
        ResumePrev => "resume-prev",
        ResumeCloseClear => "resume-close-clear",
        MentionNext => "mention-next",
        MentionPrev => "mention-prev",
        MentionPick => "mention-pick",
        MentionClose => "mention-close",
        CmdNext => "cmd-next",
        CmdPrev => "cmd-prev",
        CmdApply => "cmd-apply",
        CmdComplete => "cmd-complete",
        CmdClose => "cmd-close",
        HistoryOlder => "history-older",
        HistoryNewer => "history-newer",
        Cancel => "cancel",
        Send => "send",
        Default => "default",
    }
}

fn run(fun: &str, a: &[Value]) -> Value {
    match fun {
        "drafts" => {
            let mut d = Drafts::default();
            let out: Vec<Value> = a[0]
                .as_array()
                .unwrap()
                .iter()
                .map(|op| {
                    match s(&op[0]) {
                        "set" => d.set(s(&op[1]), s(&op[2])),
                        "prune" => d.prune(&op[1].as_array().unwrap().iter().map(|x| s(x).to_string()).collect::<HashSet<_>>()),
                        o => panic!("op {o}"),
                    }
                    json!(d.all())
                })
                .collect();
            json!(out)
        }
        "recordCommands" => {
            let mut r = RecentCommands::default();
            for n in a[0].as_array().unwrap() {
                r.record(s(n));
            }
            json!(r.recent)
        }
        "cmdQuery" => json!(cmd_query(s(&a[0]))),
        "cmdSuggestions" => {
            let recent = RecentCommands { recent: serde_json::from_value(a[2].clone()).unwrap() };
            json!(cmd_suggestions(s(&a[0]), &commands(&a[1]), &recent).into_iter().map(|c| c.name).collect::<Vec<_>>())
        }
        "mentionQuery" => json!(mention_query(s(&a[0]))),
        "mentionSuggestions" => {
            let skills: Vec<SkillRef> = serde_json::from_value(a[1].clone()).unwrap();
            json!(mention_suggestions(s(&a[0]), &skills).into_iter().map(|c| c.name).collect::<Vec<_>>())
        }
        "applyMention" => json!(apply_mention(s(&a[0]), s(&a[1]))),
        "quoteSelection" => json!(quote_selection(s(&a[0]), s(&a[1]))),
        "promptHistory" => {
            let items: Vec<ThreadItem> = a[0]
                .as_array()
                .unwrap()
                .iter()
                .map(|it| {
                    let (id, text) = (s(&it["id"]).to_string(), s(&it["text"]).to_string());
                    match s(&it["kind"]) {
                        "user" => ThreadItem::User { id, text, images: None, meta: None },
                        "assistant" => ThreadItem::Assistant { id, text },
                        k => panic!("kind {k}"),
                    }
                })
                .collect();
            json!(prompt_history(&items))
        }
        "caretOnFirstLine" => json!(caret_on_first_line(s(&a[0]), a[1].as_u64().unwrap() as usize, a[2].as_u64().unwrap() as usize)),
        "caretOnLastLine" => json!(caret_on_last_line(s(&a[0]), a[1].as_u64().unwrap() as usize, a[2].as_u64().unwrap() as usize)),
        "historyWalk" => {
            let hist: Vec<String> = serde_json::from_value(a[0].clone()).unwrap();
            let mut nav = HistoryNav::default();
            let mut draft = String::new();
            let out: Vec<Value> = a[1]
                .as_array()
                .unwrap()
                .iter()
                .map(|st| {
                    let consumed = if let Some(t) = st["type"].as_str() {
                        nav.reset();
                        draft = t.to_string();
                        false
                    } else {
                        let dir = if s(&st["key"]) == "up" { HistoryDir::Older } else { HistoryDir::Newer };
                        match nav.recall(dir, &hist, &draft) {
                            Some(t) => {
                                draft = t;
                                true
                            }
                            None => false,
                        }
                    };
                    json!({ "consumed": consumed, "draft": draft, "pos": nav.pos })
                })
                .collect();
            json!(out)
        }
        "submitAction" => match submit_action(s(&a[0]), a[1].as_u64().unwrap() as usize) {
            Submit::Nothing => json!({ "action": "none" }),
            Submit::NewConversation => json!({ "action": "newConversation" }),
            Submit::Resume(arg) => json!({ "action": "resume", "arg": arg }),
            Submit::Prompt { text, record: None } => json!({ "action": "prompt", "text": text }),
            Submit::Prompt { text, record: Some(r) } => json!({ "action": "prompt", "text": text, "record": r }),
        },
        "applyCommand" => choice(apply_command(&serde_json::from_value(a[0].clone()).unwrap())),
        "completeCommand" => choice(complete_command(&serde_json::from_value(a[0].clone()).unwrap())),
        "keyAction" => json!(action_name(key_action(key(s(&a[0])), key_ctx(&a[1])))),
        other => panic!("unknown fn {other}"),
    }
}

#[test]
fn resume_command_fixture() {
    use studio_core::resume::*;
    let f = fixture("resume-command.json");
    let cases = f["cases"].as_array().unwrap();
    let entries = |v: &Value| -> Vec<ResumeEntry> { serde_json::from_value(v.clone()).unwrap() };
    for c in cases {
        let a = c["args"].as_array().unwrap();
        let got = match s(&c["fn"]) {
            "parseResume" => json!(parse_resume(s(&a[0]))),
            "filterConversations" => {
                let l = entries(&a[0]);
                json!(filter_conversations(&l, s(&a[1])).iter().map(|c| c.session_id.clone()).collect::<Vec<_>>())
            }
            "resolveResumeId" => {
                let l = entries(&a[0]);
                json!(resolve_resume_id(&l, s(&a[1])).map(|c| c.session_id.clone()))
            }
            "isSessionId" => json!(is_session_id(s(&a[0]))),
            "timeAgo" => json!(time_ago(a[0].as_f64().unwrap(), a[1].as_f64().unwrap())),
            "resumeDetail" => json!(resume_detail(&serde_json::from_value(a[0].clone()).unwrap(), a[1].as_f64().unwrap())),
            "formatSize" => json!(format_size(a[0].as_f64().unwrap())),
            o => panic!("fn {o}"),
        };
        assert_eq!(got, c["expected"], "{}: {}", s(&c["fn"]), s(&c["name"]));
    }
    assert_eq!(cases.len(), 24);
}

#[test]
fn composer_fixture() {
    let f = fixture("composer.json");
    let cases = f["cases"].as_array().unwrap();
    for c in cases {
        let got = run(s(&c["fn"]), c["args"].as_array().unwrap());
        assert_eq!(got, c["expected"], "{}: {}", s(&c["fn"]), s(&c["name"]));
    }
    assert_eq!(cases.len(), 81);
}
