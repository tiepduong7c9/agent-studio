//! The studio relay (STUDIO-001…008, ENGINE-PROTOCOL §7): the controller
//! session's agent-studio MCP tool calls reach every attached app as
//! `onStudioRequest`; the app claims each one (`studioClaim` — first app wins,
//! so the Rust app and Electron never both act), runs it and answers with
//! `studioRespond`. Port of `src/main/studio-tools.ts`: [`StudioTools`] runs a
//! request against [`StudioOps`] (engines; a fake in the fixture test), the
//! texts and argument rules are `studio_core::studio`. Blocking: [`serve`]
//! runs each request on its own thread.

use crate::api::SM;
use crate::client::{Client, Subscription};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use studio_core::session::SessionMeta;
use studio_core::studio::{
    block_text, err, format_turns, host_key_of, hosts_text, js_str, labelled, list_text, no_session, ok, outcome_text, str_arg, turns_arg,
    valid_cwd, wait_seconds, Outcome, NOT_CONTROLLER, TAKE_MESSAGE_S, TOOLS,
};
pub use studio_core::studio::{StudioRequest, StudioResult};

/// A session's live events until dropped.
pub struct Watch {
    pub rx: Receiver<Value>,
    _guard: Box<dyn Send>,
}

impl Watch {
    pub fn new(rx: Receiver<Value>, guard: impl Send + 'static) -> Self {
        Watch { rx, _guard: Box::new(guard) }
    }
}

/// What the tools need from the engines (`StudioOps` in studio-tools.ts).
/// Errors are the message an exception would carry.
pub trait StudioOps: Send + Sync {
    /// Every session on every connected host (remote ones with `host`).
    fn list(&self) -> Result<Vec<SessionMeta>, String>;
    /// Connected host keys: 'local' | 'ssh:user@host'.
    fn host_keys(&self) -> Vec<String>;
    /// The session's events; None for an unknown sid.
    fn snapshot(&self, sid: &str) -> Result<Option<Vec<Value>>, String>;
    fn prompt(&self, sid: &str, blocks: Value) -> Result<(), String>;
    fn cancel(&self, sid: &str) -> Result<(), String>;
    fn create(&self, host_key: &str, cwd: &str, name: Option<&str>) -> Result<SessionMeta, String>;
    fn watch(&self, sid: &str) -> Result<Watch, String>;
}

/// How a delivery ended (`deliver`).
enum Delivery {
    Ended(Outcome),
    Sent,
    Busy,
    Failed,
}

const POLL: Duration = Duration::from_secs(3);
/// The list catches up with a turn starting before its status is trusted.
const POLL_GRACE: Duration = Duration::from_secs(4);
/// After acp_stop / acp_error the idle status normally follows; don't hang if it never does.
const STOP_GRACE: Duration = Duration::from_secs(2);

pub struct StudioTools<O> {
    ops: O,
    /// Sessions a message is being delivered to (checking "busy?" and then
    /// prompting isn't atomic: parallel sends must not both land mid-turn).
    delivering: Mutex<HashSet<String>>,
}

impl<O: StudioOps> StudioTools<O> {
    pub fn new(ops: O) -> Self {
        StudioTools { ops, delivering: Mutex::new(HashSet::new()) }
    }

    pub fn ops(&self) -> &O {
        &self.ops
    }

    /// Answer one request (never fails: errors become an error result).
    pub fn run(&self, req: &StudioRequest) -> StudioResult {
        if !TOOLS.contains(&req.tool.as_str()) {
            return err(format!("Unknown tool: {}", req.tool));
        }
        match self.run_checked(req) {
            Ok(r) => r,
            Err(e) => err(format!("Agent Studio couldn't do that: {e}")),
        }
    }

    fn find(&self, sid: Option<&Value>) -> Result<Option<SessionMeta>, String> {
        let Some(sid) = sid.and_then(Value::as_str).filter(|s| !s.is_empty()) else { return Ok(None) };
        Ok(self.ops.list()?.into_iter().find(|s| s.id == sid))
    }

