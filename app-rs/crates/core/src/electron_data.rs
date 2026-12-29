//! The Electron app's per-machine data, imported into the Rust app (PLAN §2.4,
//! D10; format in docs/rewrite/ELECTRON-DATA.md; CHAR-007's import, PREF-005).
//!
//! Two sources give the same thing — each localStorage key's raw string:
//! 1. `electron-export.json`, written by the Electron app itself
//!    ([`parse_export`]; fixture `electron-export.json`);
//! 2. Chromium's localStorage LevelDB, read by `host::electron_data` from a
//!    temp copy; this module decodes its keys and values ([`decode_key`],
//!    [`decode_value`], [`collect_entries`]).
//!
//! [`merge`] then folds those values into the Rust app's own stores. It never
//! loses Rust-side data: characters are matched by id (Electron's version
//! wins), assignments, bookmarks, pins and unread are unioned, ticket patterns
//! and captures merged ([`CaptureStore::merge_from`]). Tags are ignored: they
//! are not in the rewrite (PLAN D21).

use crate::bookmarks::BookmarkStore;
use crate::characters::CharacterStore;
use crate::composer::{RecentCommands, RECENT_COMMANDS_MAX};
use crate::links::CaptureStore;
use crate::view_prefs::ViewPrefs;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

pub const EXPORT_FORMAT: &str = "agent-studio.electron-export";
pub const EXPORT_VERSION: u64 = 1;
pub const EXPORT_FILE: &str = "electron-export.json";

pub const KEY_THEME: &str = "studio.colorTheme";
pub const KEY_VIEW_PREFS: &str = "agent-studio.view-prefs";
pub const KEY_CHARACTERS: &str = "agent-studio.characters";
pub const KEY_CAPTURES: &str = "agent-studio.captures";
pub const KEY_RECENT: &str = "agent-studio.recent-commands";
pub const KEY_BOOKMARKS: &str = "agent-studio.bookmarks";

/// The keys the import reads (`EXPORT_KEYS`, PREF-005, without
/// `agent-studio.tags`: tags are not in the rewrite, PLAN D21).
pub const KEYS: [&str; 6] = [KEY_THEME, KEY_VIEW_PREFS, KEY_CHARACTERS, KEY_CAPTURES, KEY_RECENT, KEY_BOOKMARKS];

/// The keys the Electron app writes into its export (`EXPORT_KEYS`), tags included.
pub const EXPORT_KEYS: [&str; 7] =
    [KEY_THEME, KEY_VIEW_PREFS, "agent-studio.tags", KEY_CHARACTERS, KEY_CAPTURES, KEY_RECENT, KEY_BOOKMARKS];

/// The origin a packaged Electron app's localStorage lives under.
pub const ORIGIN: &str = "file://";

/// Where the values came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SourceKind {
    Export,
    LevelDb,
}

impl SourceKind {
    pub fn label(self) -> &'static str {
        match self {
            SourceKind::Export => "electron-export.json",
            SourceKind::LevelDb => "Local Storage (LevelDB)",
        }
    }
}

/// One read of the Electron data: key → raw string (absent = unset).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Values {
    pub map: BTreeMap<String, String>,
    /// From the export: when it was written and by which version.
    pub exported_at: Option<String>,
    pub app_version: Option<String>,
}

impl Values {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.map.get(key).map(String::as_str)
    }

    /// Changes whenever a value does (FNV-1a over the sorted pairs, hex).
    pub fn fingerprint(&self) -> String {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut eat = |b: &[u8]| {
            for x in b {
                h = (h ^ u64::from(*x)).wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        for (k, v) in &self.map {
            eat(k.as_bytes());
            eat(&[0]);
            eat(v.as_bytes());
            eat(&[1]);
        }
        format!("{h:016x}")
    }
}

/// Reads `electron-export.json`. Errors name what's wrong (shown in the log).
/// A newer version is still read for the keys this app knows.
pub fn parse_export(text: &str) -> Result<Values, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    if v.get("format").and_then(Value::as_str) != Some(EXPORT_FORMAT) {
        return Err(format!("not an {EXPORT_FORMAT} file"));
    }
    if v.get("version").and_then(Value::as_u64).is_none_or(|n| n < 1) {
        return Err("no version".into());
    }
    let ls = v.get("localStorage").and_then(Value::as_object).ok_or("no localStorage")?;
    let map = KEYS.iter().filter_map(|k| ls.get(*k).and_then(Value::as_str).map(|s| (k.to_string(), s.to_string()))).collect();
    Ok(Values {
        map,
        exported_at: v.get("exportedAt").and_then(Value::as_str).map(str::to_string),
        app_version: v.get("appVersion").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string),
    })
}

