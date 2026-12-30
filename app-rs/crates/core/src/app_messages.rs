//! Prompts the app (not the user) sent into a chat: text starting
//! "[Agent Studio]" (CHAT-022) and the engine's task-update notices, drawn as
//! cards (CHAT-023). Port of `src/renderer/src/acp/app-messages.ts`
//! (`parseAppMessage`: the notices from the text block's
//! `_meta.agentStudio.notices`, else parsed from the text — current and legacy
//! formats), plus the texts `AppMessageCard.tsx` draws for them and its
//! `useTaskSession` ("Open task", AGENT-007 / NAV-017). Fixture:
//! `app-messages.json` (`tests/unit/task-cards.mjs` transcribes the card).

use crate::session::SessionMeta;
use serde::Serialize;
use serde_json::Value;

pub const APP_PREFIX: &str = "[Agent Studio]";
const META_KEY: &str = "agentStudio";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskStatus {
    Done,
    Waiting,
    Exited,
    Failed,
}

impl TaskStatus {
    fn parse(s: &str) -> Option<TaskStatus> {
        Some(match s {
            "done" => TaskStatus::Done,
            "waiting" => TaskStatus::Waiting,
            "exited" => TaskStatus::Exited,
            "failed" => TaskStatus::Failed,
            _ => return None,
        })
    }

