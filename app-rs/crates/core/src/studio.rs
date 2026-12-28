//! The agent-studio MCP tools the app answers for the controller session
//! (STUDIO-001…008): the pure half of `src/main/studio-tools.ts` — lanes,
//! session lines, turns read from a session's events, clipping, argument
//! rules and the texts. The half that talks to engines and waits for turns is
//! `engine_client::studio`; together they run the shared fixture
//! `studio-tools.json`. Text lengths count UTF-16 code units, as JS does (a
//! clip never splits a character, where JS could split a surrogate pair).

use crate::session::SessionMeta;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;

pub const DEFAULT_WAIT_S: u64 = 300;
pub const MAX_WAIT_S: u64 = 1800;
pub const MAX_TEXT: usize = 4000;
/// How long a session gets to take a delivered message (a dormant one resumes first).
pub const TAKE_MESSAGE_S: u64 = 60;

pub const NOT_CONTROLLER: &str = "Only the controller session can use the Agent Studio tools. In Agent Studio, right-click a session on this machine and choose \"Make Controller Session\".";

/// `StudioResult { text, isError? }`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct StudioResult {
    pub text: String,
    #[serde(rename = "isError", default, skip_serializing_if = "std::ops::Not::not")]
    pub is_error: bool,
}

pub fn ok(text: impl Into<String>) -> StudioResult {
    StudioResult { text: text.into(), is_error: false }
}

pub fn err(text: impl Into<String>) -> StudioResult {
    StudioResult { text: text.into(), is_error: true }
}

/// `StudioRequest { id, callerSid, tool, args }`.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioRequest {
    pub id: String,
    pub caller_sid: String,
    pub tool: String,
    #[serde(default)]
    pub args: Value,
}

/// The tools the controller's MCP server offers.
pub const TOOLS: [&str; 6] = ["list_sessions", "read_session", "send_prompt", "wait_for_session", "create_session", "cancel_turn"];

/// The board's lanes minus "done while you weren't looking" (`laneOf`).
pub fn lane_of(s: &SessionMeta) -> &'static str {
    let cs = s.claude_status.as_deref();
    if s.status == "exited" || cs == Some("waiting") {
        "needs_you"
    } else if cs == Some("working") {
        "running"
    } else if s.schedule.is_some() {
        "scheduled"
    } else {
        "idle"
    }
}

/// `s.host ?? 'local'`.
pub fn host_label(s: &SessionMeta) -> &str {
    s.host.as_deref().unwrap_or("local")
}

/// `hostKeyOf`: 'local' | 'ssh:user@host'.
pub fn host_key_of(host: Option<&str>) -> String {
    match host {
        None | Some("") | Some("local") => "local".into(),
        Some(h) if h.starts_with("ssh:") => h.into(),
        Some(h) => format!("ssh:{h}"),
    }
}

/// "local, user@host" for the connected host keys.
pub fn hosts_text(keys: &[String]) -> String {
    keys.iter().map(|k| if k == "local" { "local" } else { k.get(4..).unwrap_or("") }).collect::<Vec<_>>().join(", ")
}

/// A JS template-literal rendering of an argument (`${args.x}`).
pub fn js_str(v: Option<&Value>) -> String {
    match v {
        None => "undefined".into(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) => "null".into(),
        Some(Value::Array(a)) => a.iter().map(|x| if x.is_null() { String::new() } else { js_str(Some(x)) }).collect::<Vec<_>>().join(","),
        Some(Value::Object(_)) => "[object Object]".into(),
        Some(v) => v.to_string(),
    }
}

/// A non-empty string argument.
pub fn str_arg<'a>(args: &'a Value, k: &str) -> Option<&'a str> {
    args.get(k).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// JS `Math.round`.
fn js_round(n: f64) -> f64 {
    (n + 0.5).floor()
}

/// `waitSeconds`: a finite number (default 300), rounded, 1…1800.
pub fn wait_seconds(v: Option<&Value>) -> u64 {
    let n = v.and_then(Value::as_f64).filter(|n| n.is_finite()).unwrap_or(DEFAULT_WAIT_S as f64);
    js_round(n).clamp(1.0, MAX_WAIT_S as f64) as u64
}

