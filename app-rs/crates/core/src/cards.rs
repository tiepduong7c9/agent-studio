//! What the thread's cards show: tool calls (TOOL-001…TOOL-005), inline diffs
//! (TOOL-004), thinking blocks (CHAT-013/014), the plan card (TOOL-006),
//! permission cards (PERM-001/002/003) and question forms (PERM-005).
//!
//! Port of the inline logic of `AcpThread.tsx` (transcribed for the fixture
//! in `tests/unit/tool-cards.mjs`); checked against
//! `docs/rewrite/fixtures/tool-cards.json`.

use serde::Serialize;
use serde_json::{Map, Value};

fn text_of(c: Option<&Value>) -> &str {
    c.and_then(|c| c.get("text")).and_then(Value::as_str).unwrap_or("")
}

fn str_of<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}

/// JS truthiness of a string field (`f.title || …`).
fn nonempty<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    str_of(v, k).filter(|s| !s.is_empty())
}

// ── tool card header (TOOL-001/002) ─────────────────────────────────────────

/// The icon (a lucide icon name) and verb of a tool kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ToolMeta {
    pub icon: &'static str,
    pub verb: &'static str,
}

pub fn tool_meta(kind: Option<&str>) -> ToolMeta {
    let (icon, verb) = match kind.unwrap_or("") {
        "read" => ("file-text", "Read"),
        "edit" => ("pencil", "Edit"),
        "delete" => ("trash", "Delete"),
        "move" => ("folder-tree", "Move"),
        "search" => ("search", "Search"),
        "execute" => ("terminal", "Run"),
        "fetch" => ("globe", "Fetch"),
        "think" => ("brain-circuit", "Think"),
        _ => ("wrench", "Tool"),
    };
    ToolMeta { icon, verb }
}

/// File-operation titles show basenames ("Edit AcpThread.tsx"); shell
/// commands and other kinds are left intact. JS: every match of
/// `/[^\s'"]*\/[^\s'"]+/g` → its last `/` segment (or itself when that is empty).
pub fn display_title(kind: Option<&str>, title: &str) -> String {
    if !matches!(kind, Some("read" | "edit" | "delete" | "move")) {
        return title.to_string();
    }
    let sep = |c: char| c.is_whitespace() || c == '\'' || c == '"';
    let mut out = String::with_capacity(title.len());
    let mut run_start: Option<usize> = None;
    let flush = |out: &mut String, run: &str| {
        // The regex matches a whole run iff it has a '/' before its last char.
        let has_path = run.char_indices().any(|(i, c)| c == '/' && i + 1 < run.len());
        if has_path {
            let last = run.rsplit('/').next().unwrap_or("");
            out.push_str(if last.is_empty() { run } else { last });
        } else {
            out.push_str(run);
        }
    };
    for (i, c) in title.char_indices() {
        if sep(c) {
            if let Some(s) = run_start.take() {
                flush(&mut out, &title[s..i]);
            }
            out.push(c);
        } else if run_start.is_none() {
            run_start = Some(i);
        }
    }
    if let Some(s) = run_start {
        flush(&mut out, &title[s..]);
    }
    out
}

/// `ok` (check), `err` (×) or `run` (spinner).
pub fn tool_status(status: &str) -> &'static str {
    match status {
        "completed" => "ok",
        "failed" | "cancelled" => "err",
        _ => "run",
    }
}

/// A diff or any non-empty text block: otherwise the header can't expand (TOOL-003).
pub fn has_content(content: &[Value]) -> bool {
    content.iter().any(|c| str_of(c, "type") == Some("diff") || !text_of(c.get("content")).is_empty())
}

// ── diffs (TOOL-004) ────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DiffKind {
    Add,
    Del,
    Ctx,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DiffRow {
    #[serde(rename = "type")]
    pub kind: DiffKind,
    pub text: String,
}

impl DiffRow {
    fn new(kind: DiffKind, text: &str) -> Self {
        DiffRow { kind, text: text.to_string() }
    }

    pub fn gutter(&self) -> &'static str {
        match self.kind {
            DiffKind::Add => "+",
            DiffKind::Del => "-",
            DiffKind::Ctx => " ",
        }
    }
}