/// Decodes a Chromium "string with format byte": 0x00 + UTF-16LE, 0x01 + Latin-1.
fn decode_formatted(b: &[u8]) -> Option<String> {
    match b.split_first()? {
        (0, rest) if rest.len() % 2 == 0 => {
            let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            String::from_utf16(&units).ok()
        }
        (1, rest) => Some(rest.iter().map(|&c| char::from(c)).collect()),
        _ => None,
    }
}

/// A localStorage LevelDB key `"_" + origin + "\0" + <format byte> + key` →
/// `(origin, key)`. Other entries (`VERSION`, `META:…`, `METAACCESS:…`) → None.
pub fn decode_key(raw: &[u8]) -> Option<(String, String)> {
    let rest = raw.strip_prefix(b"_")?;
    let nul = rest.iter().position(|&b| b == 0)?;
    let origin = std::str::from_utf8(&rest[..nul]).ok()?.to_string();
    Some((origin, decode_formatted(&rest[nul + 1..])?))
}

/// A localStorage LevelDB value (`<format byte> + bytes`).
pub fn decode_value(raw: &[u8]) -> Option<String> {
    decode_formatted(raw)
}

/// The exported keys of `origin` among LevelDB entries (key, value bytes).
pub fn collect_entries<'a>(entries: impl IntoIterator<Item = (&'a [u8], &'a [u8])>, origin: &str) -> Values {
    let mut map = BTreeMap::new();
    for (k, v) in entries {
        let Some((o, key)) = decode_key(k) else { continue };
        if o != origin || !KEYS.contains(&key.as_str()) {
            continue;
        }
        if let Some(val) = decode_value(v) {
            map.insert(key, val);
        }
    }
    Values { map, exported_at: None, app_version: None }
}

/// The Rust app's stores the import writes into.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RustData {
    pub characters: CharacterStore,
    pub prefs: ViewPrefs,
    /// The Rust app had no view prefs yet (the roster's layout comes from Electron then).
    pub fresh_prefs: bool,
    pub bookmarks: BookmarkStore,
    pub recent: RecentCommands,
    /// Ticket patterns and captures (TAG-005 / TAG-006).
    pub captures: CaptureStore,
    /// The theme id (P2-M6).
    pub theme: Option<String>,
}

/// What an import changed (the UI and the log say it).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub characters_added: usize,
    pub characters_updated: usize,
    pub assignments: usize,
    pub bookmarks: usize,
    pub prefs: bool,
    pub recent: bool,
    pub captures: bool,
    pub theme: bool,
}

impl Report {
    pub fn changed(&self) -> bool {
        *self != Report::default()
    }

    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.characters_added + self.characters_updated > 0 {
            parts.push(format!("{} character(s) ({} new)", self.characters_added + self.characters_updated, self.characters_added));
        }
        if self.assignments > 0 {
            parts.push(format!("{} assignment(s)", self.assignments));
        }
        if self.bookmarks > 0 {
            parts.push(format!("{} bookmark(s)", self.bookmarks));
        }
        for (on, what) in [(self.prefs, "view prefs"), (self.recent, "recent commands"), (self.captures, "captures"), (self.theme, "theme")]
        {
            if on {
                parts.push(what.to_string());
            }
        }
        if parts.is_empty() {
            "nothing new".into()
        } else {
            parts.join(", ")
        }
    }
}

/// The parsed stores of one read ([`Values`] through the TS stores' own
/// migrations; a missing or unreadable key → None).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Imported {
    pub characters: Option<CharacterStore>,
    pub prefs: Option<ViewPrefs>,
    pub bookmarks: Option<BookmarkStore>,
    pub recent: Option<RecentCommands>,
    pub captures: Option<CaptureStore>,
    pub theme: Option<String>,
}

