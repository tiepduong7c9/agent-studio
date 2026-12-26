//! Engine contract, end to end: a real daemon (sandboxed, fake ACP adapter)
//! driven by the Rust client over its socket. Mirrors tests/engine/sessions.contract.test.mjs.
//! Needs engine/dist (cd engine && npm run build) and Node on PATH.

use engine_client::api::Snapshot;
use engine_client::sandbox::Sandbox;
use engine_client::thread::ThreadItem;
use engine_client::wire::Wire;
use engine_client::{Client, SessionThread};
use serde_json::{json, Value};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

const T: Duration = Duration::from_secs(10);

fn setup() -> (Sandbox, Client) {
    let mut sb = Sandbox::new().expect("sandbox");
    let c = sb.connect("rust-contract-test").expect("connect");
    (sb, c)
}

/// Receive until `pred` holds for an event; returns everything received.
fn collect(rx: &Receiver<Value>, mut pred: impl FnMut(&Value, &[Value]) -> bool) -> Vec<Value> {
    let end = Instant::now() + T;
    let mut all = Vec::new();
    loop {
        let left = end.saturating_duration_since(Instant::now());
        let e = rx
            .recv_timeout(left)
            .unwrap_or_else(|_| panic!("timed out; got {:?}", all.iter().map(|e: &Value| e["type"].clone()).collect::<Vec<_>>()));
        all.push(e);
        if pred(all.last().unwrap(), &all) {
            return all;
        }
    }
}

fn until<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + T;
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn ready(c: &Client, sid: &str) -> Snapshot {
    until("session ready", || c.snapshot(sid).unwrap().filter(|s| s.acp_session_id.is_some() && s.mode_state.is_some()))
}

fn status(c: &Client, sid: &str) -> Option<String> {
    c.list_sessions().unwrap().into_iter().find(|m| m.id == sid).and_then(|m| m.claude_status)
}

fn turn_done(e: &Value, all: &[Value]) -> bool {
    all.iter().any(|x| x["type"] == "acp_stop") && e["type"] == "acp_status" && e["claudeStatus"] == "idle"
}

fn new_session(sb: &Sandbox, c: &Client) -> String {
    let cwd = sb.make_dir("proj").unwrap();
    let meta = c.create_session(cwd.to_str().unwrap(), None).unwrap();
    ready(c, &meta.id);
    meta.id
}

#[test]
fn connect_handshake_ping_and_errors() {
    let (mut sb, c) = setup();
    let info = sb.info.clone().unwrap();
    let version = String::from_utf8(sb.cli(&["version"]).unwrap().stdout).unwrap();
    assert_eq!(info.version, version.trim(), "connect-info reports the ENGINE_ID");
    assert!(info.socket.starts_with(&sb.state_dir), "socket lives in the sandbox state dir");
    assert!(sb.pid().is_some());

    assert_eq!(c.ping().unwrap(), "pong");
    for v in [
        json!(""),
        json!("héllo ✓"),
        json!(0),
        json!(-7),
        json!(2147483647),
        json!(2147483648u64),
        json!(1.5),
        json!(null),
        json!(true),
        json!({"a": [1, {"b": "c"}]}),
        json!([1, "two", [3]]),
    ] {
        assert_eq!(c.call("ping", "echo", Some(v.clone())).unwrap(), v);
    }
    assert_eq!(c.call_wire("ping", "echo", Wire::Buffer(vec![0, 255])).unwrap(), Wire::Buffer(vec![0, 255]));
    assert_eq!(c.call_wire("ping", "echo", Wire::Undefined).unwrap(), Wire::Undefined);

    let err = c.call("sessionManager", "nope", None).unwrap_err();
    assert_eq!(err.kind, 202);
    assert_eq!(err.message, "sessionManager channel: unknown command 'nope'");

    // Concurrent calls on one connection are answered by id.
    let handles: Vec<_> = (0..20)
        .map(|i| {
            let c = c.clone();
            std::thread::spawn(move || c.call("ping", "echo", Some(json!(format!("v{i}")))).unwrap())
        })
        .collect();
    for (i, h) in handles.into_iter().enumerate() {
        assert_eq!(h.join().unwrap(), json!(format!("v{i}")));
    }

    // A second connect-info reuses the running daemon.
    let pid = sb.pid();
    sb.connect_info().unwrap();
    assert_eq!(sb.pid(), pid);
}

