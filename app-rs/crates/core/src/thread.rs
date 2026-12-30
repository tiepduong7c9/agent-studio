//! Events → thread items. Port of src/renderer/src/acp/buildThread.ts, checked
//! against docs/rewrite/fixtures/build-thread.json.
//!
//! [`ThreadModel`] is the incremental form: `apply(event)` changes the items
//! in place and returns a [`Delta`] (which item range to re-render).
//! [`build_thread`] is a fold of `apply` over all events.

use serde::Serialize;
use serde_json::{Number, Value};
use std::collections::HashMap;
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ThreadImage {
    #[serde(rename = "mimeType")]
    pub mime_type: String,
    pub data: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ThreadItem {
    User {
        id: String,
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        images: Option<Vec<ThreadImage>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        meta: Option<Value>,
    },
    Assistant {
        id: String,
        text: String,
    },
    Thought {
        id: String,
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        started_at: Option<Number>,
        #[serde(skip_serializing_if = "Option::is_none")]
        ended_at: Option<Number>,
    },
    Tool {
        id: String,
        tool_call_id: String,
        title: String,
        status: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        tool_kind: Option<String>,
        content: Vec<Value>,
    },
    Plan {
        id: String,
        entries: Vec<Value>,
    },
    Permission {
        id: String,
        request_id: String,
        request: Value,
        #[serde(skip_serializing_if = "Option::is_none")]
        resolved: Option<String>,
    },
    Elicitation {
        id: String,
        request_id: String,
        request: Value,
        #[serde(skip_serializing_if = "Option::is_none")]
        resolved: Option<Value>,
    },
    Notice {
        id: String,
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        notice: Option<String>,
    },
    Interrupted {
        id: String,
    },
    Error {
        id: String,
        message: String,
    },
}

impl ThreadItem {
    pub fn id(&self) -> &str {
        match self {
            ThreadItem::User { id, .. }
            | ThreadItem::Assistant { id, .. }
            | ThreadItem::Thought { id, .. }
            | ThreadItem::Tool { id, .. }
            | ThreadItem::Plan { id, .. }
            | ThreadItem::Permission { id, .. }
            | ThreadItem::Elicitation { id, .. }
            | ThreadItem::Notice { id, .. }
            | ThreadItem::Interrupted { id }
            | ThreadItem::Error { id, .. } => id,
        }
    }
}

pub fn is_tool_running(status: &str) -> bool {
    !matches!(status, "completed" | "failed" | "cancelled")
}

/// CHAT-018: whether a row sits on the timeline (has a dot and connectors).
/// User bubbles (incl. app messages), notices and interrupted rows don't.
pub fn on_rail(it: &ThreadItem) -> bool {
    !matches!(it, ThreadItem::User { .. } | ThreadItem::Notice { .. } | ThreadItem::Interrupted { .. })
}

/// CHAT-018 connectors of row `ix` (AcpThread.css `.acp-row::after`): each
/// rail row joins the next one when that is on the rail too, so the line
/// never overhangs the first or last dot and breaks around user / meta rows.
/// (from the previous row down to this dot, from this dot down to the next).
pub fn rail_segments(on: impl Fn(usize) -> Option<bool>, ix: usize) -> (bool, bool) {
    if on(ix) != Some(true) {
        return (false, false);
    }
    let up = ix > 0 && on(ix - 1) == Some(true);
    (up, on(ix + 1) == Some(true))
}

fn text_of(c: Option<&Value>) -> &str {
    c.and_then(|c| c.get("text")).and_then(Value::as_str).unwrap_or("")
}

fn str_field(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::to_string)
}

/// Non-empty string field (JS `x || fallback` semantics).
fn nonempty(v: &Value, k: &str) -> Option<String> {
    str_field(v, k).filter(|s| !s.is_empty())
}

fn number_field(v: &Value, k: &str) -> Option<Number> {
    match v.get(k) {
        Some(Value::Number(n)) => Some(n.clone()),
        _ => None,
    }
}