/// read_session's `turns`: a number, rounded, 1…20; default 3.
pub fn turns_arg(v: Option<&Value>) -> usize {
    match v.and_then(Value::as_f64) {
        Some(n) => js_round(n).clamp(1.0, 20.0) as usize,
        None => 3,
    }
}

/// create_session's `cwd`: `^(\/|~(\/|$)|[A-Za-z]:[\\/])`.
pub fn valid_cwd(cwd: &str) -> bool {
    let b = cwd.as_bytes();
    cwd.starts_with('/')
        || cwd == "~"
        || cwd.starts_with("~/")
        || (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// Byte index after the first `units` UTF-16 units (never inside a char).
fn utf16_prefix_end(s: &str, units: usize) -> usize {
    let mut n = 0;
    for (i, c) in s.char_indices() {
        if n + c.len_utf16() > units {
            return i;
        }
        n += c.len_utf16();
    }
    s.len()
}

/// Byte index where the last `units` UTF-16 units start (never inside a char).
fn utf16_suffix_start(s: &str, units: usize) -> usize {
    let mut n = 0;
    for (i, c) in s.char_indices().rev() {
        if n + c.len_utf16() > units {
            return i + c.len_utf8();
        }
        n += c.len_utf16();
    }
    0
}

/// `clip`: trimmed; longer than `max` keeps both ends with a middle note.
pub fn clip(text: &str, max: usize) -> String {
    let t = text.trim();
    let len = utf16_len(t);
    if len <= max {
        return t.into();
    }
    let half = max / 2;
    format!("{}\n… [{} characters omitted] …\n{}", &t[..utf16_prefix_end(t, half)], len - max, &t[utf16_suffix_start(t, half)..])
}

/// `blockText`: the text blocks joined.
pub fn block_text(blocks: Option<&Value>) -> String {
    blocks.and_then(Value::as_array).map(|a| a.iter().filter_map(|b| b.get("text").and_then(Value::as_str)).collect()).unwrap_or_default()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Turn {
    pub user: String,
    pub parts: Vec<String>,
    pub pending: Vec<String>,
}

fn truthy_str<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str).filter(|s| !s.is_empty())
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(_) => true,
    }
}

