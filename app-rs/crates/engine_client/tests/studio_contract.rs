//! P2-M3 engine contract: the controller role (SESS-010 `setController`) and
//! the studio relay answered by the Rust app (STUDIO-001…008): a test client
//! stands in for the controller's MCP server (`studioRequest`), the app side
//! is `engine_client::studio::serve`. A real sandboxed daemon with the fake
//! adapter (replies "Echo: <text>", "slow" runs until cancelled), as in
//! tests/engine/agents.contract.test.mjs. Needs engine/dist.

use engine_client::sandbox::Sandbox;
use engine_client::studio::{serve, ClientOps, StudioResult, StudioTools};
use engine_client::{Client, Subscription};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use studio_core::app_messages::parse_app_message;
use studio_core::studio::NOT_CONTROLLER;

fn until<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn status(c: &Client, sid: &str) -> Option<String> {
    c.list_sessions().unwrap().into_iter().find(|m| m.id == sid).and_then(|m| m.claude_status)
}

/// The controller's MCP server calling a tool.
fn call(mcp: &Client, caller: &str, tool: &str, args: Value) -> StudioResult {
    mcp.studio_request(caller, tool, args, Duration::from_secs(120)).expect("studioRequest")
}

/// An app answering relayed calls; counts the requests it answered.
fn app(client: &Client) -> (Subscription, Arc<AtomicUsize>) {
    let n = Arc::new(AtomicUsize::new(0));
    let n2 = n.clone();
    let tools = Arc::new(StudioTools::new(ClientOps { client: client.clone() }));
    let sub = serve(client, tools, move |_, _| {
        n2.fetch_add(1, Ordering::SeqCst);
    });
    (sub, n)
}

