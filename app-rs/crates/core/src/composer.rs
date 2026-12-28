//! Composer logic (COMP-001…COMP-007, CMD-001…CMD-004, the Mention half of
//! CHAT-021): per-session drafts, recent slash commands, `/` and `@skill`
//! autosuggest, prompt history, the Mention quote, what Enter sends, and which
//! key does what. Port of `drafts-store.ts`, `command-history.ts` and the
//! inline logic in `AcpThread.tsx` (transcribed in `tests/unit/composer.mjs`);
//! checked against `docs/rewrite/fixtures/composer.json`.
//!
//! Text offsets are byte offsets into UTF-8 (JS uses UTF-16 units; the
//! fixture cases are ASCII so both agree).

use crate::text::floor_boundary;
use crate::thread::ThreadItem;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};

// ── drafts (COMP-005) ────────────────────────────────────────────────────────

/// Unsent composer text per session, in memory only: it survives switching
/// chats, clears on send (set to ""), on restart, and when the session is gone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drafts {
    drafts: BTreeMap<String, String>,
}

impl Drafts {
    pub fn get(&self, sid: &str) -> &str {
        self.drafts.get(sid).map(String::as_str).unwrap_or("")
    }

    /// "" removes the entry (like the store's `set`).
    pub fn set(&mut self, sid: &str, text: &str) {
        if text.is_empty() {
            self.drafts.remove(sid);
        } else if self.get(sid) != text {
            self.drafts.insert(sid.to_string(), text.to_string());
        }
    }

    /// Forget drafts of sessions that are no longer live.
    pub fn prune(&mut self, live: &HashSet<String>) {
        self.drafts.retain(|sid, _| live.contains(sid));
    }

    pub fn all(&self) -> &BTreeMap<String, String> {
        &self.drafts
    }
}

// ── recent commands (CMD-002) ────────────────────────────────────────────────

pub const RECENT_COMMANDS_MAX: usize = 12;

/// Slash commands sent, most recent first, max 12. Persisted by the app (the
/// Electron app keeps them in local storage `agent-studio.recent-commands`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RecentCommands {
    pub recent: Vec<String>,
}

impl RecentCommands {
    pub fn record(&mut self, name: &str) {
        self.recent.retain(|n| n != name);
        self.recent.insert(0, name.to_string());
        self.recent.truncate(RECENT_COMMANDS_MAX);
    }

    pub fn contains(&self, name: &str) -> bool {
        self.recent.iter().any(|n| n == name)
    }
}

// ── slash commands (CMD-001, CMD-003) ────────────────────────────────────────

/// A slash command: the client built-ins and what the agent advertises
/// (`acp_commands`: `{name, description, input?}`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Command {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Present when the command takes an argument (`{hint}`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<serde_json::Value>,
}

impl Command {
    fn new(name: &str, description: &str) -> Self {
        Command { name: name.into(), description: description.into(), input: None }
    }
    pub fn takes_input(&self) -> bool {
        self.input.as_ref().is_some_and(|v| !v.is_null())
    }
}

/// Handled by the app itself (CMD-004, CMD-005), shown with the agent's.
pub fn builtin_commands() -> Vec<Command> {
    vec![
        Command::new("new", "Start a new conversation"),
        Command::new("clear", "Start a new conversation"),
        Command::new("resume", "Resume a past conversation in this folder"),
    ]
}

/// Built-ins first, then the agent's commands not named like a built-in.
pub fn merge_commands(agent: &[Command]) -> Vec<Command> {
    let mut out = builtin_commands();
    let seen: HashSet<String> = out.iter().map(|c| c.name.clone()).collect();
    out.extend(agent.iter().filter(|c| !seen.contains(&c.name)).cloned());
    out
}

/// The text after "/" while the whole draft is one "/token" (lower-cased).
pub fn cmd_query(draft: &str) -> Option<String> {
    let rest = draft.strip_prefix('/')?;
    if rest.chars().any(char::is_whitespace) {
        return None;
    }
    Some(rest.to_lowercase())
}

pub const MAX_SUGGESTIONS: usize = 8;

/// Up to 8 commands containing the query: recently used first (most recent
/// first), the rest alphabetically.
pub fn cmd_suggestions(draft: &str, agent: &[Command], recent: &RecentCommands) -> Vec<Command> {
    let Some(q) = cmd_query(draft) else { return Vec::new() };
    let rank = |name: &str| recent.recent.iter().position(|n| n == name).unwrap_or(recent.recent.len() + 1);
    let mut list: Vec<Command> = merge_commands(agent).into_iter().filter(|c| c.name.to_lowercase().contains(&q)).collect();
    list.sort_by(|a, b| rank(&a.name).cmp(&rank(&b.name)).then_with(|| locale_compare(&a.name, &b.name)));
    list.truncate(MAX_SUGGESTIONS);
    list
}