/// `turnsOf`: a session's history as turns — what the user sent, then the
/// agent's replies and tool calls in order, plus anything left waiting.
pub fn turns_of(events: &[Value]) -> Vec<Turn> {
    struct Tool {
        title: String,
        status: String,
        at: usize,
    }
    let mut turns: Vec<Turn> = Vec::new();
    let mut text = String::new();
    let mut tools: HashMap<String, Tool> = HashMap::new();
    fn flush(turns: &mut [Turn], text: &mut String) {
        if let Some(cur) = turns.last_mut() {
            if !text.trim().is_empty() {
                cur.parts.push(format!("Assistant: {}", clip(text, MAX_TEXT)));
            }
        }
        text.clear();
    }
    for e in events {
        let ty = e.get("type").and_then(Value::as_str).unwrap_or("");
        if ty == "acp_user" {
            flush(&mut turns, &mut text);
            turns.push(Turn { user: block_text(e.get("blocks")), ..Default::default() });
            continue;
        }
        if turns.is_empty() {
            continue;
        }
        match ty {
            "acp_update" => {
                let empty = json!({});
                let u = e.get("update").filter(|u| truthy(Some(u))).unwrap_or(&empty);
                let su = u.get("sessionUpdate").and_then(Value::as_str).unwrap_or("");
                if su == "agent_message_chunk" {
                    text.push_str(u.pointer("/content/text").and_then(Value::as_str).unwrap_or(""));
                } else if su == "tool_call" || su == "tool_call_update" {
                    let key = u.get("toolCallId").cloned().unwrap_or(Value::Null).to_string();
                    if let Some(known) = tools.get_mut(&key) {
                        if let Some(t) = truthy_str(u, "title") {
                            known.title = t.into();
                        }
                        if let Some(s) = truthy_str(u, "status") {
                            known.status = s.into();
                        }
                        let line = format!("  • {} ({})", known.title, known.status);
                        let parts = &mut turns.last_mut().expect("a turn").parts;
                        if parts.len() <= known.at {
                            parts.resize(known.at + 1, String::new());
                        }
                        parts[known.at] = line;
                    } else {
                        flush(&mut turns, &mut text);
                        let cur = turns.last_mut().expect("a turn");
                        let t = Tool {
                            title: truthy_str(u, "title").unwrap_or("Tool").into(),
                            status: truthy_str(u, "status").unwrap_or("pending").into(),
                            at: cur.parts.len(),
                        };
                        cur.parts.push(format!("  • {} ({})", t.title, t.status));
                        tools.insert(key, t);
                    }
                }
            }
            "acp_permission" if !truthy(e.get("resolved")) => {
                let what = e.pointer("/request/toolCall/title").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("a tool call");
                let opts = e
                    .pointer("/request/options")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().map(|o| o.get("name").and_then(Value::as_str).unwrap_or("")).collect::<Vec<_>>().join(" / "))
                    .unwrap_or_default();
                let line = format!(
                    "Waiting for the user to approve: {what}{}",
                    if opts.is_empty() { String::new() } else { format!(" ({opts})") }
                );
                turns.last_mut().expect("a turn").pending.push(line);
            }
            "acp_elicitation" if !truthy(e.get("resolved")) => {
                let m = e.pointer("/request/message").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("a question");
                turns.last_mut().expect("a turn").pending.push(format!("Waiting for the user to answer: {m}"));
            }
            "acp_error" => {
                flush(&mut turns, &mut text);
                let m = js_str(e.get("message"));
                turns.last_mut().expect("a turn").parts.push(format!("Error: {m}"));
            }
            "acp_stop" if e.get("stopReason").and_then(Value::as_str).unwrap_or("").to_lowercase().contains("cancel") => {
                flush(&mut turns, &mut text);
                turns.last_mut().expect("a turn").parts.push("(turn interrupted)".into());
            }
            _ => {}
        }
    }
    flush(&mut turns, &mut text);
    turns
}

/// One session line: `"name"[ (this session, the controller)] — id: … · status: … · host: … · folder: …`.
pub fn describe(s: &SessionMeta, caller_sid: Option<&str>) -> String {
    let me = if Some(s.id.as_str()) == caller_sid { " (this session, the controller)" } else { "" };
    format!("\"{}\"{me} — id: {} · status: {} · host: {} · folder: {}", s.name, s.id, lane_of(s), host_label(s), s.cwd)
}

/// read_session's text: the session line, then the last `count` turns.
pub fn format_turns(s: &SessionMeta, events: Option<&[Value]>, count: usize) -> String {
    let head = format!("Session {}", describe(s, None));
    let turns = turns_of(events.unwrap_or(&[]));
    if turns.is_empty() {
        return format!("{head}\n\n(no conversation yet)");
    }
    let shown = &turns[turns.len().saturating_sub(count)..];
    let skipped = turns.len() - shown.len();
    let mut out = vec![head];
    if skipped > 0 {
        out.push(format!("({skipped} earlier turn{} not shown)", if skipped == 1 { "" } else { "s" }));
    }
    for (i, t) in shown.iter().enumerate() {
        let mut lines = vec![format!("--- turn {} of {} ---", skipped + i + 1, turns.len()), format!("User: {}", clip(&t.user, MAX_TEXT))];
        lines.extend(t.parts.iter().cloned());
        lines.extend(t.pending.iter().cloned());
        out.push(lines.join("\n"));
    }
    out.join("\n\n")
}

/// `latestReply`: the latest turn's parts and what it waits on.
pub fn latest_reply(events: Option<&[Value]>) -> String {
    let turns = turns_of(events.unwrap_or(&[]));
    let Some(t) = turns.last() else { return "(no conversation yet)".into() };
    let lines: Vec<&str> = t.parts.iter().chain(&t.pending).map(String::as_str).collect();
    if lines.is_empty() {
        "(no reply yet)".into()
    } else {
        lines.join("\n")
    }
}

