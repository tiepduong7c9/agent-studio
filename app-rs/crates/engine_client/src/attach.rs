//! Client-side state of one attached session (ENGINE-PROTOCOL.md §5.1):
//! subscribe first, buffer live events until the snapshot arrives, then apply
//! only live events with `seq` above the snapshot's highest (plus seq-less ones).
//! Pure: no I/O, so it is unit-tested and shared by tests and the UI.
//!
//! The thread items are kept incrementally ([`ThreadModel`]): every change
//! returns a [`Delta`] for the list view instead of a full rebuild.

use crate::api::{Command, Snapshot, Usage};
use serde_json::Value;
use studio_core::models::PickerState;
use studio_core::thread::{Delta, ThreadItem, ThreadModel};

#[derive(Default, Debug)]
pub struct SessionThread {
    /// Thread-relevant events in order (stored history + live).
    pub events: Vec<Value>,
    pub max_seq: Option<i64>,
    pub claude_status: Option<String>,
    pub loading: bool,
    pub has_snapshot: bool,
    /// The Claude conversation id (`acp_reset` changes it).
    pub acp_session_id: Option<String>,
    /// Slash commands the agent advertises.
    pub commands: Vec<Command>,
    pub usage: Option<Usage>,
    /// Mode / model / effort (MODEL-001…005).
    pub pickers: PickerState,
    pending: Vec<Value>,
    model: ThreadModel,
}

fn seq_of(e: &Value) -> Option<i64> {
    e.get("seq").and_then(Value::as_i64)
}

/// Event types that become thread items (the rest are transient state).
fn is_thread_event(ty: &str) -> bool {
    matches!(ty, "acp_user" | "acp_update" | "acp_permission" | "acp_elicitation" | "acp_stop" | "acp_notice" | "acp_error")
}

impl SessionThread {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replace the thread with the snapshot's history (then apply buffered
    /// live events). Returns the delta for the whole list.
    pub fn apply_snapshot(&mut self, snap: Snapshot) -> Delta {
        let old_len = self.model.len();
        let base = snap.seq_base.unwrap_or(0);
        self.events = snap.events.into_iter().filter(|e| seq_of(e).is_none_or(|s| s >= base)).collect();
        // Floored at seqBase - 1, so a pre-restart event still in flight is dropped as seen.
        self.max_seq = match self.events.iter().filter_map(seq_of).max() {
            Some(m) => Some(m.max(base - 1)),
            None if base > 0 => Some(base - 1),
            None => None,
        };
        self.claude_status = snap.claude_status;
        self.loading = snap.loading.unwrap_or(false);
        self.acp_session_id = snap.acp_session_id;
        self.commands = snap.available_commands.unwrap_or_default();
        self.usage = snap.usage;
        self.pickers = PickerState::from_snapshot(&serde_json::json!({
            "modeState": snap.mode_state,
            "model": snap.model,
            "modelState": snap.model_state,
            "effortState": snap.effort_state,
        }));
        self.has_snapshot = true;
        self.model = ThreadModel::from_events(&self.events);
        for e in std::mem::take(&mut self.pending) {
            self.apply_event(e);
        }
        Delta::reset(old_len, self.model.len())
    }

    /// CHAT-003: the session was re-subscribed (after a reconnect or a
    /// restart) and a fresh snapshot is on its way. Until it lands, live events
    /// are buffered again; the current items stay on screen. The snapshot then
    /// re-seats the thread wholesale and the buffered events above its highest
    /// seq are applied — nothing is shown twice, nothing in between is lost.
    pub fn begin_resync(&mut self) {
        self.has_snapshot = false;
        self.pending.clear();
    }

    /// Returns true if the thread items may have changed.
    pub fn apply_live(&mut self, e: Value) -> bool {
        self.apply_event(e).is_some()
    }