#[test]
fn list_create_and_change_events() {
    let (sb, c) = setup();
    assert!(c.list_sessions().unwrap().is_empty());
    let (tx, rx) = std::sync::mpsc::channel();
    let _sub = c.on_did_change_sessions(move |list| {
        let _ = tx.send(list);
    });
    std::thread::sleep(Duration::from_millis(50));
    let cwd = sb.make_dir("proj").unwrap();
    let meta = c.create_session(cwd.to_str().unwrap(), None).unwrap();
    assert_eq!(meta.id.len(), 8);
    assert_eq!(meta.status, "running");
    assert_eq!(meta.title_locked, Some(false));
    assert_eq!(meta.cwd, cwd.to_str().unwrap());
    let list = rx.recv_timeout(T).expect("onDidChangeSessions");
    assert_eq!(list[0].id, meta.id);

    let named = c.create_session("~", Some("Named")).unwrap();
    assert_eq!(named.name, "Named");
    assert_eq!(named.cwd, sb.home.to_str().unwrap());
    assert_eq!(c.list_sessions().unwrap().len(), 2);
    assert!(c.kill(&named.id).unwrap());
    assert!(!c.kill("nosuchid").unwrap());
    assert_eq!(c.list_sessions().unwrap().len(), 1);
    assert!(c.snapshot("nosuchid").unwrap().is_none());
}

#[test]
fn prompt_streams_then_attach_replays() {
    let (mut sb, c) = setup();
    let sid = new_session(&sb, &c);

    let (_sub, rx) = c.listen_channel("sessionManager", "onSessionEvent", Some(json!(sid)));
    std::thread::sleep(Duration::from_millis(50));
    c.prompt_text(&sid, "hello world").unwrap();
    let events = collect(&rx, turn_done);
    // Transient events from session start (e.g. acp_commands) may still trail in first.
    let first_stored = events.iter().find(|e| e.get("seq").is_some()).unwrap();
    assert_eq!(first_stored["type"], "acp_user");
    let chunks: Vec<&str> = events
        .iter()
        .filter(|e| e["type"] == "acp_update" && e["update"]["sessionUpdate"] == "agent_message_chunk")
        .map(|e| e["update"]["content"]["text"].as_str().unwrap())
        .collect();
    assert_eq!(chunks.len(), 2, "live events go out per chunk");
    assert_eq!(chunks.concat(), "Echo: hello world");
    let statuses: Vec<_> = events.iter().filter(|e| e["type"] == "acp_status").map(|e| e["claudeStatus"].clone()).collect();
    assert_eq!(statuses, vec![json!("working"), json!("idle")]);

    // A second client attaches: subscribe, snapshot (merged history), then live.
    let c2 = sb.connect("rust-contract-test-2").unwrap();
    let (_sub2, rx2) = c2.listen_channel("sessionManager", "onSessionEvent", Some(json!(sid)));
    let snap = c2.snapshot(&sid).unwrap().unwrap();
    let types: Vec<_> = snap.events.iter().map(|e| e["type"].as_str().unwrap()).collect();
    assert_eq!(types, ["acp_user", "acp_update", "acp_stop"]);
    let mut thread = SessionThread::new();
    thread.apply_snapshot(snap.clone());
    let items = thread.items();
    assert!(matches!(&items[0], ThreadItem::User { text, .. } if text == "hello world"));
    assert!(matches!(&items[1], ThreadItem::Assistant { text, .. } if text == "Echo: hello world"));
    // Re-applying the stored events as "live" is deduped by seq.
    for e in snap.events {
        assert!(!thread.apply_live(e));
    }
    assert_eq!(thread.items().len(), 2);

    // Live turn streams into the attached thread.
    std::thread::sleep(Duration::from_millis(50));
    c.prompt_text(&sid, "again").unwrap();
    for e in collect(&rx2, turn_done) {
        thread.apply_live(e);
    }
    let items = thread.items();
    assert_eq!(items.len(), 4);
    assert!(matches!(&items[3], ThreadItem::Assistant { text, .. } if text == "Echo: again"));
    assert_eq!(thread.claude_status.as_deref(), Some("idle"));

    // The live-built ids match a fresh snapshot's (firstSeq keying).
    let mut fresh = SessionThread::new();
    fresh.apply_snapshot(c.snapshot(&sid).unwrap().unwrap());
    let ids = |v: Vec<ThreadItem>| v.iter().map(|i| i.id().to_string()).collect::<Vec<_>>();
    assert_eq!(ids(fresh.items()), ids(thread.items()));
}