/// How a wait for a turn ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    Waiting,
    Exited,
    Timeout,
}

/// `outcomeText`: what a waiter gets back.
pub fn outcome_text(s: &SessionMeta, outcome: Outcome, seconds: u64, events: Option<&[Value]>) -> String {
    let status = match outcome {
        Outcome::Timeout => format!("still working after {seconds}s (call wait_for_session to keep waiting)"),
        Outcome::Waiting => "waiting for the user".into(),
        Outcome::Exited => "session ended".into(),
        Outcome::Done => "finished its turn".into(),
    };
    format!("Session \"{}\" ({}): {status}.\n\nLatest turn:\n{}", s.name, s.id, latest_reply(events))
}

/// `labelled`: the blocks of a message from the controller (STUDIO-008).
pub fn labelled(caller_name: Option<&str>, caller_sid: &str, message: &str) -> Value {
    json!([{ "type": "text", "text": format!("[Message from session \"{}\" ({caller_sid}) via Agent Studio]\n\n{message}", caller_name.unwrap_or(caller_sid)) }])
}

/// list_sessions: filter by `status` lanes and `host`, then the text.
pub fn list_text(list: &[SessionMeta], args: &Value, host_keys: &[String], caller_sid: &str) -> String {
    let mut list: Vec<&SessionMeta> = list.iter().collect();
    if let Some(statuses) = args.get("status").and_then(Value::as_array).filter(|a| !a.is_empty()) {
        list.retain(|s| statuses.iter().any(|v| v.as_str() == Some(lane_of(s))));
    }
    if let Some(h) = str_arg(args, "host") {
        let key = host_key_of(Some(h));
        list.retain(|s| host_key_of(s.host.as_deref()) == key);
    }
    let hosts = hosts_text(host_keys);
    if list.is_empty() {
        return format!("No matching sessions. Connected hosts: {hosts}.");
    }
    let lines: Vec<String> = list.iter().map(|s| format!("- {}", describe(s, Some(caller_sid)))).collect();
    format!("{} session{} (connected hosts: {hosts}):\n{}", list.len(), if list.len() == 1 { "" } else { "s" }, lines.join("\n"))
}

pub fn no_session(id: Option<&Value>) -> StudioResult {
    err(format!("No session \"{}\". Use list_sessions to find ids.", js_str(id)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_counts_utf16_and_keeps_chars_whole() {
        assert_eq!(clip("  abc  ", 10), "abc");
        let s = "😀".repeat(5); // 10 UTF-16 units
        assert_eq!(clip(&s, 10), s);
        let c = clip(&"😀".repeat(6), 10);
        assert_eq!(c, format!("{}\n… [2 characters omitted] …\n{}", "😀".repeat(2), "😀".repeat(2)) + "");
        let c = clip(&"a😀".repeat(4), 5); // 12 units, half 2
        assert!(c.starts_with("a\n… [7 characters omitted] …\n"), "{c}");
    }

    #[test]
    fn args() {
        assert_eq!(wait_seconds(None), 300);
        assert_eq!(wait_seconds(Some(&json!(0.4))), 1);
        assert_eq!(wait_seconds(Some(&json!(2.5))), 3);
        assert_eq!(wait_seconds(Some(&json!(99999))), 1800);
        assert_eq!(wait_seconds(Some(&json!("5"))), 300);
        assert_eq!(turns_arg(Some(&json!(-3))), 1);
        assert!(valid_cwd("/tmp") && valid_cwd("~") && valid_cwd("~/x") && valid_cwd("C:\\x") && valid_cwd("d:/x"));
        assert!(!valid_cwd("~x") && !valid_cwd("rel") && !valid_cwd("C:x") && !valid_cwd(""));
        assert_eq!(host_key_of(Some("me@vm")), "ssh:me@vm");
        assert_eq!(host_key_of(Some("ssh:me@vm")), "ssh:me@vm");
        assert_eq!(js_str(Some(&json!(5))), "5");
    }
}