    /// Apply one live event. `None`: nothing to re-render; `Some(delta)`: the
    /// list range that changed.
    pub fn apply_event(&mut self, mut e: Value) -> Option<Delta> {
        // Arrival time of live events (as the Electron store stamps them): thinking
        // blocks show "Thought for Ns" from it (CHAT-013). History keeps none.
        if let Some(o) = e.as_object_mut() {
            if !o.contains_key("rxAt") {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
                o.insert("rxAt".into(), Value::from(now));
            }
        }
        if !self.has_snapshot {
            self.pending.push(e);
            return None;
        }
        let ty = e.get("type").and_then(Value::as_str).unwrap_or("").to_string();
        match ty.as_str() {
            "acp_status" => {
                self.claude_status = e.get("claudeStatus").and_then(Value::as_str).map(str::to_string);
                return None;
            }
            "acp_commands" => {
                self.commands = e.get("commands").cloned().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
                return None;
            }
            "acp_usage" => {
                self.usage = e.get("usage").cloned().and_then(|v| serde_json::from_value(v).ok());
                return None;
            }
            "acp_mode" | "acp_model" | "acp_effort" => {
                self.pickers.apply_event(&e);
                return None;
            }
            "acp_reset" => {
                self.pickers.apply_event(&e);
                self.acp_session_id = e.get("acpSessionId").and_then(Value::as_str).map(str::to_string);
                let old = self.model.len();
                self.events.clear();
                self.model = ThreadModel::new();
                self.max_seq = None;
                self.loading = false;
                return Some(Delta::reset(old, 0));
            }
            _ => {}
        }
        if !is_thread_event(&ty) {
            return None;
        }
        if let Some(s) = seq_of(&e) {
            if self.max_seq.is_some_and(|m| s <= m) {
                return None; // already in the snapshot
            }
            self.max_seq = Some(s);
        }
        self.loading = false;
        let mut delta = Delta::NONE;
        if ty == "acp_stop" {
            // The engine answers still-open prompts as cancelled when a turn ends
            // (in its history only; no live event says so).
            for p in self.events.iter_mut() {
                let open = p.get("resolved").is_none_or(Value::is_null);
                match p.get("type").and_then(Value::as_str) {
                    Some("acp_permission") if open => p["resolved"] = Value::from("__cancelled__"),
                    Some("acp_elicitation") if open => p["resolved"] = serde_json::json!({ "action": "cancel" }),
                    _ => {}
                }
            }
            delta = self.model.cancel_open_permissions();
        }
        delta = delta.then(&self.model.apply(&e));
        self.events.push(e);
        Some(delta)
    }

    /// The engine doesn't re-emit an answered permission; mark it locally.
    pub fn resolve_permission(&mut self, request_id: &str, option_id: Option<&str>) -> Delta {
        for e in self.events.iter_mut() {
            if e.get("type").and_then(Value::as_str) == Some("acp_permission")
                && e.get("requestId").and_then(Value::as_str) == Some(request_id)
            {
                e["resolved"] = Value::from(option_id.unwrap_or("__cancelled__"));
            }
        }
        self.model.resolve_permission(request_id, option_id)
    }

    /// Same for a question form (PERM-005): `response` is the
    /// `CreateElicitationResponse` sent to the engine.
    pub fn resolve_elicitation(&mut self, request_id: &str, response: &Value) -> Delta {
        for e in self.events.iter_mut() {
            if e.get("type").and_then(Value::as_str) == Some("acp_elicitation")
                && e.get("requestId").and_then(Value::as_str) == Some(request_id)
            {
                e["resolved"] = response.clone();
            }
        }
        self.model.resolve_elicitation(request_id, response)
    }

    /// The current items (borrowed; see [`SessionThread::items`] for a copy).
    pub fn thread_items(&self) -> &[ThreadItem] {
        &self.model.items
    }

    pub fn items(&self) -> Vec<ThreadItem> {
        self.model.items.clone()
    }

    pub fn is_working(&self) -> bool {
        matches!(self.claude_status.as_deref(), Some("working") | Some("waiting"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use studio_core::thread::build_thread;

    #[test]
    fn incremental_matches_rebuild() {
        let mut t = SessionThread::new();
        t.apply_snapshot(Snapshot::default());
        let evs = [
            json!({"type":"acp_user","seq":1,"blocks":[{"type":"text","text":"go"}]}),
            json!({"type":"acp_permission","seq":2,"requestId":"r1","request":{}}),
            json!({"type":"acp_update","seq":3,"update":{"sessionUpdate":"tool_call","toolCallId":"x","status":"in_progress"}}),
            json!({"type":"acp_status","claudeStatus":"working"}),
            json!({"type":"acp_stop","seq":4,"stopReason":"cancelled"}),
            json!({"type":"acp_update","seq":3,"update":{"sessionUpdate":"agent_message_chunk","content":{"text":"dup"}}}),
        ];
        let mut mirror: Vec<ThreadItem> = Vec::new();
        for e in evs {
            if let Some(d) = t.apply_event(e) {
                mirror.splice(d.removed.clone(), t.thread_items()[d.inserted_range()].iter().cloned());
            }
            assert_eq!(t.thread_items(), build_thread(&t.events).as_slice());
            assert_eq!(mirror, t.items());
        }
        assert_eq!(t.items().len(), 4);
        assert!(matches!(&t.items()[1], ThreadItem::Permission { resolved: Some(r), .. } if r == "__cancelled__"));
    }
}