/// Above this many LCS table cells (after the common prefix) the diff falls
/// back to "all removed, then all added" instead of allocating the table.
/// Electron has no cap; 4 M cells = two ~2 000-line texts.
pub const MAX_DIFF_CELLS: usize = 4_000_000;

/// Line diff by longest common subsequence, walked the way `diffLines` does
/// (equal lines first, then a deletion when it keeps the LCS, else an addition).
pub fn diff_lines(old: &str, new: &str) -> Vec<DiffRow> {
    if old.is_empty() {
        return new.split('\n').map(|t| DiffRow::new(DiffKind::Add, t)).collect();
    }
    if new.is_empty() {
        return old.split('\n').map(|t| DiffRow::new(DiffKind::Del, t)).collect();
    }
    let a: Vec<&str> = old.split('\n').collect();
    let b: Vec<&str> = new.split('\n').collect();
    // The walk always takes equal leading lines as context: trimming them changes nothing.
    let p = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let mut rows: Vec<DiffRow> = a[..p].iter().map(|t| DiffRow::new(DiffKind::Ctx, t)).collect();
    let (a, b) = (&a[p..], &b[p..]);
    let (n, m) = (a.len(), b.len());
    if (n + 1).saturating_mul(m + 1) > MAX_DIFF_CELLS {
        rows.extend(a.iter().map(|t| DiffRow::new(DiffKind::Del, t)));
        rows.extend(b.iter().map(|t| DiffRow::new(DiffKind::Add, t)));
        return rows;
    }
    let w = m + 1;
    let mut dp = vec![0u32; (n + 1) * w];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i * w + j] = if a[i] == b[j] { dp[(i + 1) * w + j + 1] + 1 } else { dp[(i + 1) * w + j].max(dp[i * w + j + 1]) };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i] == b[j] {
            rows.push(DiffRow::new(DiffKind::Ctx, a[i]));
            i += 1;
            j += 1;
        } else if dp[(i + 1) * w + j] >= dp[i * w + j + 1] {
            rows.push(DiffRow::new(DiffKind::Del, a[i]));
            i += 1;
        } else {
            rows.push(DiffRow::new(DiffKind::Add, b[j]));
            j += 1;
        }
    }
    rows.extend(a[i..].iter().map(|t| DiffRow::new(DiffKind::Del, t)));
    rows.extend(b[j..].iter().map(|t| DiffRow::new(DiffKind::Add, t)));
    rows
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct DiffStat {
    pub add: usize,
    pub del: usize,
}

fn diff_texts(c: &Value) -> (&str, &str) {
    (str_of(c, "oldText").unwrap_or(""), str_of(c, "newText").unwrap_or(""))
}

/// "+N −M" over all diff blocks; `None` when there is no diff.
pub fn diff_stat(content: &[Value]) -> Option<DiffStat> {
    let mut s = DiffStat { add: 0, del: 0 };
    let mut has = false;
    for c in content.iter().filter(|c| str_of(c, "type") == Some("diff")) {
        has = true;
        let (o, n) = diff_texts(c);
        for r in diff_lines(o, n) {
            match r.kind {
                DiffKind::Add => s.add += 1,
                DiffKind::Del => s.del += 1,
                DiffKind::Ctx => {}
            }
        }
    }
    has.then_some(s)
}

// ── tool body (TOOL-004/005) ────────────────────────────────────────────────

/// One part of a tool's output; `reminder` parts are dimmed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OutputPart {
    pub text: String,
    pub reminder: bool,
}

/// Tool output text: a single fence unwrapped (its language shown), system
/// reminders split out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ToolOutput {
    pub lang: Option<String>,
    pub body: String,
    pub parts: Vec<OutputPart>,
}

/// JS ``/^```([\w+-]*)\n([\s\S]*?)\n?```$/`` on the trimmed text.
fn unfence(t: &str) -> Option<(&str, &str)> {
    let rest = t.strip_prefix("```")?;
    let lang_len = rest.bytes().take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'-')).count();
    let body_start = 3 + lang_len + 1;
    if rest.as_bytes().get(lang_len) != Some(&b'\n') || !t.ends_with("```") || t.len() < body_start + 3 {
        return None;
    }
    let body = &t[body_start..t.len() - 3];
    Some((&rest[..lang_len], body.strip_suffix('\n').unwrap_or(body)))
}

