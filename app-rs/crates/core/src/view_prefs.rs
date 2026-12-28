//! View preferences (`view-prefs-store.ts`, persisted as
//! `agent-studio.view-prefs`: `{ state, version: 2 }`). P2-M1 uses the
//! roster's visibility and width (ROSTER-001, WIN-007, NAV-007) and the
//! last-viewed times (PREF-003); every other key (pins, tags, unread …) is kept
//! as read so later milestones and the Electron import see it unchanged.

use crate::recent::stamp_viewed;
use crate::roster::ROSTER_DEFAULT_WIDTH;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashSet};

pub const VERSION: u64 = 2;

#[derive(Clone, Debug, PartialEq)]
pub struct ViewPrefs {
    /// The roster down the right (`activeBarVisible`, default true).
    pub roster_visible: bool,
    /// Its width in px (`rosterWidth`, default 220).
    pub roster_width: f64,
    /// When each session's chat was last on screen (`lastViewed`, ms).
    pub last_viewed: BTreeMap<String, i64>,
    /// The other keys, as stored.
    pub other: Map<String, Value>,
}

impl Default for ViewPrefs {
    fn default() -> Self {
        ViewPrefs { roster_visible: true, roster_width: ROSTER_DEFAULT_WIDTH, last_viewed: BTreeMap::new(), other: Map::new() }
    }
}

impl ViewPrefs {
    /// Reads the persisted JSON; older versions migrate as in Electron (v<2
    /// drops the hide state). Anything unreadable → defaults.
    pub fn from_json(text: &str) -> ViewPrefs {
        let Ok(v) = serde_json::from_str::<Value>(text) else { return ViewPrefs::default() };
        let version = v.get("version").and_then(Value::as_u64).unwrap_or(0);
        let Some(mut state) = v.get("state").and_then(Value::as_object).cloned() else { return ViewPrefs::default() };
        if version < VERSION {
            for k in ["hiddenSessions", "hiddenProjects", "showHidden"] {
                state.remove(k);
            }
        }
        let mut p = ViewPrefs::default();
        if let Some(b) = state.remove("activeBarVisible").and_then(|v| v.as_bool()) {
            p.roster_visible = b;
        }
        if let Some(w) = state.remove("rosterWidth").and_then(|v| v.as_f64()).filter(|w| w.is_finite() && *w > 0.0) {
            p.roster_width = w;
        }
        if let Some(lv) = state.remove("lastViewed").and_then(|v| v.as_object().cloned()) {
            p.last_viewed =
                lv.into_iter().filter_map(|(k, v)| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)).map(|t| (k, t))).collect();
        }
        p.other = state;
        p
    }

    pub fn to_json(&self) -> String {
        let mut state = self.other.clone();
        state.insert("activeBarVisible".into(), json!(self.roster_visible));
        state.insert("rosterWidth".into(), json!(self.roster_width));
        state.insert("lastViewed".into(), json!(self.last_viewed));
        json!({ "state": state, "version": VERSION }).to_string()
    }

    /// `stampViewed` (PREF-003).
    pub fn stamp_viewed(&mut self, sid: &str, now: i64) {
        stamp_viewed(&mut self.last_viewed, sid, now);
    }

    /// The part of `pruneSessions` P2-M1 owns: last-viewed times of gone sessions.
    pub fn prune_sessions(&mut self, live: &HashSet<String>) -> bool {
        let n = self.last_viewed.len();
        self.last_viewed.retain(|k, _| live.contains(k));
        n != self.last_viewed.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_keeps_other_keys() {
        let text = r#"{"state":{"pinnedSessions":{"a":true},"activeBarVisible":false,"rosterWidth":260,"lastViewed":{"a":5}},"version":2}"#;
        let p = ViewPrefs::from_json(text);
        assert!(!p.roster_visible);
        assert_eq!(p.roster_width, 260.0);
        assert_eq!(p.last_viewed["a"], 5);
        assert_eq!(p.other["pinnedSessions"], json!({ "a": true }));
        assert_eq!(ViewPrefs::from_json(&p.to_json()), p);
    }

    #[test]
    fn v1_drops_hide_state_and_bad_input_gives_defaults() {
        let p = ViewPrefs::from_json(r#"{"state":{"hiddenSessions":{"a":true},"showHidden":true,"focusMode":false},"version":1}"#);
        assert!(p.other.get("hiddenSessions").is_none() && p.other.get("showHidden").is_none());
        assert_eq!(p.other["focusMode"], json!(false));
        assert_eq!(ViewPrefs::from_json("{"), ViewPrefs::default());
    }

    #[test]
    fn prune_and_stamp() {
        let mut p = ViewPrefs::default();
        p.stamp_viewed("a", 1);
        p.stamp_viewed("b", 2);
        assert!(p.prune_sessions(&["b".to_string()].into_iter().collect()));
        assert_eq!(p.last_viewed.keys().collect::<Vec<_>>(), vec!["b"]);
    }
}