/// What choosing a command does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandChoice {
    /// Put this in the composer for the user to finish (caret at the end).
    Fill(String),
    /// Send this right away.
    Run(String),
}

/// Enter / click (CMD-003): commands taking input are filled in, others run.
pub fn apply_command(c: &Command) -> CommandChoice {
    if c.takes_input() {
        CommandChoice::Fill(format!("/{} ", c.name))
    } else {
        CommandChoice::Run(format!("/{}", c.name))
    }
}

/// Tab: always just completes.
pub fn complete_command(c: &Command) -> CommandChoice {
    CommandChoice::Fill(format!("/{} ", c.name))
}

// ── @skill mentions (COMP-007) ───────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SkillRef {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// "host" (personal) or "project".
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub dir: String,
    #[serde(default, rename = "projectPath", skip_serializing_if = "Option::is_none")]
    pub project_path: Option<String>,
}

/// The "@token" being typed at the end of the draft ("@" at the start or
/// after whitespace), lower-cased, without the "@".
pub fn mention_query(draft: &str) -> Option<String> {
    let at = draft.rfind('@')?;
    let token = &draft[at + 1..];
    if token.chars().any(char::is_whitespace) {
        return None;
    }
    let before = &draft[..at];
    if !(before.is_empty() || before.ends_with(char::is_whitespace)) {
        return None;
    }
    Some(token.to_lowercase())
}

/// Up to 8 skills whose name or description contains the query; project
/// skills before personal ones, then by name.
pub fn mention_suggestions(draft: &str, skills: &[SkillRef]) -> Vec<SkillRef> {
    let Some(q) = mention_query(draft) else { return Vec::new() };
    let mut list: Vec<SkillRef> =
        skills.iter().filter(|s| s.name.to_lowercase().contains(&q) || s.description.to_lowercase().contains(&q)).cloned().collect();
    list.sort_by(|a, b| {
        if a.scope == b.scope {
            locale_compare(&a.name, &b.name)
        } else if a.scope == "project" {
            Ordering::Less
        } else {
            Ordering::Greater
        }
    });
    list.truncate(MAX_SUGGESTIONS);
    list
}

/// Only the skills a session can load: personal ones plus the project's own
/// (`skills:forProject`: scope host, or project with projectPath == cwd).
pub fn skills_for_project(all: &[SkillRef], cwd: &str) -> Vec<SkillRef> {
    let trim = |p: &str| p.trim_end_matches(['/', '\\']).to_string();
    all.iter()
        .filter(|s| s.scope == "host" || (s.scope == "project" && s.project_path.as_deref().is_some_and(|p| trim(p) == trim(cwd))))
        .cloned()
        .collect()
}

/// Replace the trailing "@…" token with "@<name> ".
pub fn apply_mention(draft: &str, name: &str) -> String {
    match draft.rfind('@') {
        Some(at) if !draft[at + 1..].chars().any(char::is_whitespace) => format!("{}@{name} ", &draft[..at]),
        _ => draft.to_string(),
    }
}

// ── Mention a thread selection (CHAT-021) ────────────────────────────────────

/// Append `selection` as a "> " quote followed by a blank line (caret goes to
/// the end), separated from existing text by a blank line.
pub fn quote_selection(draft: &str, selection: &str) -> String {
    let quote: Vec<String> = selection.split('\n').map(|l| format!("> {l}")).collect();
    let sep = if draft.is_empty() || draft.ends_with("\n\n") {
        ""
    } else if draft.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    format!("{draft}{sep}{}\n\n", quote.join("\n"))
}

// ── prompt history (COMP-006) ────────────────────────────────────────────────

/// Sent prompts, oldest first: user items, trimmed, minus blank and "<…"
/// (system-injected) ones.
/// Prompts the app (not the user) sent into a session start with this (`app-messages.ts`).
pub const APP_PREFIX: &str = "[Agent Studio]";

pub fn prompt_history(items: &[ThreadItem]) -> Vec<String> {
    items
        .iter()
        .filter_map(|it| match it {
            ThreadItem::User { text, .. } => {
                let t = text.trim();
                // App notices ("[Agent Studio] …") are not the user's prompts (CHAT-022).
                (!t.is_empty() && !t.starts_with('<') && !t.starts_with(APP_PREFIX)).then(|| t.to_string())
            }
            _ => None,
        })
        .collect()
}