pub fn tool_output(text: &str) -> ToolOutput {
    let fence = unfence(text.trim());
    let lang = fence.map(|f| f.0).filter(|l| !l.is_empty()).map(str::to_string);
    let body = fence.map_or(text, |f| f.1).to_string();
    const OPEN: &str = "<system-reminder>";
    const CLOSE: &str = "</system-reminder>";
    let mut parts = Vec::new();
    let mut push = |s: &str, reminder: bool| {
        if !s.is_empty() {
            parts.push(OutputPart { text: s.to_string(), reminder });
        }
    };
    let mut rest = body.as_str();
    loop {
        let found = rest.find(OPEN).and_then(|a| rest[a + OPEN.len()..].find(CLOSE).map(|b| (a, a + OPEN.len() + b + CLOSE.len())));
        let Some((a, b)) = found else {
            push(rest, false);
            break;
        };
        push(&rest[..a], false);
        push(&rest[a..b], true);
        rest = &rest[b..];
    }
    ToolOutput { lang, body, parts }
}

/// One section of an expanded tool card, in content order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ToolSection {
    Diff {
        path: Option<String>,
        #[serde(rename = "oldText")]
        old_text: String,
        #[serde(rename = "newText")]
        new_text: String,
    },
    Text {
        text: String,
    },
}

pub fn tool_sections(content: &[Value]) -> Vec<ToolSection> {
    content
        .iter()
        .filter_map(|c| {
            if str_of(c, "type") == Some("diff") {
                let (o, n) = diff_texts(c);
                return Some(ToolSection::Diff { path: nonempty(c, "path").map(str::to_string), old_text: o.into(), new_text: n.into() });
            }
            let t = text_of(c.get("content"));
            (!t.is_empty()).then(|| ToolSection::Text { text: t.to_string() })
        })
        .collect()
}

/// Everything a tool card draws, computed once per item update.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolCard {
    pub meta: ToolMeta,
    pub title: String,
    pub full_title: String,
    pub status: &'static str,
    pub stat: Option<DiffStat>,
    pub has_content: bool,
    pub sections: Vec<CardSection>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CardSection {
    Diff { path: Option<String>, rows: Vec<DiffRow> },
    Output(ToolOutput),
}

impl ToolCard {
    pub fn new(kind: Option<&str>, title: &str, status: &str, content: &[Value]) -> ToolCard {
        let sections = tool_sections(content)
            .into_iter()
            .map(|s| match s {
                ToolSection::Diff { path, old_text, new_text } => CardSection::Diff { path, rows: diff_lines(&old_text, &new_text) },
                ToolSection::Text { text } => CardSection::Output(tool_output(&text)),
            })
            .collect::<Vec<_>>();
        let stat = content.iter().any(|c| str_of(c, "type") == Some("diff")).then(|| {
            let mut s = DiffStat { add: 0, del: 0 };
            for r in sections.iter().flat_map(|s| match s {
                CardSection::Diff { rows, .. } => rows.as_slice(),
                _ => &[],
            }) {
                match r.kind {
                    DiffKind::Add => s.add += 1,
                    DiffKind::Del => s.del += 1,
                    DiffKind::Ctx => {}
                }
            }
            s
        });
        ToolCard {
            meta: tool_meta(kind),
            title: display_title(kind, title),
            full_title: title.to_string(),
            status: tool_status(status),
            stat,
            has_content: has_content(content),
            sections,
        }
    }

    /// The fallback when building a card failed (see [`crate::safe`]): the
    /// raw title, no content.
    pub fn plain(title: &str, status: &str) -> ToolCard {
        ToolCard {
            meta: tool_meta(None),
            title: title.to_string(),
            full_title: title.to_string(),
            status: tool_status(status),
            stat: None,
            has_content: false,
            sections: Vec::new(),
        }
    }
}

// ── thinking (CHAT-013/014) ─────────────────────────────────────────────────