#[test]
fn controller_role_and_relay() {
    let mut sb = Sandbox::new().expect("sandbox");
    let ui = sb.connect("rust-studio-app").expect("connect");
    let mcp = sb.connect("rust-studio-mcp").expect("connect");
    let cwd = sb.make_dir("dự-án").unwrap();
    let cwd = cwd.to_str().unwrap();
    let ctrl = ui.create_session(cwd, Some("Điều phối – ⌘")).unwrap().id;
    let target = ui.create_session(cwd, Some("Đích 🎯")).unwrap().id;

    // SESS-010: one controller at a time; the ids whose role changed.
    assert_eq!(ui.set_controller(Some(&ctrl)).unwrap(), vec![ctrl.clone()]);
    let mut changed = ui.set_controller(Some(&target)).unwrap();
    changed.sort();
    let mut both = vec![ctrl.clone(), target.clone()];
    both.sort();
    assert_eq!(changed, both);
    assert_eq!(ui.set_controller(None).unwrap(), vec![target.clone()]);
    let e = ui.set_controller(Some("nosuchid")).unwrap_err();
    assert!(e.message.contains("Unknown session nosuchid"), "{}", e.message);
    ui.set_controller(Some(&ctrl)).unwrap();
    let list = ui.list_sessions().unwrap();
    assert_eq!(list.iter().find(|m| m.id == ctrl).unwrap().controller, Some(true));
    assert_eq!(list.iter().find(|m| m.id == target).unwrap().controller, None);

    // No app subscribed: the engine answers itself.
    let r = call(&mcp, &ctrl, "list_sessions", json!({}));
    assert!(r.is_error && r.text.contains("not connected"), "{r:?}");

    let (_relay, answered) = app(&ui);

    // STUDIO-001: only the controller; unknown tools.
    let r = call(&mcp, &target, "list_sessions", json!({}));
    assert_eq!((r.is_error, r.text.as_str()), (true, NOT_CONTROLLER));
    let r = call(&mcp, &ctrl, "nope", json!({}));
    assert_eq!((r.is_error, r.text.as_str()), (true, "Unknown tool: nope"));

    // STUDIO-002
    let r = call(&mcp, &ctrl, "list_sessions", json!({}));
    assert!(!r.is_error, "{r:?}");
    assert!(r.text.starts_with("2 sessions (connected hosts: local):\n"), "{}", r.text);
    assert!(
        r.text.contains(&format!(
            "- \"Điều phối – ⌘\" (this session, the controller) — id: {ctrl} · status: idle · host: local · folder: {cwd}"
        )),
        "{}",
        r.text
    );
    assert!(r.text.contains(&format!("- \"Đích 🎯\" — id: {target} · status: idle")), "{}", r.text);
    let r = call(&mcp, &ctrl, "list_sessions", json!({ "status": ["running"] }));
    assert_eq!(r.text, "No matching sessions. Connected hosts: local.");

    // STUDIO-004 + STUDIO-008: delivered, labelled, waited for.
    let r = call(
        &mcp,
        &ctrl,
        "send_prompt",
        json!({ "session_id": target, "message": "chào – say hi 👋", "wait": true, "timeout_seconds": 60 }),
    );
    assert!(!r.is_error, "{r:?}");
    let label = format!("[Message from session \"Điều phối – ⌘\" ({ctrl}) via Agent Studio]\n\nchào – say hi 👋");
    assert!(
        r.text.starts_with(&format!("Session \"Đích 🎯\" ({target}): finished its turn.\n\nLatest turn:\nAssistant: Echo: ")),
        "{}",
        r.text
    );
    let snap = ui.snapshot(&target).unwrap().unwrap();
    let user = snap.events.iter().find(|e| e["type"] == "acp_user").expect("the delivered message");
    assert_eq!(user["blocks"][0]["text"], json!(label));
    // An ordinary user bubble in the target's chat, not an app message.
    assert_eq!(parse_app_message(&label, user["blocks"][0].get("_meta")), None);

    // Refusals.
    let r = call(&mcp, &ctrl, "send_prompt", json!({ "session_id": ctrl, "message": "hi" }));
    assert!(r.is_error && r.text.starts_with("That is your own session"), "{r:?}");
    let r = call(&mcp, &ctrl, "send_prompt", json!({ "session_id": target, "message": " " }));
    assert_eq!(r.text, "message is required.");
    let r = call(&mcp, &ctrl, "read_session", json!({ "session_id": "zzz" }));
    assert_eq!(r.text, "No session \"zzz\". Use list_sessions to find ids.");

    // STUDIO-003
    let r = call(&mcp, &ctrl, "read_session", json!({ "session_id": target, "turns": 5 }));
    assert!(r.text.contains("--- turn 1 of 1 ---\nUser: [Message from session"), "{}", r.text);
    assert!(r.text.contains("Assistant: Echo: [Message from session"), "{}", r.text);

    // STUDIO-005 on an idle session: at once.
    let r = call(&mcp, &ctrl, "wait_for_session", json!({ "session_id": target, "timeout_seconds": 5 }));
    assert!(r.text.starts_with(&format!("Session \"Đích 🎯\" ({target}): finished its turn.")), "{}", r.text);

    // STUDIO-007 on an idle session.
    let r = call(&mcp, &ctrl, "cancel_turn", json!({ "session_id": target }));
    assert_eq!(r.text, "Session \"Đích 🎯\" isn't running a turn.");

    // A turn that runs until cancelled.
    ui.prompt_text(&target, "slow").unwrap();
    until("target working", || (status(&ui, &target).as_deref() == Some("working")).then_some(()));
    let r = call(&mcp, &ctrl, "send_prompt", json!({ "session_id": target, "message": "hi" }));
    assert_eq!(r.text, "Session \"Đích 🎯\" is in the middle of a turn. Call wait_for_session first, then send.");
    let t0 = Instant::now();
    let r = call(&mcp, &ctrl, "wait_for_session", json!({ "session_id": target, "timeout_seconds": 1 }));
    assert!(r.text.contains("still working after 1s (call wait_for_session to keep waiting)"), "{}", r.text);
    assert!(t0.elapsed() < Duration::from_secs(5));
    let r = call(&mcp, &ctrl, "cancel_turn", json!({ "session_id": target }));
    assert_eq!(r.text, format!("Stopped the current turn of \"Đích 🎯\" ({target})."));
    until("target idle", || (status(&ui, &target).as_deref() != Some("working")).then_some(()));
    let r = call(&mcp, &ctrl, "read_session", json!({ "session_id": target, "turns": 1 }));
    assert!(r.text.contains("(turn interrupted)"), "{}", r.text);

    // STUDIO-006
    let r = call(&mcp, &ctrl, "create_session", json!({ "cwd": "relative/path" }));
    assert_eq!(r.text, "cwd must be an absolute folder path on the target host.");
    let r = call(&mcp, &ctrl, "create_session", json!({ "cwd": cwd, "host": "me@elsewhere" }));
    assert_eq!(r.text, "Host \"me@elsewhere\" isn't connected. Connected hosts: local.");
    let r = call(&mcp, &ctrl, "create_session", json!({ "cwd": cwd, "name": "Thăm dò 🔍", "message": "pwd", "wait": true }));
    assert!(!r.is_error, "{r:?}");
    let made = ui.list_sessions().unwrap().into_iter().find(|m| m.name == "Thăm dò 🔍").expect("the new session");
    assert!(r.text.starts_with(&format!("Started session \"Thăm dò 🔍\" ({}) on local in {cwd}.\n\n", made.id)), "{}", r.text);
    assert!(r.text.contains(": finished its turn.\n\nLatest turn:\nAssistant: Echo: [Message from session"), "{}", r.text);

    // Moving the role takes effect at once.
    ui.set_controller(Some(&target)).unwrap();
    let r = call(&mcp, &ctrl, "list_sessions", json!({}));
    assert_eq!(r.text, NOT_CONTROLLER);
    ui.set_controller(Some(&ctrl)).unwrap();

    // Two apps attached (e.g. Electron and the Rust app): every request is
    // claimed and answered once.
    let ui2 = sb.connect("rust-studio-app-2").expect("connect");
    let (_relay2, answered2) = app(&ui2);
    let before = answered.load(Ordering::SeqCst) + answered2.load(Ordering::SeqCst);
    for _ in 0..6 {
        let r = call(&mcp, &ctrl, "list_sessions", json!({}));
        assert!(r.text.starts_with("3 sessions"), "{}", r.text);
    }
    // on_done runs after the answer: give the last one a moment.
    until("answers counted", || (answered.load(Ordering::SeqCst) + answered2.load(Ordering::SeqCst) == before + 6).then_some(()));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(answered.load(Ordering::SeqCst) + answered2.load(Ordering::SeqCst), before + 6, "no request answered twice");
}