fn images_of(blocks: &[Value]) -> Vec<ThreadImage> {
    blocks
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("image"))
        .filter_map(|b| Some(ThreadImage { mime_type: str_field(b, "mimeType")?, data: str_field(b, "data")? }))
        .collect()
}

fn new_tool(i: &str, u: &Value) -> ThreadItem {
    ThreadItem::Tool {
        id: format!("tool{i}"),
        tool_call_id: str_field(u, "toolCallId").unwrap_or_default(),
        title: nonempty(u, "title").unwrap_or_else(|| "Tool".into()),
        status: nonempty(u, "status").unwrap_or_else(|| "pending".into()),
        tool_kind: str_field(u, "kind"),
        content: u.get("content").and_then(Value::as_array).cloned().unwrap_or_default(),
    }
}

/// What changed in the item list: the items in `removed` (old indices) were
/// replaced by `inserted` items starting at `removed.start`. Feeds
/// `ListState::splice` directly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delta {
    pub removed: Range<usize>,
    pub inserted: usize,
}

impl Delta {
    pub const NONE: Delta = Delta { removed: 0..0, inserted: 0 };

    pub fn is_empty(&self) -> bool {
        self.removed.is_empty() && self.inserted == 0
    }

    /// Replace everything: `old_len` items by `new_len`.
    pub fn reset(old_len: usize, new_len: usize) -> Delta {
        Delta { removed: 0..old_len, inserted: new_len }
    }

    /// The new-index range of the inserted items.
    pub fn inserted_range(&self) -> Range<usize> {
        self.removed.start..self.removed.start + self.inserted
    }

    /// One delta equivalent to applying `self` and then `next` (whose indices
    /// are relative to the list after `self`).
    pub fn then(&self, next: &Delta) -> Delta {
        if self.is_empty() {
            return next.clone();
        }
        if next.is_empty() {
            return self.clone();
        }
        let (a0, a1, an) = (self.removed.start, self.removed.end, self.inserted);
        let (b0, b1, bn) = (next.removed.start, next.removed.end, next.inserted);
        let grow_a = an as isize - (a1 - a0) as isize;
        let start = a0.min(b0);
        // `next`'s end, mapped back to old indices (inside a's inserted items → a's end).
        let b1_old = if b1 >= a0 + an { (b1 as isize - grow_a) as usize } else { a1 };
        let end = a1.max(b1_old);
        let grow_b = bn as isize - (b1 - b0) as isize;
        let inserted = ((end - start) as isize + grow_a + grow_b) as usize;
        Delta { removed: start..end, inserted }
    }
}

/// Tracks the changed span while one event is applied.
#[derive(Default)]
struct Change {
    lo: Option<usize>,
    hi: usize,
}

impl Change {
    fn touch(&mut self, ix: usize) {
        self.lo = Some(self.lo.map_or(ix, |l| l.min(ix)));
        self.hi = self.hi.max(ix + 1);
    }
    fn delta(self, old_len: usize, new_len: usize) -> Delta {
        let appended = new_len - old_len;
        let lo = self.lo.unwrap_or(old_len);
        let hi = if appended > 0 { old_len } else { self.hi.max(lo) };
        let d = Delta { removed: lo..hi, inserted: (hi - lo) + appended };
        if d.is_empty() {
            Delta::NONE
        } else {
            d
        }
    }
}

/// Incremental thread builder: the state `build_thread` keeps between events.
#[derive(Clone, Debug, Default)]
pub struct ThreadModel {
    pub items: Vec<ThreadItem>,
    tool_index: HashMap<String, usize>,
    plan_index: Option<usize>,
    /// Number of events applied (ids of seq-less events use it).
    events: usize,
}

impl ThreadModel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_events(events: &[Value]) -> Self {
        let mut m = Self::new();
        for e in events {
            m.apply(e);
        }
        m
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    fn settle_open_tools(&mut self, ch: &mut Change) {
        for &idx in self.tool_index.values() {
            if let Some(ThreadItem::Tool { status, .. }) = self.items.get_mut(idx) {
                if is_tool_running(status) {
                    *status = "cancelled".into();
                    ch.touch(idx);
                }
            }
        }
    }