pub fn read_values(v: &Values) -> Imported {
    let json = |k: &str| v.get(k).and_then(|s| serde_json::from_str::<Value>(s).ok());
    Imported {
        characters: json(KEY_CHARACTERS).map(|j| CharacterStore::from_value(&j)),
        prefs: v.get(KEY_VIEW_PREFS).filter(|s| serde_json::from_str::<Value>(s).is_ok()).map(ViewPrefs::from_json),
        bookmarks: v.get(KEY_BOOKMARKS).map(BookmarkStore::from_json),
        recent: json(KEY_RECENT).and_then(|j| {
            let list = j.pointer("/state/recent")?.as_array()?;
            Some(RecentCommands { recent: list.iter().filter_map(|x| x.as_str().map(str::to_string)).collect() })
        }),
        captures: v.get(KEY_CAPTURES).map(CaptureStore::from_json),
        theme: v.get(KEY_THEME).map(str::to_string),
    }
}

/// Folds an Electron read into the Rust stores:
/// - characters: Electron's replace the same id, new ones are appended (in
///   Electron's order); characters made in the Rust app stay. Assignments:
///   Electron's for its sessions, the Rust app's for the rest.
/// - view prefs: pins, pin metadata and unread flags are unioned (Electron's
///   join the Rust app's); the other keys are Electron's (its `sessionTag`
///   is dropped on load, D21); last-viewed times take the later of the
///   two; roster visibility and width only when the Rust app had none.
/// - bookmarks: per session, the Rust app's plus Electron's for other items.
/// - recent commands: the Rust app's first, then Electron's others (max 12).
/// - ticket patterns and captures: [`CaptureStore::merge_from`] (P2-M7).
/// - tags: ignored (PLAN D21).
/// - theme: Electron's only while the Rust app has none (P2-M6).
pub fn merge(rust: &mut RustData, src: &Imported) -> Report {
    let mut r = Report::default();
    if let Some(c) = &src.characters {
        for ch in &c.characters {
            match rust.characters.characters.iter_mut().find(|x| x.id == ch.id) {
                Some(x) if x != ch => {
                    *x = ch.clone();
                    r.characters_updated += 1;
                }
                Some(_) => {}
                None => {
                    rust.characters.characters.push(ch.clone());
                    r.characters_added += 1;
                }
            }
        }
        for (sid, cid) in &c.assignments {
            if rust.characters.assignments.get(sid) != Some(cid) {
                rust.characters.assignments.insert(sid.clone(), cid.clone());
                r.assignments += 1;
            }
        }
    }
    if let Some(p) = &src.prefs {
        let before = rust.prefs.clone();
        for (k, v) in &p.other {
            // Pins, their metadata and unread flags (edited in the Rust app
            // since P2-M4) are unioned: Electron's entries join the Rust app's.
            let union = [crate::view_prefs::PINNED, crate::view_prefs::PINNED_META, crate::view_prefs::UNREAD].contains(&k.as_str());
            match (union, rust.prefs.other.get_mut(k), v) {
                (true, Some(serde_json::Value::Object(mine)), serde_json::Value::Object(theirs)) => {
                    for (id, x) in theirs {
                        mine.insert(id.clone(), x.clone());
                    }
                }
                _ => {
                    rust.prefs.other.insert(k.clone(), v.clone());
                }
            }
        }
        for (sid, t) in &p.last_viewed {
            let e = rust.prefs.last_viewed.entry(sid.clone()).or_insert(*t);
            *e = (*e).max(*t);
        }
        if rust.fresh_prefs {
            rust.prefs.roster_visible = p.roster_visible;
            rust.prefs.roster_width = p.roster_width;
            rust.fresh_prefs = false;
        }
        r.prefs = rust.prefs != before;
    }
    if let Some(b) = &src.bookmarks {
        for (sid, list) in &b.by_session {
            let mine = rust.bookmarks.by_session.entry(sid.clone()).or_default();
            for bm in list {
                if !mine.iter().any(|x| x.item_id == bm.item_id) {
                    mine.push(bm.clone());
                    r.bookmarks += 1;
                }
            }
        }
        rust.bookmarks.by_session.retain(|_, l| !l.is_empty());
    }
    if let Some(rc) = &src.recent {
        let mut list = rust.recent.recent.clone();
        for n in &rc.recent {
            if !list.contains(n) {
                list.push(n.clone());
            }
        }
        list.truncate(RECENT_COMMANDS_MAX);
        if list != rust.recent.recent {
            rust.recent.recent = list;
            r.recent = true;
        }
    }
    if let Some(c) = &src.captures {
        r.captures = rust.captures.merge_from(c);
    }
    // THEME-002 (P2-M6): Electron's choice only while the Rust app has none of
    // its own — a theme picked here must survive the next import, which any
    // other Electron change (a pin, a draft …) triggers.
    if src.theme.is_some() && rust.theme.is_none() {
        rust.theme = src.theme.clone();
        r.theme = true;
    }
    r
}