    fn run_checked(&self, req: &StudioRequest) -> Result<StudioResult, String> {
        let caller = self.find(Some(&json!(req.caller_sid)))?;
        // Moving the role takes effect at once; only a local controller.
        let is_controller = caller.as_ref().is_some_and(|c| c.controller == Some(true) && c.host.as_deref().is_none_or(str::is_empty));
        if !is_controller {
            return Ok(err(NOT_CONTROLLER));
        }
        let empty = json!({});
        let args = if req.args.is_object() { &req.args } else { &empty };
        let caller_sid = req.caller_sid.as_str();
        match req.tool.as_str() {
            "list_sessions" => Ok(ok(list_text(&self.ops.list()?, args, &self.ops.host_keys(), caller_sid))),
            "read_session" => {
                let Some(s) = self.find(args.get("session_id"))? else { return Ok(no_session(args.get("session_id"))) };
                let events = self.ops.snapshot(&s.id)?;
                Ok(ok(format_turns(&s, events.as_deref(), turns_arg(args.get("turns")))))
            }
            "send_prompt" => {
                let Some(s) = self.find(args.get("session_id"))? else { return Ok(no_session(args.get("session_id"))) };
                if s.id == caller_sid {
                    return Ok(err("That is your own session — you cannot send a prompt to yourself."));
                }
                let Some(message) = args.get("message").and_then(Value::as_str).filter(|m| !m.trim().is_empty()) else {
                    return Ok(err("message is required."));
                };
                match s.claude_status.as_deref() {
                    Some("working") => {
                        return Ok(err(format!("Session \"{}\" is in the middle of a turn. Call wait_for_session first, then send.", s.name)))
                    }
                    Some("waiting") => {
                        return Ok(err(format!(
                            "Session \"{}\" is waiting for the user to answer a prompt in Agent Studio; it can't take a new message until they do.",
                            s.name
                        )))
                    }
                    _ => {}
                }
                let blocks = self.labelled(caller_sid, message)?;
                let seconds = wait_seconds(args.get("timeout_seconds"));
                let wait = wants_wait(args).then_some(seconds);
                Ok(match self.deliver(&s.id, blocks, wait)? {
                    Delivery::Busy => {
                        err(format!("Another message to \"{}\" is still being delivered. Wait for it, then try again.", s.name))
                    }
                    Delivery::Failed => {
                        err(format!("\"{}\" didn't take the message (it may have failed to start). Check it with read_session.", s.name))
                    }
                    Delivery::Sent => {
                        ok(format!("Sent to \"{}\" ({}). Use wait_for_session or read_session to see the reply.", s.name, s.id))
                    }
                    Delivery::Ended(o) => ok(self.outcome_text(&s, o, seconds)),
                })
            }
            "wait_for_session" => {
                let Some(s) = self.find(args.get("session_id"))? else { return Ok(no_session(args.get("session_id"))) };
                if s.id == caller_sid {
                    return Ok(err("That is your own session — waiting on it would never finish."));
                }
                let seconds = wait_seconds(args.get("timeout_seconds"));
                let o = self.wait_for_turn(&s.id, seconds)?;
                Ok(ok(self.outcome_text(&s, o, seconds)))
            }
            "create_session" => {
                let Some(cwd) = args.get("cwd").and_then(Value::as_str).filter(|c| valid_cwd(c)) else {
                    return Ok(err("cwd must be an absolute folder path on the target host."));
                };
                let key = host_key_of(args.get("host").and_then(Value::as_str));
                let keys = self.ops.host_keys();
                if !keys.contains(&key) {
                    return Ok(err(format!(
                        "Host \"{}\" isn't connected. Connected hosts: {}.",
                        js_str(args.get("host")),
                        hosts_text(&keys)
                    )));
                }
                let meta = self.ops.create(&key, cwd, str_arg(args, "name"))?;
                let host = if key == "local" { "local" } else { key.get(4..).unwrap_or("") };
                let at = format!("\"{}\" ({}) on {host} in {}", meta.name, meta.id, meta.cwd);
                let Some(message) = args.get("message").and_then(Value::as_str).filter(|m| !m.trim().is_empty()) else {
                    return Ok(ok(format!("Started session {at}.")));
                };
                let blocks = self.labelled(caller_sid, message)?;
                let seconds = wait_seconds(args.get("timeout_seconds"));
                let wait = wants_wait(args).then_some(seconds);
                Ok(match self.deliver(&meta.id, blocks, wait)? {
                    Delivery::Busy | Delivery::Failed => {
                        err(format!("Started session {at}, but it didn't take the message. Check it with read_session."))
                    }
                    Delivery::Sent => {
                        ok(format!("Started session {at} and sent the message. Use wait_for_session or read_session to see the reply."))
                    }
                    Delivery::Ended(o) => ok(format!("Started session {at}.\n\n{}", self.outcome_text(&meta, o, seconds))),
                })
            }
            "cancel_turn" => {
                let Some(s) = self.find(args.get("session_id"))? else { return Ok(no_session(args.get("session_id"))) };
                if s.id == caller_sid {
                    return Ok(err("That is your own session."));
                }
                if !matches!(s.claude_status.as_deref(), Some("working") | Some("waiting")) {
                    return Ok(ok(format!("Session \"{}\" isn't running a turn.", s.name)));
                }
                self.ops.cancel(&s.id)?;
                Ok(ok(format!("Stopped the current turn of \"{}\" ({}).", s.name, s.id)))
            }
            other => Ok(err(format!("Unknown tool: {other}"))),
        }
    }