#[test]
fn events_before_snapshot_are_buffered() {
    let (sb, c) = setup();
    let sid = new_session(&sb, &c);
    let (_sub, rx) = c.listen_channel("sessionManager", "onSessionEvent", Some(json!(sid)));
    std::thread::sleep(Duration::from_millis(50));
    c.prompt_text(&sid, "early").unwrap();
    let live = collect(&rx, turn_done);
    // Simulate: all live events arrived before the snapshot reply.
    let mut thread = SessionThread::new();
    for e in live {
        thread.apply_live(e);
    }
    assert!(thread.items().is_empty(), "nothing rendered before the snapshot");
    thread.apply_snapshot(c.snapshot(&sid).unwrap().unwrap());
    let items = thread.items();
    assert_eq!(items.len(), 2, "no duplicates: {items:?}");
}

#[test]
fn cancel_ends_a_running_turn() {
    let (sb, c) = setup();
    let sid = new_session(&sb, &c);
    let (_sub, rx) = c.listen_channel("sessionManager", "onSessionEvent", Some(json!(sid)));
    std::thread::sleep(Duration::from_millis(50));
    c.prompt_text(&sid, "slow").unwrap();
    until("working", || (status(&c, &sid).as_deref() == Some("working")).then_some(()));
    c.cancel(&sid).unwrap();
    let events = collect(&rx, |e, _| e["type"] == "acp_stop");
    assert_eq!(events.last().unwrap()["stopReason"], "cancelled");
    let mut thread = SessionThread::new();
    thread.apply_snapshot(c.snapshot(&sid).unwrap().unwrap());
    assert!(matches!(thread.items().last(), Some(ThreadItem::Interrupted { .. })));
}

#[test]
fn permission_round_trip() {
    let (sb, c) = setup();
    let sid = new_session(&sb, &c);
    let (_sub, rx) = c.listen_channel("sessionManager", "onSessionEvent", Some(json!(sid)));
    std::thread::sleep(Duration::from_millis(50));
    c.prompt_text(&sid, "permission").unwrap();
    let asked = collect(&rx, |e, _| e["type"] == "acp_permission");
    let perm = asked.last().unwrap().clone();
    let request_id = perm["requestId"].as_str().unwrap().to_string();
    let options: Vec<_> = perm["request"]["options"].as_array().unwrap().iter().map(|o| o["optionId"].clone()).collect();
    assert_eq!(options, vec![json!("allow"), json!("allow_always"), json!("reject")]);
    until("waiting", || (status(&c, &sid).as_deref() == Some("waiting")).then_some(()));

    let mut thread = SessionThread::new();
    thread.apply_snapshot(c.snapshot(&sid).unwrap().unwrap());
    assert!(thread.items().iter().any(|i| matches!(i, ThreadItem::Permission { request_id: r, resolved: None, .. } if *r == request_id)));

    c.permission_response(&sid, &request_id, Some("allow")).unwrap();
    thread.resolve_permission(&request_id, Some("allow"));
    let rest = collect(&rx, turn_done);
    let reply: String = rest
        .iter()
        .filter(|e| e["type"] == "acp_update" && e["update"]["sessionUpdate"] == "agent_message_chunk")
        .map(|e| e["update"]["content"]["text"].as_str().unwrap())
        .collect();
    assert_eq!(reply, "Permission: allow");
    for e in rest {
        thread.apply_live(e);
    }
    let snap = c.snapshot(&sid).unwrap().unwrap();
    let stored = snap.events.iter().find(|e| e["requestId"] == json!(request_id)).unwrap();
    assert_eq!(stored["resolved"], "allow");
    // Tool card completed, permission resolved, reply present.
    let items = thread.items();
    assert!(items.iter().any(|i| matches!(i, ThreadItem::Tool { status, .. } if status == "completed")));
    assert!(items.iter().any(|i| matches!(i, ThreadItem::Permission { resolved: Some(r), .. } if r == "allow")));

    // Denied (null) = cancelled.
    c.prompt_text(&sid, "permission").unwrap();
    let asked = collect(&rx, |e, _| e["type"] == "acp_permission");
    let rid = asked.last().unwrap()["requestId"].as_str().unwrap().to_string();
    c.permission_response(&sid, &rid, None).unwrap();
    collect(&rx, |e, _| e["type"] == "acp_stop");
    let snap = c.snapshot(&sid).unwrap().unwrap();
    assert_eq!(snap.events.iter().find(|e| e["requestId"] == json!(rid)).unwrap()["resolved"], "__cancelled__");
}

