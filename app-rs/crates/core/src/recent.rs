//! Recently viewed sessions (port of `recent-sessions.ts`; fixture
//! `recent-sessions.json`; ROSTER-013, PREF-003). The app stamps a "last
//! viewed" time when a session's chat comes on screen and when it leaves; the
//! strip's Recent cards rank by it, never-viewed sessions fill by activity.

use crate::session::{session_activity, SessionMeta};
use std::collections::{BTreeMap, HashSet};

/// How many viewed times to keep (`LAST_VIEWED_KEEP`).
pub const LAST_VIEWED_KEEP: usize = 30;

/// `stampViewed`: stamp `sid` at `now`, keeping only the newest 30.
pub fn stamp_viewed(last_viewed: &mut BTreeMap<String, i64>, sid: &str, now: i64) {
    last_viewed.insert(sid.to_string(), now);
    if last_viewed.len() <= LAST_VIEWED_KEEP {
        return;
    }
    let mut ids: Vec<(String, i64)> = last_viewed.iter().map(|(k, v)| (k.clone(), *v)).collect();
    ids.sort_by_key(|x| std::cmp::Reverse(x.1));
    for (id, _) in ids.into_iter().skip(LAST_VIEWED_KEEP) {
        last_viewed.remove(&id);
    }
}

/// `sessionActivity(s) || 0`.
fn activity0(s: &SessionMeta) -> f64 {
    session_activity(s).filter(|v| !v.is_nan()).unwrap_or(0.0)
}

/// `pickRecent`: up to `limit` sessions, most recently viewed first, skipping
/// `exclude`; never-viewed ones after, by activity.
pub fn pick_recent<'a>(
    sessions: &'a [SessionMeta],
    last_viewed: &BTreeMap<String, i64>,
    exclude: &HashSet<String>,
    limit: usize,
) -> Vec<&'a SessionMeta> {
    let viewed_at = |s: &SessionMeta| last_viewed.get(&s.id).copied().filter(|t| *t != 0);
    let mut viewed: Vec<&SessionMeta> = Vec::new();
    let mut rest: Vec<&SessionMeta> = Vec::new();
    for s in sessions {
        if exclude.contains(&s.id) {
            continue;
        }
        if viewed_at(s).is_some() {
            viewed.push(s);
        } else {
            rest.push(s);
        }
    }
    viewed.sort_by_key(|s| std::cmp::Reverse(viewed_at(s)));
    rest.sort_by(|a, b| activity0(b).partial_cmp(&activity0(a)).unwrap_or(std::cmp::Ordering::Equal));
    viewed.into_iter().chain(rest).take(limit).collect()
}