    fn labelled(&self, caller_sid: &str, message: &str) -> Result<Value, String> {
        let caller = self.find(Some(&json!(caller_sid)))?;
        Ok(labelled(caller.as_ref().map(|c| c.name.as_str()), caller_sid, message))
    }

    fn outcome_text(&self, s: &SessionMeta, o: Outcome, seconds: u64) -> String {
        let events = self.ops.snapshot(&s.id).ok().flatten();
        outcome_text(s, o, seconds, events.as_deref())
    }

    /// Send `blocks` to `sid`: `Sent` once the session took the message (its
    /// own acp_user for it shows up), or with `wait` the outcome of that turn.
    /// Only events after the message count, so a status left over from
    /// before it can't end the wait early.
    fn deliver(&self, sid: &str, blocks: Value, wait: Option<u64>) -> Result<Delivery, String> {
        if !self.delivering.lock().unwrap().insert(sid.to_string()) {
            return Ok(Delivery::Busy);
        }
        let text = block_text(Some(&blocks));
        let r = (|| -> Result<(Outcome, bool), String> {
            let w = self.ops.watch(sid)?;
            self.ops.prompt(sid, blocks)?;
            Ok(self.follow(sid, &w, wait.unwrap_or(TAKE_MESSAGE_S), Some((&text, wait.is_some()))))
        })();
        self.delivering.lock().unwrap().remove(sid);
        let (outcome, taken) = r?;
        Ok(if !taken {
            Delivery::Failed
        } else if wait.is_none() {
            Delivery::Sent
        } else {
            Delivery::Ended(outcome)
        })
    }

    /// Wait for a turn already under way (no message sent by us).
    fn wait_for_turn(&self, sid: &str, seconds: u64) -> Result<Outcome, String> {
        let w = self.ops.watch(sid)?;
        let Some(s) = self.find(Some(&json!(sid)))? else { return Ok(Outcome::Exited) };
        match s.claude_status.as_deref() {
            Some("waiting") => Ok(Outcome::Waiting),
            Some("working") => Ok(self.follow(sid, &w, seconds, None).0),
            _ => Ok(Outcome::Done),
        }
    }