/// A collapsed caret with no newline before it. The caret comes from the
/// text field: it is snapped to a char boundary rather than trusted.
pub fn caret_on_first_line(text: &str, start: usize, end: usize) -> bool {
    start == end && !text[..floor_boundary(text, start)].contains('\n')
}

/// A collapsed caret with no newline after it.
pub fn caret_on_last_line(text: &str, start: usize, end: usize) -> bool {
    start == end && !text[floor_boundary(text, end)..].contains('\n')
}

/// Up/Down through sent prompts. `pos` counts steps back from the live
/// draft (0 = the draft being typed); the draft is stashed on the way up and
/// restored on the way back down.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HistoryNav {
    pub pos: usize,
    stash: String,
}

/// Older = Up, Newer = Down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryDir {
    Older,
    Newer,
}

impl HistoryNav {
    /// The user typed: back to the live draft.
    pub fn reset(&mut self) {
        self.pos = 0;
    }

    /// Sent: forget the stash too.
    pub fn clear(&mut self) {
        self.pos = 0;
        self.stash.clear();
    }

    /// `None`: not consumed (let the caret move). `Some(text)`: consumed; the
    /// composer shows `text` (unchanged at the oldest entry).
    pub fn recall(&mut self, dir: HistoryDir, hist: &[String], draft: &str) -> Option<String> {
        if hist.is_empty() {
            return None;
        }
        match dir {
            HistoryDir::Older => {
                if self.pos >= hist.len() {
                    return Some(draft.to_string());
                }
                if self.pos == 0 {
                    self.stash = draft.to_string();
                }
                self.pos += 1;
            }
            HistoryDir::Newer => {
                if self.pos == 0 {
                    return None;
                }
                self.pos -= 1;
            }
        }
        Some(if self.pos == 0 { self.stash.clone() } else { hist[hist.len() - self.pos].clone() })
    }
}

// ── sending (COMP-001, CMD-004…CMD-007) ──────────────────────────────────────

/// What Enter / Send does with the draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Submit {
    /// Blank and no attachments: nothing.
    Nothing,
    /// `/new` or `/clear` (no attachments).
    NewConversation,
    /// `/resume [arg]` (no attachments); arg trimmed, "" = open the picker.
    Resume(String),
    /// Send `text` (trimmed; may be empty when only images go). `record` = the
    /// command name to remember for a `/command`.
    Prompt { text: String, record: Option<String> },
}

pub fn submit_action(raw: &str, attachments: usize) -> Submit {
    let text = raw.trim();
    if text.is_empty() && attachments == 0 {
        return Submit::Nothing;
    }
    if attachments == 0 && (text == "/new" || text == "/clear") {
        return Submit::NewConversation;
    }
    if attachments == 0 {
        if let Some(arg) = parse_resume(text) {
            return Submit::Resume(arg);
        }
    }
    let record = text.strip_prefix('/').map(|rest| rest.split(char::is_whitespace).next().unwrap_or("").to_string());
    Submit::Prompt { text: text.to_string(), record }
}

/// `/resume` → "", `/resume foo` → "foo", else None (resume-command.ts).
pub fn parse_resume(text: &str) -> Option<String> {
    let rest = text.trim().strip_prefix("/resume")?;
    if rest.is_empty() {
        return Some(String::new());
    }
    rest.starts_with(char::is_whitespace).then(|| rest.trim().to_string())
}

// ── keys ─────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Enter,
    Up,
    Down,
    Tab,
    Escape,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Popup {
    Resume,
    Mention,
    Command,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyCtx {
    pub shift: bool,
    pub working: bool,
    pub popup: Option<Popup>,
    pub caret_first: bool,
    pub caret_last: bool,
}

/// What a key does in the composer, in the Electron handler's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    ResumeNext,
    ResumePrev,
    ResumeCloseClear,
    MentionNext,
    MentionPrev,
    MentionPick,
    MentionClose,
    CmdNext,
    CmdPrev,
    CmdApply,
    CmdComplete,
    CmdClose,
    /// Try `HistoryNav::recall(Older)`; if not consumed, the default caret move.
    HistoryOlder,
    HistoryNewer,
    Cancel,
    Send,
    /// The text field's own behaviour (Shift+Enter newline, caret moves…).
    Default,
}