/// What the Rust app remembers about its last import (`electron-import.json`).
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportState {
    pub source: Option<SourceKind>,
    /// The folder or file read.
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub fingerprint: String,
    /// When the Rust app imported it (ms).
    #[serde(default)]
    pub imported_at: u64,
    #[serde(default)]
    pub exported_at: Option<String>,
    #[serde(default)]
    pub app_version: Option<String>,
    #[serde(default)]
    pub summary: String,
}

/// Where the data came from, for the UI ("Imported from Agent Studio
/// (Electron) 0.6.6 · electron-export.json · 5m ago").
pub fn source_line(st: &ImportState, now_ms: u64) -> Option<String> {
    let src = st.source?;
    let ver = st.app_version.as_deref().map(|v| format!(" {v}")).unwrap_or_default();
    let ago = crate::session::rel_time(Some(st.imported_at as f64), now_ms as f64);
    let ago = if ago == "now" { "just now".to_string() } else { format!("{ago} ago") };
    Some(format!("Imported from Agent Studio (Electron){ver} · {} · {ago}", src.label()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_values_decode() {
        let mut k = b"_file://\x00\x01agent-studio.tags".to_vec();
        assert_eq!(decode_key(&k), Some(("file://".into(), "agent-studio.tags".into())));
        k = b"_file://\x00\x00".to_vec();
        k.extend("é⌘".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(decode_key(&k).unwrap().1, "é⌘");
        assert_eq!(decode_key(b"VERSION"), None);
        assert_eq!(decode_key(b"META:file://"), None);
        assert_eq!(decode_value(b"\x01caf\xe9").as_deref(), Some("café"));
        assert_eq!(decode_value(b"\x00\x41"), None); // odd UTF-16
        assert_eq!(decode_value(b"\x02x"), None);
        assert_eq!(decode_value(b""), None);
    }

    #[test]
    fn export_errors() {
        assert!(parse_export("{").is_err());
        assert!(parse_export(r#"{"format":"x","version":1,"localStorage":{}}"#).is_err());
        assert!(parse_export(r#"{"format":"agent-studio.electron-export","localStorage":{}}"#).is_err());
        let v = parse_export(r#"{"format":"agent-studio.electron-export","version":2,"localStorage":{"agent-studio.captures":"t","x":"y","studio.colorTheme":null}}"#).unwrap();
        assert_eq!(v.map.len(), 1);
    }

    /// P2-M4: pins, pin metadata and unread are unioned; other keys are
    /// Electron's; D21: sessionTag dropped.
    #[test]
    fn merge_unions_pins_and_unread() {
        let mut rust = RustData {
            prefs: ViewPrefs::from_json(
                r#"{"state":{"pinnedSessions":{"r":true},"pinnedMeta":{"r":{"name":"Rust – ⌘","cwd":"/r","host":null}},"unreadSessions":{"r":true},"sessionTag":{"r":"bug"}},"version":2}"#,
            ),
            ..Default::default()
        };
        let src = Imported {
            prefs: Some(ViewPrefs::from_json(
                r#"{"state":{"pinnedSessions":{"e":true},"pinnedMeta":{"e":{"name":"Electron","cwd":"/e","host":"me@vm1"}},"unreadSessions":{"e":true},"sessionTag":{"e":"feature"}},"version":2}"#,
            )),
            ..Default::default()
        };
        assert!(merge(&mut rust, &src).prefs);
        assert_eq!(rust.prefs.pinned().keys().collect::<Vec<_>>(), ["e", "r"]);
        assert_eq!(rust.prefs.pinned_meta().keys().collect::<Vec<_>>(), ["e", "r"]);
        assert_eq!(rust.prefs.unread().keys().collect::<Vec<_>>(), ["e", "r"]);
        assert!(!rust.prefs.other.contains_key("sessionTag"));
    }

    #[test]
    fn fingerprint_follows_values() {
        let mut a = Values::default();
        a.map.insert("k".into(), "1".into());
        let f1 = a.fingerprint();
        a.exported_at = Some("later".into());
        assert_eq!(a.fingerprint(), f1);
        a.map.insert("k".into(), "2".into());
        assert_ne!(a.fingerprint(), f1);
    }
}