    /// Apply one event (any type; unknown ones still count for ids).
    pub fn apply(&mut self, e: &Value) -> Delta {
        let idx = self.events;
        self.events += 1;
        let old_len = self.items.len();
        let mut ch = Change::default();
        let seq = e.get("firstSeq").and_then(Value::as_i64).or_else(|| e.get("seq").and_then(Value::as_i64));
        let i = match seq {
            Some(s) => format!("s{s}"),
            None => idx.to_string(),
        };
        let ty = e.get("type").and_then(Value::as_str).unwrap_or("");
        match ty {
            "acp_user" => {
                let blocks = e.get("blocks").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
                let images = images_of(blocks);
                let meta = blocks.iter().find_map(|b| b.get("_meta").filter(|m| !m.is_null()).cloned());
                self.items.push(ThreadItem::User {
                    id: format!("u{i}"),
                    text: blocks.iter().map(|b| text_of(Some(b))).collect(),
                    images: (!images.is_empty()).then_some(images),
                    meta,
                });
            }
            "acp_update" => {
                let Some(u) = e.get("update") else { return Delta::NONE };
                let su = u.get("sessionUpdate").and_then(Value::as_str).unwrap_or("");
                let chunk = text_of(u.get("content"));
                match su {
                    "agent_message_chunk" => match self.items.last_mut() {
                        Some(ThreadItem::Assistant { text, .. }) => {
                            text.push_str(chunk);
                            ch.touch(old_len - 1);
                        }
                        _ => self.items.push(ThreadItem::Assistant { id: format!("a{i}"), text: chunk.into() }),
                    },
                    "agent_thought_chunk" => {
                        let rx = number_field(e, "rxAt");
                        match self.items.last_mut() {
                            Some(ThreadItem::Thought { text, ended_at, .. }) => {
                                text.push_str(chunk);
                                if rx.is_some() {
                                    *ended_at = rx;
                                }
                                ch.touch(old_len - 1);
                            }
                            _ => self.items.push(ThreadItem::Thought {
                                id: format!("t{i}"),
                                text: chunk.into(),
                                started_at: rx.clone(),
                                ended_at: rx,
                            }),
                        }
                    }
                    "user_message_chunk" => match self.items.last_mut() {
                        Some(ThreadItem::User { text, .. }) => {
                            text.push_str(chunk);
                            ch.touch(old_len - 1);
                        }
                        _ => self.items.push(ThreadItem::User { id: format!("uc{i}"), text: chunk.into(), images: None, meta: None }),
                    },
                    "tool_call" => {
                        self.tool_index.insert(str_field(u, "toolCallId").unwrap_or_default(), old_len);
                        self.items.push(new_tool(&i, u));
                    }
                    "tool_call_update" => {
                        let tcid = str_field(u, "toolCallId").unwrap_or_default();
                        match self.tool_index.get(&tcid).copied() {
                            Some(ix) => {
                                if let Some(ThreadItem::Tool { status, title, tool_kind, content, .. }) = self.items.get_mut(ix) {
                                    if let Some(s) = nonempty(u, "status") {
                                        *status = s;
                                    }
                                    if let Some(t) = nonempty(u, "title") {
                                        *title = t;
                                    }
                                    if let Some(k) = nonempty(u, "kind") {
                                        *tool_kind = Some(k);
                                    }
                                    if let Some(c) = u.get("content").and_then(Value::as_array).filter(|c| !c.is_empty()) {
                                        *content = c.clone();
                                    }
                                    ch.touch(ix);
                                }
                            }
                            None => {
                                self.tool_index.insert(tcid, old_len);
                                self.items.push(new_tool(&i, u));
                            }
                        }
                    }
                    "plan" => {
                        let entries = u.get("entries").and_then(Value::as_array).cloned().unwrap_or_default();
                        match self.plan_index {
                            Some(p) => {
                                if let Some(ThreadItem::Plan { entries: en, .. }) = self.items.get_mut(p) {
                                    *en = entries;
                                    ch.touch(p);
                                }
                            }
                            None => {
                                self.plan_index = Some(old_len);
                                self.items.push(ThreadItem::Plan { id: format!("plan{i}"), entries });
                            }
                        }
                    }
                    _ => {}
                }
            }
            "acp_permission" => self.items.push(ThreadItem::Permission {
                id: format!("perm{i}"),
                request_id: str_field(e, "requestId").unwrap_or_default(),
                request: e.get("request").cloned().unwrap_or(Value::Null),
                resolved: str_field(e, "resolved"),
            }),
            "acp_elicitation" => self.items.push(ThreadItem::Elicitation {
                id: format!("elicit{i}"),
                request_id: str_field(e, "requestId").unwrap_or_default(),
                request: e.get("request").cloned().unwrap_or(Value::Null),
                resolved: e.get("resolved").filter(|v| !v.is_null()).cloned(),
            }),
            "acp_stop" => {
                let cancelled = e.get("stopReason").and_then(Value::as_str).is_some_and(|r| r.to_ascii_lowercase().contains("cancel"));
                if cancelled {
                    self.settle_open_tools(&mut ch);
                    self.items.push(ThreadItem::Interrupted { id: format!("stop{i}") });
                }
            }
            "acp_notice" => self.items.push(ThreadItem::Notice {
                id: format!("notice{i}"),
                text: str_field(e, "text").unwrap_or_default(),
                notice: str_field(e, "notice"),
            }),
            "acp_error" => {
                self.settle_open_tools(&mut ch);
                self.items.push(ThreadItem::Error { id: format!("err{i}"), message: str_field(e, "message").unwrap_or_default() });
            }
            _ => {}
        }
        ch.delta(old_len, self.items.len())
    }