pub fn key_action(key: Key, ctx: KeyCtx) -> KeyAction {
    use KeyAction::*;
    match (ctx.popup, key) {
        (Some(Popup::Resume), Key::Down) => return ResumeNext,
        (Some(Popup::Resume), Key::Up) => return ResumePrev,
        (Some(Popup::Resume), Key::Escape) => return ResumeCloseClear,
        (Some(Popup::Mention), Key::Down) => return MentionNext,
        (Some(Popup::Mention), Key::Up) => return MentionPrev,
        (Some(Popup::Mention), Key::Enter | Key::Tab) => return MentionPick,
        (Some(Popup::Mention), Key::Escape) => return MentionClose,
        (Some(Popup::Command), Key::Down) => return CmdNext,
        (Some(Popup::Command), Key::Up) => return CmdPrev,
        (Some(Popup::Command), Key::Enter) => return CmdApply,
        (Some(Popup::Command), Key::Tab) => return CmdComplete,
        (Some(Popup::Command), Key::Escape) => return CmdClose,
        _ => {}
    }
    match key {
        Key::Up if ctx.caret_first => HistoryOlder,
        Key::Down if ctx.caret_last => HistoryNewer,
        Key::Escape if ctx.working => Cancel,
        Key::Enter if !ctx.shift => Send,
        _ => Default,
    }
}

/// Highlight step with wrap-around.
pub fn wrap_step(i: usize, n: usize, forward: bool) -> usize {
    if n == 0 {
        0
    } else if forward {
        (i + 1) % n
    } else {
        (i + n - 1) % n
    }
}

// ── attachments (COMP-004) ───────────────────────────────────────────────────

/// A pasted image, sent as an ACP image block before the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub id: u64,
    pub mime_type: String,
    /// Base64 (no `data:` prefix).
    pub data: String,
}

/// The prompt blocks: images first, then the text if any.
pub fn prompt_blocks(text: &str, attachments: &[Attachment]) -> serde_json::Value {
    let mut blocks: Vec<serde_json::Value> =
        attachments.iter().map(|a| serde_json::json!({ "type": "image", "mimeType": a.mime_type, "data": a.data })).collect();
    if !text.is_empty() {
        blocks.push(serde_json::json!({ "type": "text", "text": text }));
    }
    serde_json::Value::Array(blocks)
}

/// Standard base64 with padding.
pub fn base64_encode(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

// ── collation ────────────────────────────────────────────────────────────────

/// An approximation of JS `a.localeCompare(b)` (ICU root collation) for
/// command and skill names: punctuation < digits < letters, letters compared
/// case-insensitively first, then lower case before upper case.
pub fn locale_compare(a: &str, b: &str) -> Ordering {
    // ICU root order of common punctuation and symbols.
    const PUNCT: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
    let key = |c: char| -> (u8, u32) {
        if c.is_ascii_digit() {
            (2, c as u32)
        } else if c.is_alphabetic() {
            (3, c.to_lowercase().next().unwrap_or(c) as u32)
        } else if c.is_whitespace() {
            (0, c as u32)
        } else {
            (1, PUNCT.find(c).map(|i| i as u32).unwrap_or(1000 + c as u32))
        }
    };
    let primary = a.chars().map(key).cmp(b.chars().map(key));
    primary.then_with(|| {
        // Tertiary: lower case sorts before upper case.
        let case = |c: char| u8::from(c.is_uppercase());
        a.chars().map(case).cmp(b.chars().map(case))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64_encode(&[0xff, 0xfe, 0x00]), "//4A");
    }

    #[test]
    fn blocks_images_first() {
        let a = Attachment { id: 1, mime_type: "image/png".into(), data: "AA==".into() };
        let v = prompt_blocks("hi", std::slice::from_ref(&a));
        assert_eq!(v[0]["type"], "image");
        assert_eq!(v[1]["text"], "hi");
        assert_eq!(prompt_blocks("", &[a]).as_array().unwrap().len(), 1);
    }

    #[test]
    fn skills_filtered_to_project() {
        let s = |name: &str, scope: &str, p: Option<&str>| SkillRef {
            id: name.into(),
            name: name.into(),
            description: String::new(),
            scope: scope.into(),
            dir: String::new(),
            project_path: p.map(Into::into),
        };
        let all = vec![s("mine", "host", None), s("here", "project", Some("/w/p/")), s("other", "project", Some("/w/q"))];
        let names: Vec<String> = skills_for_project(&all, "/w/p").into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["mine", "here"]);
    }

    #[test]
    fn unicode_offsets_are_bytes() {
        let t = "héllo\nwörld";
        assert!(caret_on_first_line(t, 6, 6));
        assert!(!caret_on_first_line(t, 7, 7));
        assert!(caret_on_last_line(t, 7, 7));
        assert_eq!(mention_query("café @Ré"), Some("ré".into()));
        assert_eq!(apply_mention("café @Ré", "résumé"), "café @résumé ");
    }

    #[test]
    fn wrap() {
        assert_eq!(wrap_step(0, 3, false), 2);
        assert_eq!(wrap_step(2, 3, true), 0);
        assert_eq!(wrap_step(0, 0, true), 0);
    }
}