    /// The card's status chip (`STATUS_LABEL`).
    pub fn label(self) -> &'static str {
        match self {
            TaskStatus::Done => "Finished its turn",
            TaskStatus::Waiting => "Needs you",
            TaskStatus::Exited => "Session ended",
            TaskStatus::Failed => "Failed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TaskStep {
    pub title: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskUpdate {
    pub task_id: String,
    pub title: String,
    pub status: TaskStatus,
    /// The task's final reply (markdown).
    pub reply: String,
    /// Characters cut from the end of the reply (0 = complete).
    pub reply_cut: i64,
    /// The reply starts mid-text (an older engine cut its middle out).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub clipped_start: bool,
    pub waiting_on: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub interrupted: bool,
    /// The most recent tool calls of the turn.
    pub steps: Vec<TaskStep>,
    /// All tool calls in the turn (>= steps.len()).
    pub step_count: i64,
}

impl TaskUpdate {
    fn new(task_id: &str, title: &str, status: TaskStatus) -> Self {
        TaskUpdate {
            task_id: task_id.into(),
            title: title.into(),
            status,
            reply: String::new(),
            reply_cut: 0,
            clipped_start: false,
            waiting_on: Vec::new(),
            error: None,
            interrupted: false,
            steps: Vec::new(),
            step_count: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum AppMessage {
    Tasks { updates: Vec<TaskUpdate> },
    System { text: String },
}

fn as_int(v: Option<&Value>) -> Option<i64> {
    let n = v?.as_f64()?;
    Some(n as i64)
}

fn from_meta(meta: Option<&Value>) -> Option<Vec<TaskUpdate>> {
    let notices = meta?.get(META_KEY)?.get("notices")?.as_array()?;
    if notices.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    for n in notices {
        if n.get("kind").and_then(Value::as_str) != Some("task") {
            return None;
        }
        let task_id = n.get("taskId").and_then(Value::as_str)?;
        let title = n.get("title").and_then(Value::as_str)?;
        let steps: Vec<TaskStep> = n
            .get("steps")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|s| {
                        let title = s.get("title")?.as_str()?;
                        Some(TaskStep { title: title.into(), status: s.get("status").and_then(Value::as_str).unwrap_or("").into() })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let status = n.get("status").and_then(Value::as_str).and_then(TaskStatus::parse).unwrap_or(TaskStatus::Done);
        let mut u = TaskUpdate::new(task_id, title, status);
        u.reply = n.get("reply").and_then(Value::as_str).unwrap_or("").into();
        u.reply_cut = as_int(n.get("replyCut")).unwrap_or(0);
        u.waiting_on = n
            .get("waitingOn")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
            .unwrap_or_default();
        u.error = n.get("error").and_then(Value::as_str).map(String::from);
        u.interrupted = n.get("interrupted") == Some(&Value::Bool(true));
        u.step_count = as_int(n.get("stepCount")).unwrap_or(0).max(steps.len() as i64);
        u.steps = steps;
        out.push(u);
    }
    Some(out)
}

const STATUS_OF: [(&str, TaskStatus); 4] = [
    ("finished its turn with an error", TaskStatus::Failed),
    ("finished its turn", TaskStatus::Done),
    ("is waiting for the user", TaskStatus::Waiting),
    ("stopped (its session ended)", TaskStatus::Exited),
];

/// One header line: `Task <id> ("<title>") <what>.` (+ " Latest:" in the
/// legacy format). (id, title, status, legacy).
fn header(line: &str) -> Option<(&str, &str, TaskStatus, bool)> {
    let rest = line.strip_prefix("Task ")?;
    let id_end = rest.find(char::is_whitespace)?;
    let (id, rest) = rest.split_at(id_end);
    if id.is_empty() {
        return None;
    }
    let rest = rest.strip_prefix(" (\"")?;
    let mut tail = rest.trim_end_matches([' ', '\t']);
    let legacy = match tail.strip_suffix(" Latest:") {
        Some(t) => {
            tail = t;
            true
        }
        None => false,
    };
    let tail = tail.strip_suffix('.')?;
    for (text, status) in STATUS_OF {
        if let Some(title) = tail.strip_suffix(text).and_then(|t| t.strip_suffix("\") ")) {
            return Some((id, title, status, legacy));
        }
    }
    None
}

fn is_waiting(p: &str) -> bool {
    p.starts_with("Waiting for the user to approve: ") || p.starts_with("Waiting for the user to answer: ")
}

/// `^\[Reply cut here: (\d+) more characters\b.*\]$` (one line).
fn cut_count(p: &str) -> Option<i64> {
    if p.contains('\n') || !p.ends_with(']') {
        return None;
    }
    let rest = p.strip_prefix("[Reply cut here: ")?;
    let digits = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    if digits == 0 {
        return None;
    }
    let after = rest[digits..].strip_prefix(" more characters")?;
    if after.chars().next().is_some_and(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    rest[..digits].parse().ok()
}

fn is_word(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `^- (.*?)(?: \((\w+)\))?$`
fn step_line(line: &str) -> Option<TaskStep> {
    let rest = line.strip_prefix("- ")?;
    if let Some(inner) = rest.strip_suffix(')') {
        if let Some(open) = inner.rfind(" (") {
            let word = &inner[open + 2..];
            if is_word(word) {
                return Some(TaskStep { title: inner[..open].into(), status: word.into() });
            }
        }
    }
    Some(TaskStep { title: rest.into(), status: "completed".into() })
}

/// STEPS_HEAD: `\n\n(Steps:|Recent steps \(last N of M\):)\n` + "- …" lines +
/// trailing whitespace, leftmost. (start, total M, the lines).
fn steps_head(rest: &str) -> Option<(usize, Option<i64>, &str)> {
    let mut from = 0;
    while let Some(off) = rest[from..].find("\n\n") {
        let start = from + off;
        from = start + 1;
        let after = &rest[start + 2..];
        let (total, body) = if let Some(b) = after.strip_prefix("Steps:\n") {
            (None, b)
        } else if let Some(r) = after.strip_prefix("Recent steps (last ") {
            let Some((shown, r)) = r.split_once(" of ") else { continue };
            let Some((total, b)) = r.split_once("):\n") else { continue };
            if shown.is_empty()
                || !shown.bytes().all(|b| b.is_ascii_digit())
                || total.is_empty()
                || !total.bytes().all(|b| b.is_ascii_digit())
            {
                continue;
            }
            (total.parse().ok(), b)
        } else {
            continue;
        };
        // One or more "- " lines, then only whitespace.
        let mut end = 0;
        let mut lines = 0;
        while body[end..].starts_with("- ") {
            lines += 1;
            match body[end..].find('\n') {
                Some(nl) => end += nl + 1,
                None => end = body.len(),
            }
            if end >= body.len() {
                break;
            }
        }
        if lines > 0 && body[end..].trim().is_empty() {
            return Some((start, total, &body[..end]));
        }
    }
    None
}

/// A section in the current format: Reply, then notes, then a steps list.
fn parse_current(u: &mut TaskUpdate, body: &str) {
    let full = format!("\n\n{body}");
    let mut rest = full.as_str();
    if let Some((start, total, lines)) = steps_head(rest) {
        for line in lines.split('\n') {
            if let Some(s) = step_line(line) {
                u.steps.push(s);
            }
        }
        u.step_count = total.unwrap_or(u.steps.len() as i64);
        rest = &rest[..start];
    }
    let rest = rest.strip_prefix("\n\n").unwrap_or(rest);
    let mut paras: Vec<&str> = rest.split("\n\n").collect();
    while paras.len() > 1 {
        let p = paras[paras.len() - 1];
        if is_waiting(p) && !p.contains('\n') {
            u.waiting_on.insert(0, p.into());
        } else if let Some(e) = p.strip_prefix("Error: ") {
            u.error = Some(e.into());
        } else if p == "(The turn was interrupted.)" {
            u.interrupted = true;
        } else if let Some(n) = cut_count(p) {
            u.reply_cut = n;
        } else {
            break;
        }
        paras.pop();
    }
    let reply = paras.join("\n\n");
    u.reply = reply.strip_prefix("Reply:\n").map(|r| r.trim().to_string()).unwrap_or_default();
}

/// `^\s*• (.*) \((\w+)\)$`
fn legacy_step(line: &str) -> Option<TaskStep> {
    let rest = line.trim_start().strip_prefix("• ")?;
    let inner = rest.strip_suffix(')')?;
    let open = inner.rfind(" (")?;
    let word = &inner[open + 2..];
    is_word(word).then(|| TaskStep { title: inner[..open].into(), status: word.into() })
}

/// `^… \[\d+ characters omitted\] …$`
fn is_omitted(line: &str) -> bool {
    let Some(r) = line.strip_prefix("… [").and_then(|r| r.strip_suffix(" characters omitted] …")) else { return false };
    !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit())
}

/// A section in the old format: "Assistant: …", "  • tool (status)", notes, middle cuts.
fn parse_legacy(u: &mut TaskUpdate, body: &str) {
    struct Seg {
        text: String,
        clipped: bool,
    }
    let mut segs: Vec<Seg> = Vec::new();
    let mut cur: Option<usize> = None;
    for line in body.split('\n') {
        if let Some(s) = legacy_step(line) {
            u.steps.push(s);
            cur = None;
        } else if let Some(t) = line.strip_prefix("Assistant: ") {
            segs.push(Seg { text: t.into(), clipped: false });
            cur = Some(segs.len() - 1);
        } else if is_omitted(line) {
            segs.push(Seg { text: String::new(), clipped: true });
            cur = Some(segs.len() - 1);
        } else if is_waiting(line) {
            u.waiting_on.push(line.into());
        } else if let Some(e) = line.strip_prefix("Error: ") {
            u.error = Some(e.into());
        } else if line == "(turn interrupted)" {
            u.interrupted = true;
        } else if let Some(i) = cur {
            let s = &mut segs[i].text;
            if !s.is_empty() {
                s.push('\n');
            }
            s.push_str(line);
        }
    }
    if let Some(last) = segs.iter().rev().find(|s| !s.text.trim().is_empty()) {
        u.reply = last.text.trim().into();
        u.clipped_start = last.clipped;
    }
    u.step_count = u.steps.len() as i64;
}

/// `.replace(/\n+---\s*$/, '')`
fn strip_separator(s: &str) -> &str {
    let t = s.trim_end();
    if let Some(before) = t.strip_suffix("---") {
        if before.ends_with('\n') {
            return before.trim_end_matches('\n');
        }
    }
    s
}

fn from_text(body: &str) -> Option<Vec<TaskUpdate>> {
    // Header lines: (line start, line end, parsed).
    let mut heads = Vec::new();
    let mut at = 0;
    for line in body.split('\n') {
        if let Some(h) = header(line) {
            heads.push((at, at + line.len(), h));
        }
        at += line.len() + 1;
    }
    if heads.first().is_none_or(|h| h.0 != 0) {
        return None;
    }
    let out = heads
        .iter()
        .enumerate()
        .map(|(i, &(_, line_end, (id, title, status, legacy)))| {
            let end = heads.get(i + 1).map_or(body.len(), |h| h.0);
            let section = strip_separator(&body[line_end..end]);
            let section = section.trim_start_matches('\n').trim_end();
            let mut u = TaskUpdate::new(id, title, status);
            if legacy {
                parse_legacy(&mut u, section);
            } else {
                parse_current(&mut u, section);
            }
            u
        })
        .collect();
    Some(out)
}

/// What an app-sent prompt says, or None for a prompt the user wrote.
/// `meta` = the first text block's `_meta` (`ThreadItem::User::meta`).
pub fn parse_app_message(text: &str, meta: Option<&Value>) -> Option<AppMessage> {
    if let Some(updates) = from_meta(meta) {
        return Some(AppMessage::Tasks { updates });
    }
    let body = text.strip_prefix(APP_PREFIX)?.trim();
    Some(match from_text(body) {
        Some(updates) => AppMessage::Tasks { updates },
        None => AppMessage::System { text: body.into() },
    })
}

// ── the card (AppMessageCard.tsx) ────────────────────────────────────────────

/// The Lucide icon of a step (`StepIcon`).
pub fn step_icon(status: &str) -> &'static str {
    match status {
        "completed" => "check",
        "failed" => "x",
        "cancelled" => "circle-slash",
        _ => "loader-circle",
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StepView {
    pub title: String,
    pub icon: &'static str,
}

/// What a task-update card draws besides the reply markdown.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskCardView {
    /// The title's tooltip.
    pub title_tip: String,
    pub chip: &'static str,
    /// Shown instead of the reply when there is none.
    pub empty: Option<&'static str>,
    /// "…" above the reply when it starts mid-text.
    pub lead_note: Option<&'static str>,
    /// Under the reply when its end was cut.
    pub cut_note: Option<String>,
    pub interrupted: Option<&'static str>,
    pub error: Option<String>,
    pub waiting: Vec<String>,
    /// The steps toggle ("N steps"); None without steps.
    pub steps_label: Option<String>,
    /// First row of the open steps list.
    pub earlier_label: Option<String>,
    pub steps: Vec<StepView>,
}

fn plural(n: i64, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

/// `n.toLocaleString('en-US')` for an integer.
pub fn group_thousands(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 {
        format!("-{out}")
    } else {
        out
    }
}

pub fn task_card_view(u: &TaskUpdate) -> TaskCardView {
    let earlier = u.step_count - u.steps.len() as i64;
    let has_reply = !u.reply.is_empty();
    TaskCardView {
        title_tip: format!("Task {}", u.task_id),
        chip: u.status.label(),
        empty: (!has_reply).then_some("No reply text in its latest turn."),
        lead_note: (has_reply && u.clipped_start).then_some("…"),
        cut_note: (has_reply && u.reply_cut > 0)
            .then(|| format!("Reply cut here ({} more characters in the task).", group_thousands(u.reply_cut))),
        interrupted: u.interrupted.then_some("The turn was interrupted."),
        error: u.error.clone(),
        waiting: u.waiting_on.clone(),
        steps_label: (!u.steps.is_empty()).then(|| plural(u.step_count, "step")),
        earlier_label: (!u.steps.is_empty() && earlier > 0).then(|| plural(earlier, "earlier step")),
        steps: u.steps.iter().map(|s| StepView { title: s.title.clone(), icon: step_icon(&s.status) }).collect(),
    }
}

/// The whole message as drawn: a system line ("ⓘ Agent Studio <text>") or
/// one card per update.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum AppMessageView {
    System { from: &'static str, text: String },
    Tasks { cards: Vec<TaskCardView> },
}

pub fn app_message_view(msg: &AppMessage) -> AppMessageView {
    match msg {
        AppMessage::System { text } => AppMessageView::System { from: "Agent Studio", text: text.clone() },
        AppMessage::Tasks { updates } => AppMessageView::Tasks { cards: updates.iter().map(task_card_view).collect() },
    }
}

/// The reply's height (px) before it folds behind "Show more" (`FOLD_PX`).
pub const FOLD_PX: f32 = 220.;

/// Electron measures the rendered reply (`scrollHeight > FOLD_PX + 40`);
/// the Rust app can't measure before layout, so it estimates: 20 px per
/// wrapped line at ~7 px per character of 13 px text, 10 px per blank line.
pub fn reply_is_tall(reply: &str, width_px: f32) -> bool {
    let per_line = (width_px / 7.0).max(20.0);
    let lines: f32 =
        reply.split('\n').map(|l| if l.trim().is_empty() { 0.5 } else { (l.chars().count() as f32 / per_line).ceil().max(1.0) }).sum();
    lines * 20.0 > FOLD_PX + 40.0
}

/// `useTaskSession`: the task's own session among the agent's (the same agent
/// as the chat the card is in; any agent when that chat has none) — the sid
/// "Open task" opens, None = no button.
pub fn task_session<'a>(sessions: &'a [SessionMeta], chat_sid: &str, task_id: &str) -> Option<&'a str> {
    let chat_agent = sessions.iter().find(|s| s.id == chat_sid).and_then(|s| s.agent_id.as_deref());
    sessions
        .iter()
        .find(|s| s.agent_task.as_deref() == Some(task_id) && chat_agent.is_none_or(|a| s.agent_id.as_deref() == Some(a)))
        .map(|s| s.id.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands() {
        assert_eq!(group_thousands(0), "0");
        assert_eq!(group_thousands(999), "999");
        assert_eq!(group_thousands(1000), "1,000");
        assert_eq!(group_thousands(1234567), "1,234,567");
    }

    #[test]
    fn header_lines() {
        assert_eq!(header("Task a-1 (\"T – ⌘\") finished its turn."), Some(("a-1", "T – ⌘", TaskStatus::Done, false)));
        assert_eq!(header("Task a-1 (\"T\") finished its turn with an error."), Some(("a-1", "T", TaskStatus::Failed, false)));
        assert_eq!(header("Task a-1 (\"x\") y\") is waiting for the user. Latest:  "), Some(("a-1", "x\") y", TaskStatus::Waiting, true)));
        assert_eq!(header("Task a-1 (\"T\") stopped (its session ended)."), Some(("a-1", "T", TaskStatus::Exited, false)));
        assert_eq!(header("Task a-1 (\"T\") finished."), None);
        assert_eq!(header("Task  (\"T\") finished its turn."), None);
    }

    #[test]
    fn fold_estimate() {
        assert!(!reply_is_tall("Done. **All checks pass.**\n\n- one\n- two", 600.));
        assert!(reply_is_tall(&"- dòng\n".repeat(14), 600.));
        assert!(!reply_is_tall(&"- dòng\n".repeat(12), 600.));
        // One long paragraph wraps: tall in a narrow card, not in a wide one.
        let p = "Đoạn văn dài – tiếng Việt. ".repeat(40);
        assert!(reply_is_tall(&p, 300.));
        assert!(!reply_is_tall(&p, 3000.));
    }

    #[test]
    fn cut_line() {
        assert_eq!(cut_count("[Reply cut here: 1200 more characters. read_task shows all of it.]"), Some(1200));
        assert_eq!(cut_count("[Reply cut here: 12 more charactersX]"), None);
        assert_eq!(cut_count("[Reply cut here: x more characters]"), None);
    }
}