    /// Mark permission `request_id` answered (`None` → cancelled), as the
    /// engine does in its history without a live event.
    pub fn resolve_permission(&mut self, request_id: &str, option_id: Option<&str>) -> Delta {
        let mut ch = Change::default();
        for (ix, it) in self.items.iter_mut().enumerate() {
            if let ThreadItem::Permission { request_id: r, resolved, .. } = it {
                if r == request_id {
                    *resolved = Some(option_id.unwrap_or("__cancelled__").to_string());
                    ch.touch(ix);
                }
            }
        }
        let n = self.items.len();
        ch.delta(n, n)
    }

    /// Mark question form `request_id` answered with `response` (PERM-005).
    pub fn resolve_elicitation(&mut self, request_id: &str, response: &Value) -> Delta {
        let mut ch = Change::default();
        for (ix, it) in self.items.iter_mut().enumerate() {
            if let ThreadItem::Elicitation { request_id: r, resolved, .. } = it {
                if r == request_id {
                    *resolved = Some(response.clone());
                    ch.touch(ix);
                }
            }
        }
        let n = self.items.len();
        ch.delta(n, n)
    }

    /// Settle every still-open permission and question form as cancelled (a
    /// turn ended; the engine does the same in its history).
    pub fn cancel_open_permissions(&mut self) -> Delta {
        let mut ch = Change::default();
        for (ix, it) in self.items.iter_mut().enumerate() {
            match it {
                ThreadItem::Permission { resolved: resolved @ None, .. } => {
                    *resolved = Some("__cancelled__".into());
                    ch.touch(ix);
                }
                ThreadItem::Elicitation { resolved: resolved @ None, .. } => {
                    *resolved = Some(serde_json::json!({ "action": "cancel" }));
                    ch.touch(ix);
                }
                _ => {}
            }
        }
        let n = self.items.len();
        ch.delta(n, n)
    }
}

/// All items for `events` (a fold of [`ThreadModel::apply`]).
pub fn build_thread(events: &[Value]) -> Vec<ThreadItem> {
    ThreadModel::from_events(events).items
}

