//! Client-side state of one attached session (ENGINE-PROTOCOL.md §5.1):
//! subscribe first, buffer live events until the snapshot arrives, then apply
//! only live events with `seq` above the snapshot's highest (plus seq-less ones).
//! Pure: no I/O, so it is unit-tested and shared by tests and the UI.

use crate::api::Snapshot;
use crate::thread::{build_thread, ThreadItem};
use serde_json::Value;

#[derive(Default, Debug)]
pub struct SessionThread {
    /// Thread-relevant events in order (stored history + live).
    pub events: Vec<Value>,
    pub max_seq: Option<i64>,
    pub claude_status: Option<String>,
    pub loading: bool,
    pub has_snapshot: bool,
    pending: Vec<Value>,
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

    pub fn apply_snapshot(&mut self, snap: Snapshot) {
        let base = snap.seq_base.unwrap_or(0);
        self.events = snap.events.into_iter().filter(|e| seq_of(e).is_none_or(|s| s >= base)).collect();
        self.max_seq = self.events.iter().filter_map(seq_of).max();
        self.claude_status = snap.claude_status;
        self.loading = snap.loading.unwrap_or(false);
        self.has_snapshot = true;
        for e in std::mem::take(&mut self.pending) {
            self.apply_live(e);
        }
    }

    /// Returns true if the thread items may have changed.
    pub fn apply_live(&mut self, e: Value) -> bool {
        if !self.has_snapshot {
            self.pending.push(e);
            return false;
        }
        let ty = e.get("type").and_then(Value::as_str).unwrap_or("").to_string();
        match ty.as_str() {
            "acp_status" => {
                self.claude_status = e.get("claudeStatus").and_then(Value::as_str).map(str::to_string);
                return false;
            }
            "acp_reset" => {
                self.events.clear();
                self.max_seq = None;
                self.loading = false;
                return true;
            }
            _ => {}
        }
        if !is_thread_event(&ty) {
            return false;
        }
        if let Some(s) = seq_of(&e) {
            if self.max_seq.is_some_and(|m| s <= m) {
                return false; // already in the snapshot
            }
            self.max_seq = Some(s);
        }
        self.loading = false;
        if ty == "acp_stop" {
            // The engine answers still-open prompts as cancelled when a turn ends
            // (in its history only; no live event says so).
            for p in self.events.iter_mut() {
                let open = matches!(p.get("type").and_then(Value::as_str), Some("acp_permission"))
                    && p.get("resolved").is_none_or(Value::is_null);
                if open {
                    p["resolved"] = Value::from("__cancelled__");
                }
            }
        }
        self.events.push(e);
        true
    }

    /// The engine doesn't re-emit an answered permission; mark it locally.
    pub fn resolve_permission(&mut self, request_id: &str, option_id: Option<&str>) {
        for e in self.events.iter_mut() {
            if e.get("type").and_then(Value::as_str) == Some("acp_permission")
                && e.get("requestId").and_then(Value::as_str) == Some(request_id)
            {
                e["resolved"] = Value::from(option_id.unwrap_or("__cancelled__"));
            }
        }
    }

    pub fn items(&self) -> Vec<ThreadItem> {
        build_thread(&self.events)
    }

    pub fn is_working(&self) -> bool {
        matches!(self.claude_status.as_deref(), Some("working") | Some("waiting"))
    }
}
