//! M5 engine contract: reconnect + resync (CHAT-003/005) against a real
//! sandboxed daemon — the socket dropped mid-reply, and the daemon killed
//! (SIGKILL) mid-reply and started again by `connect-info` — then the
//! pickers (MODEL-001…004), session actions (SESS-007…009, SESS-011) and
//! `listProjects` (SESS-001). The fake adapter's `stream N` prompt sends N
//! chunks 40 ms apart.

use engine_client::hub::{self, attach};
use engine_client::sandbox::Sandbox;
use engine_client::thread::ThreadItem;
use engine_client::{Client, SessionThread, Snapshot};
use serde_json::Value;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};
use studio_core::models::ModelPicker;

const T: Duration = Duration::from_secs(20);

fn until<R>(what: &str, mut f: impl FnMut() -> Option<R>) -> R {
    let end = Instant::now() + T;
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn ready(c: &Client, sid: &str) -> Snapshot {
    until("session ready", || c.snapshot(sid).unwrap().filter(|s| s.acp_session_id.is_some() && s.mode_state.is_some()))
}

fn new_session(sb: &Sandbox, c: &Client) -> String {
    let cwd = sb.make_dir("proj").unwrap();
    let meta = c.create_session(cwd.to_str().unwrap(), None).unwrap();
    ready(c, &meta.id);
    meta.id
}

/// Attach `t` (subscribe, then snapshot) on `c`; events go to the returned channel.
fn attach_thread(c: &Client, sid: &str, t: &mut SessionThread) -> (engine_client::Subscription, Receiver<Value>) {
    let (tx, rx) = channel();
    let (sub, snap) = attach(c, sid, move |e| {
        let _ = tx.send(e);
    });
    // Events that raced the snapshot reach the thread first (they are buffered).
    while let Ok(e) = rx.try_recv() {
        t.apply_event(e);
    }
    t.apply_snapshot(snap.unwrap().expect("session exists"));
    (sub, rx)
}

/// Apply events until `pred(t)` holds.
fn pump(rx: &Receiver<Value>, t: &mut SessionThread, what: &str, pred: impl Fn(&SessionThread) -> bool) {
    let end = Instant::now() + T;
    while !pred(t) {
        let left = end.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "timed out waiting for {what}; items: {:?}", t.thread_items());
        if let Ok(e) = rx.recv_timeout(left.min(Duration::from_millis(200))) {
            t.apply_event(e);
        }
    }
}

/// Apply events until none arrived for `quiet`.
fn settle(rx: &Receiver<Value>, t: &mut SessionThread, quiet: Duration) {
    while let Ok(e) = rx.recv_timeout(quiet) {
        t.apply_event(e);
    }
}

