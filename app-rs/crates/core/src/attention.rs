//! The one definition of "Needs you" (port of `needs-you.ts`; fixture
//! `needs-you.json`; ROSTER-011, ROSTER-012, NAV-018). Shared by the roster,
//! the running strip, the roster toggle's badge and (later) the board and the
//! dock badge.
//!
//! A session needs you while it waits for an approval or a form (unless that
//! prompt was put off with "Later" on the board), when it finished a turn you
//! didn't watch (done, until you look at it), or when it exited (until you look
//! at it). An agent's task sessions only need you while waiting. The state is
//! per window and not persisted, like Electron's.

use crate::session::{lane_of, Lane, SessionMeta};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Per-window "has the user seen it" state (`Attention`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attention {
    /// Finished a turn while not watched → completion time (ms epoch).
    pub done: BTreeMap<String, i64>,
    /// Exited sessions looked at since they exited.
    pub seen_exited: BTreeMap<String, bool>,
    /// Waiting prompts put off with "Later" (dropped once the session stops waiting).
    pub snoozed: BTreeMap<String, bool>,
}

/// What is on screen: the session whose chat is in front, and whether the
/// window has focus. Only both together count as watching.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Viewing<'a> {
    pub sid: Option<&'a str>,
    pub focused: bool,
}

/// `isAgentTask`.
pub fn is_agent_task(s: &SessionMeta) -> bool {
    s.agent_task.as_deref().is_some_and(|t| !t.is_empty())
}

impl Attention {
    pub fn is_done(&self, sid: &str) -> bool {
        self.done.get(sid).is_some_and(|t| *t != 0)
    }

    /// `laneFor`.
    pub fn lane(&self, s: &SessionMeta) -> Lane {
        lane_of(s, self.is_done(&s.id), self.seen_exited.get(&s.id).copied().unwrap_or(false))
    }

    /// `isSnoozed`: a waiting prompt put off on the board.
    pub fn is_snoozed(&self, s: &SessionMeta) -> bool {
        self.snoozed.get(&s.id).copied().unwrap_or(false) && s.claude_status.as_deref() == Some("waiting")
    }

    /// `needsYou`.
    pub fn needs_you(&self, s: &SessionMeta) -> bool {
        self.lane(s) == Lane::Needs && !self.is_snoozed(s)
    }

    /// `needsYouList`: in list order.
    pub fn needs_you_list<'a>(&self, sessions: &'a [SessionMeta]) -> Vec<&'a SessionMeta> {
        sessions.iter().filter(|s| self.needs_you(s)).collect()
    }

    /// `snooze` ("Later" on the board).
    pub fn snooze(&mut self, sid: &str) {
        self.snoozed.insert(sid.to_string(), true);
    }

    /// `markViewed`: the user is looking at `sid`. True when something changed.
    pub fn mark_viewed(&mut self, sid: &str, sessions: &[SessionMeta]) -> bool {
        let mut changed = self.done.remove(sid).is_some();
        if sessions.iter().any(|s| s.id == sid && s.status == "exited") && !self.seen_exited.get(sid).copied().unwrap_or(false) {
            self.seen_exited.insert(sid.to_string(), true);
            changed = true;
        }
        changed
    }

    /// `applySessions`: fold a new session list in. `prev` is each session's
    /// claudeStatus from the previous list (absent = not seen yet).
    pub fn apply_sessions(&mut self, prev: &HashMap<String, Option<String>>, sessions: &[SessionMeta], viewing: Viewing, now: i64) -> bool {
        let before = self.clone();
        for s in sessions {
            let was = prev.get(&s.id).and_then(|v| v.as_deref());
            let watching = viewing.focused && viewing.sid == Some(s.id.as_str());
            let st = s.claude_status.as_deref();
            if was == Some("working") && st == Some("idle") {
                // Keep the first completion time if already marked.
                if !watching && !self.is_done(&s.id) {
                    self.done.insert(s.id.clone(), now);
                }
            } else if st == Some("working") && self.is_done(&s.id) {
                self.done.remove(&s.id);
            }
            if s.status != "exited" {
                self.seen_exited.remove(&s.id);
            }
            if st != Some("waiting") {
                self.snoozed.remove(&s.id);
            }
        }
        if let (true, Some(sid)) = (viewing.focused, viewing.sid) {
            self.mark_viewed(sid, sessions);
        }
        *self != before
    }

    /// `pruneAttention`: drop sessions that no longer exist.
    pub fn prune(&mut self, live: &HashSet<String>) -> bool {
        let before = (self.done.len(), self.seen_exited.len(), self.snoozed.len());
        self.done.retain(|k, _| live.contains(k));
        self.seen_exited.retain(|k, _| live.contains(k));
        self.snoozed.retain(|k, _| live.contains(k));
        before != (self.done.len(), self.seen_exited.len(), self.snoozed.len())
    }
}

/// The previous statuses `applySessions` needs, from a list.
pub fn statuses(sessions: &[SessionMeta]) -> HashMap<String, Option<String>> {
    sessions.iter().map(|s| (s.id.clone(), s.claude_status.clone())).collect()
}
