//! Reading bookmarks (CHAT-020). Port of `acp/bookmarks-store.ts` and of
//! `AcpThread.tsx`'s inline `bookmarkLabel`, `bookmarks` filter, `readingSpot`
//! and `jumpToPrevious`. Shared fixture: `bookmarks.json`.
//!
//! The store serialises to the same JSON value the Electron store persists
//! under `agent-studio.bookmarks` (`{"state":{"bySession":…},"version":1}`),
//! so the Phase 0 prefs import can read it unchanged (PLAN §2.4).

use crate::thread::ThreadItem;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Bookmark {
    pub item_id: String,
    /// Pixels from the top of the item to the top of the viewport.
    pub offset: i64,
    /// The start of the message (or what the row is), also used to notice that
    /// the id points at another message now.
    pub label: String,
    /// Epoch ms.
    pub created_at: i64,
}

/// Where the reader is: the item at the top of the viewport and how far into it.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Spot {
    pub item_id: String,
    pub offset: i64,
}

/// A laid-out row in viewport coordinates (y grows down).
#[derive(Clone, Debug, Deserialize)]
pub struct RowBounds {
    pub id: String,
    pub top: f64,
    pub bottom: f64,
}

fn clip(t: &str) -> String {
    let stripped: String = t.chars().filter(|c| !matches!(c, '#' | '>' | '*' | '_' | '`' | '~')).collect();
    let one = stripped.split_whitespace().collect::<Vec<_>>().join(" ");
    // JS counts UTF-16 units; labels are short prose, chars are close enough
    // (and identical for the BMP text the fixture holds).
    if one.chars().count() > 70 {
        format!("{}…", one.chars().take(69).collect::<String>())
    } else {
        one
    }
}

fn or(s: String, fallback: &str) -> String {
    if s.is_empty() {
        fallback.to_string()
    } else {
        s
    }
}

pub fn bookmark_label(item: &ThreadItem) -> String {
    match item {
        ThreadItem::User { text, .. } => or(clip(text), "Your message"),
        ThreadItem::Assistant { text, .. } => or(clip(text), "Claude"),
        ThreadItem::Thought { .. } => "Thinking".into(),
        ThreadItem::Tool { title, .. } => or(clip(title), "Tool call"),
        ThreadItem::Plan { .. } => "Plan".into(),
        ThreadItem::Permission { .. } => "Permission request".into(),
        ThreadItem::Elicitation { .. } => "Question".into(),
        ThreadItem::Notice { text, .. } => clip(text),
        ThreadItem::Interrupted { .. } => "Interrupted".into(),
        ThreadItem::Error { message, .. } => or(clip(message), "Error"),
    }
}

/// The stored bookmarks that still point at the message they were made on.
pub fn visible_bookmarks<'a>(stored: &'a [Bookmark], items: &[ThreadItem]) -> Vec<&'a Bookmark> {
    let order: HashMap<&str, usize> = items.iter().enumerate().map(|(i, it)| (it.id(), i)).collect();
    stored
        .iter()
        .filter(|b| {
            let Some(&i) = order.get(b.item_id.as_str()) else { return false };
            let label = bookmark_label(&items[i]);
            label == b.label || label.starts_with(b.label.strip_suffix('…').unwrap_or(&b.label))
        })
        .collect()
}

/// The first row whose bottom is more than 24 px below the viewport top.
pub fn reading_spot(rows: &[RowBounds], viewport_top: f64) -> Option<Spot> {
    rows.iter()
        .find(|r| r.bottom > viewport_top + 24.0)
        .map(|r| Spot { item_id: r.id.clone(), offset: (viewport_top - r.top).round().max(0.0) as i64 })
}

/// The nearest bookmark above the reading spot (4 px of slack within the
/// same item); past the first, wrap to the last.
pub fn previous_bookmark<'a>(bookmarks: &'a [Bookmark], item_ids: &[&str], spot: Option<&Spot>) -> Option<&'a Bookmark> {
    let order: HashMap<&str, usize> = item_ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let at = spot.and_then(|s| order.get(s.item_id.as_str()).copied());
    let above: Vec<&Bookmark> = bookmarks
        .iter()
        .filter(|b| {
            let Some(&i) = order.get(b.item_id.as_str()) else { return false };
            match (spot, at) {
                (Some(s), Some(at)) => i < at || (i == at && b.offset < s.offset - 4),
                // An unknown spot (or none) is "Infinity": everything is above.
                _ => true,
            }
        })
        .collect();
    above.last().copied().or_else(|| bookmarks.last())
}

/// Session id → bookmarks in thread order (`useBookmarksStore`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BookmarkStore {
    pub by_session: BTreeMap<String, Vec<Bookmark>>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Persisted {
    state: PersistedState,
    version: u32,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct PersistedState {
    #[serde(default)]
    by_session: BTreeMap<String, Vec<Bookmark>>,
}

impl BookmarkStore {
    pub fn get(&self, sid: &str) -> &[Bookmark] {
        self.by_session.get(sid).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Adds a bookmark or moves the existing one for that item; `order` gives
    /// each item id's thread position (the list stays in reading order).
    pub fn add(&mut self, sid: &str, b: Bookmark, order: &HashMap<String, usize>) {
        let list = self.by_session.entry(sid.to_string()).or_default();
        list.retain(|x| x.item_id != b.item_id);
        list.push(b);
        let pos = |id: &str| order.get(id).copied().unwrap_or(0);
        list.sort_by_key(|x| pos(&x.item_id)); // stable, like Array.sort
    }

    pub fn remove(&mut self, sid: &str, item_id: &str) {
        if let Some(list) = self.by_session.get_mut(sid) {
            list.retain(|x| x.item_id != item_id);
            if list.is_empty() {
                self.by_session.remove(sid);
            }
        }
    }

    /// Drops bookmarks of sessions that no longer exist (SESS-013).
    pub fn prune(&mut self, live: &HashSet<String>) {
        self.by_session.retain(|sid, _| live.contains(sid));
    }

    /// The persisted JSON (`agent-studio.bookmarks`).
    pub fn to_json(&self) -> String {
        serde_json::to_string(&Persisted { state: PersistedState { by_session: self.by_session.clone() }, version: 1 }).unwrap_or_default()
    }

    pub fn from_json(s: &str) -> Self {
        serde_json::from_str::<Persisted>(s).map(|p| BookmarkStore { by_session: p.state.by_session }).unwrap_or_default()
    }
}