fn assistant_text(t: &SessionThread) -> String {
    t.thread_items()
        .iter()
        .filter_map(|i| match i {
            ThreadItem::Assistant { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("|")
}

fn users(t: &SessionThread) -> Vec<String> {
    t.thread_items()
        .iter()
        .filter_map(|i| match i {
            ThreadItem::User { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn fresh_items(connect: &hub::Connector, sid: &str) -> Vec<ThreadItem> {
    let c = connect().unwrap();
    let mut t = SessionThread::new();
    let (_sub, rx) = attach_thread(&c, sid, &mut t);
    settle(&rx, &mut t, Duration::from_millis(300));
    t.items()
}

fn quick_sleep(d: Duration) -> bool {
    std::thread::sleep(d.min(Duration::from_millis(100)));
    true
}

#[test]
fn resync_after_socket_drop_mid_reply_has_no_duplicates_or_gaps() {
    let sb = Sandbox::new().expect("sandbox");
    let connect = sb.connector("rust-m5-reconnect");
    let c1 = connect().unwrap();
    let sid = new_session(&sb, &c1);
    let mut t = SessionThread::new();
    let (sub1, rx1) = attach_thread(&c1, &sid, &mut t);

    c1.prompt_text(&sid, "stream 40").unwrap();
    pump(&rx1, &mut t, "first chunks", |t| assistant_text(t).contains("chunk 5 "));

    // The transport drops; the daemon keeps streaming chunks nobody receives live.
    c1.close();
    until("client closed", || c1.is_closed().then_some(()));
    drop(sub1);
    std::thread::sleep(Duration::from_millis(400));

    let mut attempts = 0;
    let c2 = hub::reconnect(&*connect, quick_sleep, || 0, |n| attempts = n).expect("reconnected");
    assert_eq!(attempts, 1, "the daemon is still up: the first attempt connects");
    t.begin_resync();
    let (_sub2, rx2) = attach_thread(&c2, &sid, &mut t);
    pump(&rx2, &mut t, "turn finished", |t| t.claude_status.as_deref() == Some("idle") && assistant_text(t).contains("chunk 40 "));
    settle(&rx2, &mut t, Duration::from_millis(200));

    let expected: String = (1..=40).map(|i| format!("chunk {i} ")).collect();
    assert_eq!(assistant_text(&t), expected, "every chunk exactly once, in order");
    assert_eq!(users(&t), vec!["stream 40".to_string()]);
    assert_eq!(t.items(), fresh_items(&connect, &sid), "same thread as a fresh attach");
}

#[test]
fn resync_after_daemon_killed_mid_reply() {
    let mut sb = Sandbox::new().expect("sandbox");
    let connect = sb.connector("rust-m5-reconnect");
    let c1 = connect().unwrap();
    let sid = new_session(&sb, &c1);
    let mut t = SessionThread::new();
    let (_sub1, rx1) = attach_thread(&c1, &sid, &mut t);

    c1.prompt_text(&sid, "hello").unwrap();
    pump(&rx1, &mut t, "echo", |t| t.claude_status.as_deref() == Some("idle") && assistant_text(t) == "Echo: hello");
    c1.prompt_text(&sid, "stream 400").unwrap();
    pump(&rx1, &mut t, "streaming", |t| assistant_text(t).contains("chunk 3 "));

    let old_pid = sb.pid();
    let closed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = closed.clone();
    c1.on_close(move || flag.store(true, std::sync::atomic::Ordering::SeqCst));
    sb.kill_daemon();
    until("on_close fired", || closed.load(std::sync::atomic::Ordering::SeqCst).then_some(()));
    // A call on the dead connection fails as a transport error.
    assert_eq!(c1.ping().unwrap_err().kind, 0);

    // connect-info starts a new daemon; the session comes back suspended and
    // resumes (replaying its transcript) on the snapshot.
    let c2 = hub::reconnect(&*connect, quick_sleep, || 0, |_| {}).expect("reconnected to a new daemon");
    assert_ne!(sb.pid(), old_pid, "a new daemon");
    t.begin_resync();
    let (_sub2, rx2) = attach_thread(&c2, &sid, &mut t);
    pump(&rx2, &mut t, "replay", |t| users(t).len() == 2 && assistant_text(t).starts_with("Echo: hello"));
    settle(&rx2, &mut t, Duration::from_millis(600));

    assert_eq!(users(&t), vec!["hello".to_string(), "stream 400".to_string()], "no duplicate prompts after the replay");
    assert!(!assistant_text(&t).contains("chunk 1 "), "the killed reply's partial chunks were never stored: gone, as for any client");
    assert_eq!(t.items(), fresh_items(&connect, &sid), "same thread as a fresh attach");
}

#[test]
fn reconnect_gives_up_when_the_engine_cannot_start() {
    let mut sb = Sandbox::new().expect("sandbox");
    let c1 = sb.connector("rust-m5")().unwrap();
    // Break the engine install so connect-info fails: every attempt errors.
    std::fs::remove_file(sb.engine_dir.join("dist/daemon.js")).unwrap();
    sb.kill_daemon();
    until("closed", || c1.is_closed().then_some(()));
    let connect = sb.connector("rust-m5");
    let mut attempts = 0;
    let got = hub::reconnect(&*connect, |_| true, || 0, |n| attempts = n);
    assert!(got.is_none());
    assert_eq!(attempts, 10, "Electron's 10 attempts, then 'Connection lost.'");
}

#[test]
fn pickers_follow_mode_model_and_effort_changes() {
    let sb = Sandbox::new().expect("sandbox");
    let c = sb.connector("rust-m5")().unwrap();
    let sid = new_session(&sb, &c);
    let mut t = SessionThread::new();
    let (_sub, rx) = attach_thread(&c, &sid, &mut t);

    let tb = t.pickers.toolbar();
    assert!(!tb.placeholders);
    assert_eq!(tb.mode.as_ref().unwrap().label, "Default");
    assert_eq!(tb.effort.as_ref().unwrap().label, "Low");
    let Some(ModelPicker::Menu { label, legacy, start_open, .. }) = tb.model else { panic!("model menu") };
    assert_eq!(label, "Fake Sonnet");
    assert_eq!(legacy, vec!["claude-opus-4-1".to_string()], "the pinned id goes under More models");
    assert!(!start_open);

    // MODEL-001: optimistic, then confirmed by acp_mode.
    t.pickers.set_mode_local("plan");
    assert_eq!(t.pickers.toolbar().mode.unwrap().label, "Plan");
    c.set_mode(&sid, "acceptEdits").unwrap();
    pump(&rx, &mut t, "acp_mode", |t| t.pickers.mode_state.as_ref().is_some_and(|m| m.current_mode_id == "acceptEdits"));

    // MODEL-002/004: a legacy model without effort levels hides the effort picker.
    t.pickers.set_model_local("claude-opus-4-1");
    c.set_model(&sid, "claude-opus-4-1").unwrap();
    pump(&rx, &mut t, "acp_model", |t| t.pickers.model.as_deref() == Some("claude-opus-4-1") && t.pickers.effort_state.is_none());
    let tb = t.pickers.toolbar();
    assert!(tb.effort.is_none());
    assert!(matches!(tb.model, Some(ModelPicker::Menu { start_open: true, .. })), "More models starts open on a legacy model");
    assert_eq!(t.pickers.pending_model_id, None, "the engine confirmed");
    // CHAT-017: the switch notice is a stored thread item.
    pump(&rx, &mut t, "notice", |t| {
        t.thread_items().iter().any(|i| matches!(i, ThreadItem::Notice { text, .. } if text == "Switched to Opus 4.1"))
    });

    c.set_model(&sid, "fake-opus").unwrap();
    pump(&rx, &mut t, "effort back", |t| t.pickers.effort_state.is_some());
    c.set_effort(&sid, "high").unwrap();
    pump(&rx, &mut t, "acp_effort", |t| t.pickers.toolbar().effort.is_some_and(|e| e.label == "High"));
}

#[test]
fn session_actions_rename_regenerate_restart_kill_and_projects() {
    let sb = Sandbox::new().expect("sandbox");
    let connect = sb.connector("rust-m5");
    let c = connect().unwrap();
    let sid = new_session(&sb, &c);
    let mut t = SessionThread::new();
    let (sub, rx) = attach_thread(&c, &sid, &mut t);
    c.prompt_text(&sid, "hello").unwrap();
    pump(&rx, &mut t, "echo", |t| t.claude_status.as_deref() == Some("idle") && assistant_text(t) == "Echo: hello");

    // SESS-007: rename locks the title.
    let m = c.rename(&sid, "My session").unwrap().unwrap();
    assert_eq!((m.name.as_str(), m.title_locked), ("My session", Some(true)));
    assert!(c.rename("nope", "x").unwrap().is_none());
    // SESS-008: no Claude credentials in the sandbox → null, no error.
    assert!(c.regenerate_title(&sid).unwrap().is_none());

    // SESS-009: restart, then re-subscribe + re-snapshot (the old subscription goes deaf).
    assert!(c.restart(&sid).unwrap());
    drop(sub);
    t.begin_resync();
    let (_sub2, rx2) = attach_thread(&c, &sid, &mut t);
    pump(&rx2, &mut t, "reloaded", |t| users(t) == ["hello"] && assistant_text(t) == "Echo: hello");
    settle(&rx2, &mut t, Duration::from_millis(400));
    assert_eq!(users(&t), ["hello"], "no duplicates after the restart's reload");
    c.prompt_text(&sid, "after").unwrap();
    pump(&rx2, &mut t, "live again", |t| assistant_text(t).ends_with("Echo: after"));
    assert!(!c.restart("nope").unwrap());

    // SESS-001: the project shows up in listProjects (it has a transcript now).
    let cwd = sb.root.join("proj");
    let projects = c.list_projects().unwrap();
    assert!(projects.iter().any(|p| p.cwd == cwd.to_str().unwrap() && p.name == "proj"), "{projects:?}");

    // SESS-011
    assert!(c.kill(&sid).unwrap());
    until("gone from the list", || (!c.list_sessions().unwrap().iter().any(|m| m.id == sid)).then_some(()));
}
