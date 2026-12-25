//! Events → thread items. Port of src/renderer/src/acp/buildThread.ts, checked
//! against docs/rewrite/fixtures/build-thread.json.

use serde::Serialize;
use serde_json::{Number, Value};
use std::collections::HashMap;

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
        .filter_map(|b| {
            Some(ThreadImage { mime_type: str_field(b, "mimeType")?, data: str_field(b, "data")? })
        })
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

pub fn build_thread(events: &[Value]) -> Vec<ThreadItem> {
    let mut items: Vec<ThreadItem> = Vec::new();
    let mut tool_index: HashMap<String, usize> = HashMap::new();
    let mut plan_index: Option<usize> = None;

    fn settle_open_tools(items: &mut [ThreadItem], tool_index: &HashMap<String, usize>) {
        for &idx in tool_index.values() {
            if let Some(ThreadItem::Tool { status, .. }) = items.get_mut(idx) {
                if is_tool_running(status) {
                    *status = "cancelled".into();
                }
            }
        }
    }

    for (idx, e) in events.iter().enumerate() {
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
                items.push(ThreadItem::User {
                    id: format!("u{i}"),
                    text: blocks.iter().map(|b| text_of(Some(b))).collect(),
                    images: (!images.is_empty()).then_some(images),
                    meta,
                });
            }
            "acp_update" => {
                let Some(u) = e.get("update") else { continue };
                let su = u.get("sessionUpdate").and_then(Value::as_str).unwrap_or("");
                let chunk = text_of(u.get("content"));
                match su {
                    "agent_message_chunk" => match items.last_mut() {
                        Some(ThreadItem::Assistant { text, .. }) => text.push_str(chunk),
                        _ => items.push(ThreadItem::Assistant { id: format!("a{i}"), text: chunk.into() }),
                    },
                    "agent_thought_chunk" => {
                        let rx = number_field(e, "rxAt");
                        match items.last_mut() {
                            Some(ThreadItem::Thought { text, ended_at, .. }) => {
                                text.push_str(chunk);
                                if rx.is_some() {
                                    *ended_at = rx;
                                }
                            }
                            _ => items.push(ThreadItem::Thought {
                                id: format!("t{i}"),
                                text: chunk.into(),
                                started_at: rx.clone(),
                                ended_at: rx,
                            }),
                        }
                    }
                    "user_message_chunk" => match items.last_mut() {
                        Some(ThreadItem::User { text, .. }) => text.push_str(chunk),
                        _ => items.push(ThreadItem::User { id: format!("uc{i}"), text: chunk.into(), images: None, meta: None }),
                    },
                    "tool_call" => {
                        tool_index.insert(str_field(u, "toolCallId").unwrap_or_default(), items.len());
                        items.push(new_tool(&i, u));
                    }
                    "tool_call_update" => {
                        let tcid = str_field(u, "toolCallId").unwrap_or_default();
                        match tool_index.get(&tcid).copied() {
                            Some(ix) => {
                                if let Some(ThreadItem::Tool { status, title, tool_kind, content, .. }) = items.get_mut(ix) {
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
                                }
                            }
                            None => {
                                tool_index.insert(tcid, items.len());
                                items.push(new_tool(&i, u));
                            }
                        }
                    }
                    "plan" => {
                        let entries = u.get("entries").and_then(Value::as_array).cloned().unwrap_or_default();
                        match plan_index {
                            Some(p) => {
                                if let Some(ThreadItem::Plan { entries: en, .. }) = items.get_mut(p) {
                                    *en = entries;
                                }
                            }
                            None => {
                                plan_index = Some(items.len());
                                items.push(ThreadItem::Plan { id: format!("plan{i}"), entries });
                            }
                        }
                    }
                    _ => {}
                }
            }
            "acp_permission" => items.push(ThreadItem::Permission {
                id: format!("perm{i}"),
                request_id: str_field(e, "requestId").unwrap_or_default(),
                request: e.get("request").cloned().unwrap_or(Value::Null),
                resolved: str_field(e, "resolved"),
            }),
            "acp_elicitation" => items.push(ThreadItem::Elicitation {
                id: format!("elicit{i}"),
                request_id: str_field(e, "requestId").unwrap_or_default(),
                request: e.get("request").cloned().unwrap_or(Value::Null),
                resolved: e.get("resolved").filter(|v| !v.is_null()).cloned(),
            }),
            "acp_stop" => {
                let cancelled = e
                    .get("stopReason")
                    .and_then(Value::as_str)
                    .is_some_and(|r| r.to_ascii_lowercase().contains("cancel"));
                if cancelled {
                    settle_open_tools(&mut items, &tool_index);
                    items.push(ThreadItem::Interrupted { id: format!("stop{i}") });
                }
            }
            "acp_notice" => items.push(ThreadItem::Notice {
                id: format!("notice{i}"),
                text: str_field(e, "text").unwrap_or_default(),
                notice: str_field(e, "notice"),
            }),
            "acp_error" => {
                settle_open_tools(&mut items, &tool_index);
                items.push(ThreadItem::Error { id: format!("err{i}"), message: str_field(e, "message").unwrap_or_default() });
            }
            _ => {}
        }
    }
    items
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