/// "Thinking…" while live, "Thought for Ns" once settled (min 1 s), else "Thinking".
pub fn thought_label(live: bool, started_at: Option<f64>, ended_at: Option<f64>) -> String {
    if live {
        return "Thinking…".into();
    }
    match (started_at, ended_at) {
        // JS Math.round: half rounds up.
        (Some(a), Some(b)) => format!("Thought for {}s", (((b - a) / 1000.0 + 0.5).floor() as i64).max(1)),
        _ => "Thinking".into(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WorkingRow {
    #[serde(rename = "showWorking")]
    pub show_working: bool,
    /// The id of the thought that pulses (the last one, while working).
    #[serde(rename = "liveThought")]
    pub live_thought: Option<String>,
}

/// `kinds`: (kind, id) of every item in order.
pub fn working_row<'a>(items: impl IntoIterator<Item = (&'a str, &'a str)>, working: bool) -> WorkingRow {
    let mut last_thought = None;
    let mut last = None;
    for (kind, id) in items {
        if kind == "thought" {
            last_thought = Some(id);
        }
        last = Some((kind, id));
    }
    let thinking = working && matches!(last, Some(("thought", id)) if Some(id) == last_thought);
    WorkingRow { show_working: working && !thinking, live_thought: if working { last_thought.map(str::to_string) } else { None } }
}

// ── plan (TOOL-006) ─────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlanEntry {
    pub done: bool,
    pub text: String,
}

pub fn plan_entries(entries: &[Value]) -> Vec<PlanEntry> {
    entries
        .iter()
        .map(|e| PlanEntry { done: str_of(e, "status") == Some("completed"), text: str_of(e, "content").unwrap_or("").to_string() })
        .collect()
}

// ── permissions (PERM-001/002/003) ──────────────────────────────────────────

/// The tool call's text blocks joined (an ExitPlanMode plan), or "".
pub fn plan_text(request: &Value) -> String {
    let content = request.pointer("/toolCall/content").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    content.iter().map(|c| text_of(c.get("content"))).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n")
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PermissionAction {
    pub label: String,
    /// `None`: "Reject" with no option (answered as cancelled).
    #[serde(rename = "optionId")]
    pub option_id: Option<String>,
}

fn options(request: &Value) -> &[Value] {
    request.get("options").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

pub fn permission_actions(request: &Value) -> Vec<PermissionAction> {
    let opts = options(request);
    let mut out: Vec<PermissionAction> = opts
        .iter()
        .map(|o| PermissionAction {
            label: str_of(o, "name").unwrap_or("").to_string(),
            option_id: Some(str_of(o, "optionId").unwrap_or("").to_string()),
        })
        .collect();
    if !opts.iter().any(|o| matches!(str_of(o, "kind"), Some("reject_once" | "reject_always"))) {
        out.push(PermissionAction { label: "Reject".into(), option_id: None });
    }
    out
}

pub fn permission_resolved(request: &Value, resolved: &str) -> String {
    if resolved == "__cancelled__" {
        return "Cancelled".into();
    }
    let name = options(request).iter().find(|o| str_of(o, "optionId") == Some(resolved)).and_then(|o| str_of(o, "name"));
    format!("Answered: {}", name.unwrap_or(resolved))
}

// ── question forms (PERM-005) ───────────────────────────────────────────────

pub const ASK_OPTION_META_KEY: &str = "_claude/askUserQuestionOption";

/// An option's secondary text: `_meta` description, else the part of a
/// "label — description" title after the label.
pub fn option_description(o: &Value) -> Option<String> {
    if let Some(d) = o.get("_meta").and_then(|m| m.get(ASK_OPTION_META_KEY)).and_then(|m| nonempty(m, "description")) {
        return Some(d.to_string());
    }
    let c = str_of(o, "const").unwrap_or("");
    let title = nonempty(o, "title")?;
    title.strip_prefix(&format!("{c} — ")).map(str::to_string)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldKind {
    Single,
    Multi,
    Text,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FieldOption {
    pub value: String,
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FormField {
    pub key: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub kind: FieldKind,
    pub options: Vec<FieldOption>,
    pub placeholder: Option<String>,
}

pub fn form_fields(request: &Value) -> Vec<FormField> {
    let Some(props) = request.pointer("/requestedSchema/properties").and_then(Value::as_object) else { return Vec::new() };
    props
        .iter()
        .map(|(k, f)| {
            let one_of = f.get("oneOf").and_then(Value::as_array);
            let any_of = (str_of(f, "type") == Some("array")).then(|| f.pointer("/items/anyOf").and_then(Value::as_array)).flatten();
            let (kind, opts) = match (one_of, any_of) {
                (Some(o), _) => (FieldKind::Single, o.as_slice()),
                (None, Some(o)) => (FieldKind::Multi, o.as_slice()),
                _ => (FieldKind::Text, &[][..]),
            };
            let title = nonempty(f, "title").map(str::to_string);
            let description = nonempty(f, "description").map(str::to_string);
            FormField {
                key: k.clone(),
                placeholder: (kind == FieldKind::Text).then(|| title.clone().or_else(|| description.clone()).unwrap_or_default()),
                title,
                description,
                kind,
                options: opts
                    .iter()
                    .map(|o| FieldOption { value: str_of(o, "const").unwrap_or("").to_string(), description: option_description(o) })
                    .collect(),
            }
        })
        .collect()
}

/// The answers collected so far (JS object: key order = first set).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FormValues(pub Map<String, Value>);

impl FormValues {
    pub fn set(&mut self, key: &str, value: Value) {
        self.0.insert(key.to_string(), value);
    }

    /// Add `label` to a multi-select list, or remove it if present.
    pub fn toggle(&mut self, key: &str, label: &str) {
        let mut arr: Vec<Value> = self.0.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
        if arr.iter().any(|v| v.as_str() == Some(label)) {
            arr.retain(|v| v.as_str() != Some(label));
        } else {
            arr.push(Value::String(label.to_string()));
        }
        self.0.insert(key.to_string(), Value::Array(arr));
    }

    pub fn str(&self, key: &str) -> Option<&str> {
        self.0.get(key).and_then(Value::as_str)
    }

    pub fn picked(&self, key: &str, label: &str) -> bool {
        self.0.get(key).and_then(Value::as_array).is_some_and(|a| a.iter().any(|v| v.as_str() == Some(label)))
    }

    /// The `accept` response the form submits.
    pub fn accept(&self) -> Value {
        serde_json::json!({ "action": "accept", "content": Value::Object(self.0.clone()) })
    }
}

pub fn decline() -> Value {
    serde_json::json!({ "action": "decline" })
}

/// "Answered" / "Skipped" / "Cancelled".
pub fn elicitation_resolved(resolved: &Value) -> &'static str {
    match str_of(resolved, "action") {
        Some("accept") => "Answered",
        Some("decline") => "Skipped",
        _ => "Cancelled",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn display_title_runs() {
        assert_eq!(display_title(Some("edit"), "Edit a/b.rs and c/d/"), "Edit b.rs and c/d/");
        assert_eq!(display_title(Some("read"), "Read  /x/y  z"), "Read  y  z");
        assert_eq!(display_title(Some("execute"), "ls a/b"), "ls a/b");
    }

    #[test]
    fn diff_cap_falls_back() {
        let old: String = (0..2100).map(|i| format!("o{i}\n")).collect();
        let new: String = (0..2100).map(|i| format!("n{i}\n")).collect();
        let rows = diff_lines(&format!("same\n{old}"), &format!("same\n{new}"));
        assert_eq!(rows[0], DiffRow::new(DiffKind::Ctx, "same"));
        assert_eq!(rows[1].kind, DiffKind::Del);
        assert_eq!(rows.iter().filter(|r| r.kind == DiffKind::Add).count(), 2101);
    }

    #[test]
    fn card_combines() {
        let c = ToolCard::new(
            Some("edit"),
            "Edit src/a.rs",
            "completed",
            &[
                json!({"type":"diff","path":"/p/src/a.rs","oldText":"a\nb","newText":"a\nc"}),
                json!({"type":"content","content":{"type":"text","text":"```rust\nok\n```"}}),
            ],
        );
        assert_eq!(c.title, "Edit a.rs");
        assert_eq!(c.stat, Some(DiffStat { add: 1, del: 1 }));
        assert!(matches!(&c.sections[1], CardSection::Output(o) if o.lang.as_deref() == Some("rust") && o.body == "ok"));
    }
}