/// The conversation's opening human prompt, collapsed to one line.
pub fn recap_of(events: &[Value]) -> Option<String> {
    for e in events {
        if e.get("type").and_then(Value::as_str) != Some("acp_user") {
            continue;
        }
        for b in e.get("blocks").and_then(Value::as_array).into_iter().flatten() {
            if let Some(t) = b.get("text").and_then(Value::as_str) {
                let t = t.trim();
                if !t.is_empty() && !t.starts_with('<') {
                    return Some(t.split_whitespace().collect::<Vec<_>>().join(" "));
                }
            }
        }
    }
    None
}

/// Friendly model label, e.g. "claude-opus-4-5-…" → "Opus 4.5".
pub fn model_label(id: Option<&str>) -> Option<String> {
    let id = id.filter(|s| !s.is_empty())?;
    let lower = id.to_lowercase();
    let fam = if lower.contains("opus") {
        "Opus"
    } else if lower.contains("sonnet") {
        "Sonnet"
    } else if lower.contains("haiku") {
        "Haiku"
    } else {
        return Some(id.to_string());
    };
    // First `(\d+)-(\d+)`.
    let b = id.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let s1 = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            if i + 1 < b.len() && b[i] == b'-' && b[i + 1].is_ascii_digit() {
                let mut j = i + 1;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                return Some(format!("{fam} {}.{}", &id[s1..i], &id[i + 1..j]));
            }
        } else {
            i += 1;
        }
    }
    Some(fam.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rail_connects_rail_rows_only() {
        // user, thought, tool, notice, assistant, tool, user, error
        let on = [false, true, true, false, true, true, false, true];
        let seg = |ix| rail_segments(|i| on.get(i).copied(), ix);
        assert_eq!(seg(0), (false, false));
        assert_eq!(seg(1), (false, true));
        assert_eq!(seg(2), (true, false));
        assert_eq!(seg(3), (false, false));
        assert_eq!(seg(4), (false, true));
        assert_eq!(seg(5), (true, false));
        assert_eq!(seg(7), (false, false), "the last row has no connector below");
        assert!(!on_rail(&ThreadItem::Interrupted { id: "i".into() }));
        assert!(on_rail(&ThreadItem::Error { id: "e".into(), message: "x".into() }));
    }

    /// Apply `d` to `mirror` using the model's current items.
    fn splice(mirror: &mut Vec<usize>, d: &Delta, next_id: &mut usize) {
        let new: Vec<usize> = (0..d.inserted)
            .map(|_| {
                *next_id += 1;
                *next_id
            })
            .collect();
        mirror.splice(d.removed.clone(), new);
    }

    #[test]
    fn delta_then_composes() {
        // Exhaustive-ish: compose random small deltas and compare against sequential application by length.
        let mut seed = 7u64;
        let mut rnd = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) as usize) % n.max(1)
        };
        for _ in 0..2000 {
            let len = rnd(8);
            let a0 = rnd(len + 1);
            let a1 = a0 + rnd(len - a0 + 1);
            let a = Delta { removed: a0..a1, inserted: rnd(4) };
            let mid = len - (a1 - a0) + a.inserted;
            let b0 = rnd(mid + 1);
            let b1 = b0 + rnd(mid - b0 + 1);
            let b = Delta { removed: b0..b1, inserted: rnd(4) };
            let base: Vec<usize> = (0..len).collect();
            let mut id = 100;
            let mut seq = base.clone();
            splice(&mut seq, &a, &mut id);
            splice(&mut seq, &b, &mut id);
            let c = a.then(&b);
            // Items outside c's ranges must be untouched originals, in order.
            assert_eq!(&seq[..c.removed.start], &base[..c.removed.start], "{a:?} {b:?} {c:?}");
            assert_eq!(&seq[c.removed.start + c.inserted..], &base[c.removed.end..], "{a:?} {b:?} {c:?}");
        }
    }
}