    /// Follow `sid` until it stops working (`tracker` in studio-tools.ts):
    /// it finished its turn, paused for the user, or its process ended; or
    /// `seconds` passed. With `deliver = (text, wait)` following starts once
    /// the session's own acp_user for `text` arrives (within 60 s, else a
    /// timeout); without `wait` that ends it. Returns (outcome, taken).
    fn follow(&self, sid: &str, w: &Watch, seconds: u64, deliver: Option<(&str, bool)>) -> (Outcome, bool) {
        let start = Instant::now();
        let total = start + Duration::from_secs(seconds);
        let take_by = start + Duration::from_secs(TAKE_MESSAGE_S);
        let mut taken = deliver.is_none();
        let mut following = deliver.is_none();
        let mut followed_at = start;
        let mut stop_at: Option<Instant> = None;
        let mut next_poll = start + POLL;
        loop {
            let now = Instant::now();
            if now >= total || (!taken && now >= take_by) {
                return (Outcome::Timeout, taken);
            }
            if stop_at.is_some_and(|t| now >= t) {
                return (Outcome::Done, taken);
            }
            if now >= next_poll {
                next_poll += POLL;
                if following && now.duration_since(followed_at) >= POLL_GRACE {
                    match self.find(Some(&json!(sid))).ok().flatten() {
                        None => return (Outcome::Exited, taken),
                        Some(s) if s.claude_status.as_deref() == Some("waiting") => return (Outcome::Waiting, taken),
                        Some(s) if s.claude_status.as_deref() != Some("working") => return (Outcome::Done, taken),
                        _ => {}
                    }
                }
            }
            let mut wake = total.min(next_poll);
            if !taken {
                wake = wake.min(take_by);
            }
            if let Some(t) = stop_at {
                wake = wake.min(t);
            }
            let e = match w.rx.recv_timeout(wake.saturating_duration_since(now)) {
                Ok(e) => e,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => {
                    std::thread::sleep(wake.saturating_duration_since(now));
                    continue;
                }
            };
            let ty = e.get("type").and_then(Value::as_str).unwrap_or("");
            if let Some((text, wait)) = deliver {
                if !taken && ty == "acp_user" && block_text(e.get("blocks")) == text {
                    taken = true;
                    self.delivering.lock().unwrap().remove(sid);
                    if !wait {
                        return (Outcome::Done, true);
                    }
                    following = true;
                    followed_at = Instant::now();
                }
            }
            if !following {
                continue;
            }
            let unresolved = || matches!(e.get("resolved"), None | Some(Value::Null) | Some(Value::Bool(false)));
            match ty {
                "acp_status" => match e.get("claudeStatus").and_then(Value::as_str) {
                    Some("waiting") => return (Outcome::Waiting, taken),
                    Some("idle") => return (Outcome::Done, taken),
                    _ => {}
                },
                "acp_permission" | "acp_elicitation" if unresolved() => return (Outcome::Waiting, taken),
                "acp_stop" | "acp_error" => stop_at = Some(Instant::now() + STOP_GRACE),
                "exit" => return (Outcome::Exited, taken),
                _ => {}
            }
        }
    }
}

fn wants_wait(args: &Value) -> bool {
    match args.get("wait") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(_) => true,
    }
}

// ── against the local engine ─────────────────────────────────────────────────

/// [`StudioOps`] over one engine connection: the local host (SSH hosts join
/// in Phase 3).
pub struct ClientOps {
    pub client: Client,
}

impl StudioOps for ClientOps {
    fn list(&self) -> Result<Vec<SessionMeta>, String> {
        self.client.list_sessions().map_err(|e| e.message)
    }
    fn host_keys(&self) -> Vec<String> {
        vec!["local".into()]
    }
    fn snapshot(&self, sid: &str) -> Result<Option<Vec<Value>>, String> {
        self.client.snapshot(sid).map(|s| s.map(|s| s.events)).map_err(|e| e.message)
    }
    fn prompt(&self, sid: &str, blocks: Value) -> Result<(), String> {
        self.client.prompt(sid, blocks).map_err(|e| e.message)
    }
    fn cancel(&self, sid: &str) -> Result<(), String> {
        self.client.cancel(sid).map_err(|e| e.message)
    }
    fn create(&self, host_key: &str, cwd: &str, name: Option<&str>) -> Result<SessionMeta, String> {
        if host_key != "local" {
            return Err(format!("Host {host_key} isn't connected"));
        }
        self.client.create_session(cwd, name).map_err(|e| e.message)
    }
    fn watch(&self, sid: &str) -> Result<Watch, String> {
        let (sub, rx) = self.client.listen_channel(SM, "onSessionEvent", Some(json!(sid)));
        Ok(Watch::new(rx, sub))
    }
}

/// Answer this engine's relayed tool calls until the subscription drops:
/// each request on its own thread — claim (act only on true), run, respond.
/// `on_done(request, result)` after each answered one (logging, probes).
pub fn serve(
    client: &Client,
    tools: Arc<StudioTools<ClientOps>>,
    on_done: impl Fn(&StudioRequest, &StudioResult) + Send + Sync + 'static,
) -> Subscription {
    let c = client.clone();
    let on_done = Arc::new(on_done);
    client.listen(SM, "onStudioRequest", None, move |v| {
        let Ok(req) = serde_json::from_value::<StudioRequest>(v) else { return };
        let (c, tools, on_done) = (c.clone(), tools.clone(), on_done.clone());
        let _ = std::thread::Builder::new().name("studio-relay".into()).spawn(move || {
            if !c.studio_claim(&req.id).unwrap_or(false) {
                return;
            }
            let result = tools.run(&req);
            let _ = c.studio_respond(&req.id, &result);
            on_done(&req, &result);
        });
    })
}