#[test]
fn connection_drop_fails_pending_and_fires_on_close() {
    let (mut sb, c) = setup();
    let (tx, rx) = std::sync::mpsc::channel();
    c.on_close(move || {
        let _ = tx.send(());
    });
    sb.stop_daemon();
    rx.recv_timeout(T).expect("on_close fired");
    assert!(c.is_closed());
    assert!(c.ping().is_err());
}

/// What the M2 composer uses: advertised commands, /new, /resume, skills.
#[test]
fn composer_calls_commands_conversations_skills() {
    let (sb, c) = setup();
    let sid = new_session(&sb, &c);
    let cwd = sb.root.join("proj");

    // acp_commands → snapshot.availableCommands and SessionThread::commands.
    let snap = until("commands", || c.snapshot(&sid).unwrap().filter(|s| s.available_commands.as_ref().is_some_and(|l| !l.is_empty())));
    let mut th = SessionThread::new();
    th.apply_snapshot(snap);
    let names: Vec<&str> = th.commands.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["compact", "review"]);
    assert!(th.commands[1].takes_input() && !th.commands[0].takes_input());
    let old_id = th.acp_session_id.clone().expect("conversation id");

    c.prompt_text(&sid, "hello world").unwrap();
    until("idle", || (status(&c, &sid).as_deref() == Some("idle")).then_some(()));
    let convs = c.list_conversations(&sid).unwrap();
    assert_eq!(convs[0].session_id, old_id);
    assert!(c.list_conversations("nosuchid").unwrap().is_empty());

    // /new: acp_reset with a new id clears the thread.
    let (_sub, rx) = c.listen_channel("sessionManager", "onSessionEvent", Some(json!(sid)));
    std::thread::sleep(Duration::from_millis(50));
    c.new_conversation(&sid).unwrap();
    let ev = collect(&rx, |e, _| e["type"] == "acp_reset");
    th.apply_snapshot(Snapshot::default());
    let d = th.apply_event(ev.last().unwrap().clone()).unwrap();
    assert_eq!(d.inserted, 0);
    assert!(th.thread_items().is_empty());
    assert_ne!(th.acp_session_id.as_deref(), Some(old_id.as_str()));

    // /resume <id>: switches back; the old conversation replays.
    c.resume_conversation(&sid, &old_id).unwrap();
    let events = collect(&rx, |_, all| all.iter().filter(|x| x["type"] == "acp_update").count() >= 2);
    let reset = events.iter().find(|e| e["type"] == "acp_reset").unwrap();
    assert_eq!(reset["acpSessionId"], json!(old_id));

    // Skills: personal + this project's.
    let host = sb.claude_dir.join("skills/host-skill");
    std::fs::create_dir_all(&host).unwrap();
    std::fs::write(host.join("SKILL.md"), "---\nname: host-skill\ndescription: A personal skill\n---\nDo things.\n").unwrap();
    let proj = cwd.join(".claude/skills/proj-skill");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::write(proj.join("SKILL.md"), "---\nname: proj-skill\ndescription: A project skill\n---\nBody\n").unwrap();
    let all = c.list_skills(Some(cwd.to_str().unwrap())).unwrap();
    let mine = studio_core::composer::skills_for_project(&all, cwd.to_str().unwrap());
    let mut names: Vec<(String, String)> = mine.into_iter().map(|s| (s.name, s.scope)).collect();
    names.sort();
    assert_eq!(names, [("host-skill".into(), "host".into()), ("proj-skill".into(), "project".into())]);
}
