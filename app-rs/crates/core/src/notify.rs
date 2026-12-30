//! OS notifications, the dock badge and the prune gate (NOTIF-001…005,
//! SESS-014, ROSTER-014, PREF-004): the inline logic of Electron's `App.tsx`
//! (claudeStatus watcher, prune effect), `notify.ts` and `src/main/ipc.ts`
//! (outstanding notifications), checked against
//! `docs/rewrite/fixtures/notifications.json` (`tests/unit/notify.mjs`).
//!
//! Electron has no throttle: each qualifying transition sends one
//! notification, and nothing is sent while the window is focused (whichever
//! session is on screen). The "done" marker of needs-you is separate
//! (`attention`: on screen *and* focused counts as watching).

use crate::attention::Attention;
use crate::session::SessionMeta;
use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// What a notification is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// A turn finished (working → idle).
    Done,
    /// A permission prompt or form is waiting.
    Waiting,
    /// The session's Claude login is gone (PLAN D19; Rust app only).
    SignedOut,
}

/// One notification to send.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Note {
    pub sid: String,
    pub kind: Kind,
    pub title: String,
    pub body: String,
}

/// `notifySession`'s texts: the session name (or "Claude Code") and the body.
pub fn notification_text(name: &str, kind: Kind) -> (String, String) {
    let body = match kind {
        Kind::Done => "Finished responding.",
        Kind::Waiting => "Waiting for your input.",
        Kind::SignedOut => "Signed out of Claude — sign in to continue.",
    };
    let title = if name.is_empty() { "Claude Code" } else { name };
    (title.to_string(), body.to_string())
}

/// The claudeStatus watcher's memory: each session's status in the previous
/// list (`None` = the session had no status; absent = not seen yet — the two
/// count the same, as `prev.get()` returns undefined for both in JS).
#[derive(Clone, Debug, Default)]
pub struct Watcher {
    prev: HashMap<String, Option<String>>,
}

impl Watcher {
    /// Fold one session list in (`focused`: the window has focus). Returns the
    /// notifications to send, in list order; sessions gone from the list are
    /// forgotten.
    pub fn watch(&mut self, sessions: &[SessionMeta], focused: bool) -> Vec<Note> {
        let mut out = Vec::new();
        for s in sessions {
            let before = self.prev.get(&s.id).and_then(|v| v.as_deref());
            let now = s.claude_status.as_deref();
            let mut send = |kind| {
                let (title, body) = notification_text(&s.name, kind);
                out.push(Note { sid: s.id.clone(), kind, title, body });
            };
            if before == Some("working") && now == Some("idle") && !focused {
                send(Kind::Done);
            }
            if before.is_some() && before != Some("waiting") && now == Some("waiting") && !focused {
                send(Kind::Waiting);
            }
            self.prev.insert(s.id.clone(), s.claude_status.clone());
        }
        let live: HashSet<&str> = sessions.iter().map(|s| s.id.as_str()).collect();
        self.prev.retain(|k, _| live.contains(k.as_str()));
        out
    }
}

/// The notifications still on screen (ipc.ts's `activeNotifications`), by
/// tag, with the session each one opens.
#[derive(Clone, Debug, Default)]
pub struct Outstanding {
    active: Vec<(String, String)>,
    next: u64,
}

impl Outstanding {
    /// A new notification for `sid`: its tag (unique, so one never replaces
    /// another — Electron shows each).
    pub fn post(&mut self, sid: &str) -> String {
        self.next += 1;
        let tag = format!("agent-studio-{}-{sid}", self.next);
        self.active.push((tag.clone(), sid.to_string()));
        tag
    }

    /// The OS closed one.
    pub fn close(&mut self, tag: &str) {
        self.active.retain(|(t, _)| t != tag);
    }

    /// Dismiss them all (window focus, NOTIF-004): the tags to take down.
    pub fn dismiss_all(&mut self) -> Vec<String> {
        self.active.drain(..).map(|(t, _)| t).collect()
    }

    /// A click (NOTIF-003): every tag to take down and the session to open
    /// (None for a tag we don't know, e.g. from an earlier run).
    pub fn click(&mut self, tag: &str) -> (Vec<String>, Option<String>) {
        let sid = self.active.iter().find(|(t, _)| t == tag).map(|(_, s)| s.clone()).or_else(|| sid_of_tag(tag));
        (self.dismiss_all(), sid)
    }

    pub fn tags(&self) -> Vec<String> {
        self.active.iter().map(|(t, _)| t.clone()).collect()
    }
}

/// The session in a tag made by [`Outstanding::post`] (a click on a
/// notification from before a restart still opens its session).
pub fn sid_of_tag(tag: &str) -> Option<String> {
    let rest = tag.strip_prefix("agent-studio-")?;
    let (n, sid) = rest.split_once('-')?;
    (n.chars().all(|c| c.is_ascii_digit()) && !n.is_empty() && !sid.is_empty()).then(|| sid.to_string())
}

/// The badge (ROSTER-014 / NOTIF-005): sessions that need you, snoozed
/// prompts excluded. 0 clears it.
pub fn badge_count(sessions: &[SessionMeta], attention: &Attention) -> usize {
    attention.needs_you_list(sessions).len()
}

/// The dock label for a count (`app.setBadgeCount`): none for 0.
pub fn badge_label(count: usize) -> Option<String> {
    (count > 0).then(|| count.to_string())
}

/// The prune gate's inputs (App.tsx).
#[derive(Clone, Debug)]
pub struct PruneGate<'a> {
    /// The engine reported its sessions at least once.
    pub sessions_loaded: bool,
    /// Saved SSH hosts have finished reconnecting.
    pub saved_hosts_resolved: bool,
    /// Remembered remote hosts.
    pub remote_hosts: &'a [String],
    /// Transport status per host key (`ssh:<host>`).
    pub engine_status: &'a HashMap<String, String>,
}

/// PREF-004: may per-session state of gone sessions be dropped now?
pub fn may_prune(g: &PruneGate) -> bool {
    g.sessions_loaded
        && g.saved_hosts_resolved
        && g.remote_hosts.iter().all(|h| g.engine_status.get(&format!("ssh:{h}")).map(String::as_str) == Some("connected"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_carry_the_session() {
        let mut o = Outstanding::default();
        let t = o.post("abc-123");
        assert_eq!(sid_of_tag(&t).as_deref(), Some("abc-123"));
        assert_eq!(sid_of_tag("agent-studio-x-abc"), None);
        assert_eq!(sid_of_tag("other"), None);
        let (gone, sid) = o.click("agent-studio-99-old");
        assert_eq!(gone, vec![t]);
        assert_eq!(sid.as_deref(), Some("old"));
        assert_eq!(badge_label(0), None);
        assert_eq!(badge_label(12).as_deref(), Some("12"));
    }
}
