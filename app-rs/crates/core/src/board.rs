//! The sessions board (BOARD-001…013): host columns with their summary, card
//! ordering and texts, idle collapse, filters and search, the pinned strip
//! with offline pins, and the activity bar's board button. Port of the inline
//! logic of `SessionsBoard.tsx` (+ `ActivityBar.tsx`, App.tsx's
//! `rememberPinned` effect), transcribed in `tests/unit/board.mjs`; shared
//! fixture `board.json`.

use crate::attention::{is_agent_task, Attention};
use crate::characters::{display_title, CharacterStore};
use crate::session::{host_label, project_label, rel_time, schedule_label, session_activity, Lane, SessionMeta};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

pub const CARD_CAP: usize = 5;
pub const MIN_IDLE: usize = 3;
/// Pinned tile geometry (px): tile, "+N more" tile, gap.
pub const PIN_W: f64 = 212.0;
pub const PIN_MORE_W: f64 = 98.0;
pub const PIN_GAP: f64 = 8.0;

/// A PR / ticket captured from a session's links (`capture-store.ts`; the
/// badges themselves come with P2-M7, the board searches them already).
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capture {
    #[serde(default)]
    pub pattern_id: String,
    #[serde(default)]
    pub kind: String,
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub url: String,
}

/// A tag definition (`tags-store.ts`; only its name matters to the board).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct TagDef {
    pub id: String,
    #[serde(default)]
    pub name: String,
}

/// The cached metadata of a pinned session (`PinnedMeta`, PREF-002).
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct PinnedMeta {
    pub name: String,
    pub cwd: String,
    #[serde(default)]
    pub host: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Filter {
    #[default]
    All,
    Active,
    Needs,
}

/// Everything the board is drawn from.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardInput {
    pub sessions: Vec<SessionMeta>,
    pub attention: Attention,
    /// Set by the caller (the store has its own JSON shape).
    #[serde(skip)]
    pub chars: CharacterStore,
    #[serde(default)]
    pub pinned: BTreeMap<String, bool>,
    #[serde(default)]
    pub pinned_meta: BTreeMap<String, PinnedMeta>,
    #[serde(default)]
    pub unread: BTreeMap<String, bool>,
    /// Connected / remembered SSH hosts (`user@host`).
    #[serde(default)]
    pub remote_hosts: Vec<String>,
    /// Transport health per host key (`ssh:<host>`): `connected` | `reconnecting` | `lost`.
    #[serde(default)]
    pub engine_status: HashMap<String, String>,
    #[serde(default)]
    pub filter: Filter,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub captures: HashMap<String, Vec<Capture>>,
    #[serde(default)]
    pub tags: Vec<TagDef>,
    #[serde(default)]
    pub session_tag: HashMap<String, String>,
    #[serde(default)]
    pub current: Option<String>,
    /// The session action running per session ("restarting", …).
    #[serde(default)]
    pub busy: HashMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Status {
    /// `needs` | `snoozed` | `running` | `done` | `scheduled` | `idle` | `busy`.
    pub cls: &'static str,
    pub text: String,
}

fn st(cls: &'static str, text: &str) -> Status {
    Status { cls, text: text.to_string() }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardView {
    pub id: String,
    pub lane: Lane,
    pub snoozed: bool,
    pub pinned: bool,
    pub unread: bool,
    /// Waiting and not snoozed: Review / Later (BOARD-007).
    pub asking: bool,
    pub current: bool,
    pub suspended: bool,
    /// The title, agent-name prefix stripped.
    pub title: String,
    /// The full session name.
    pub tooltip: String,
    /// The character chip ("" = none).
    pub chip: String,
    pub controller: bool,
    /// The alarm icon's tooltip.
    pub schedule: Option<String>,
    pub project: String,
    pub cwd: String,
    pub tag: Option<String>,
    pub captures: Vec<String>,
    pub status: Option<Status>,
    pub time: String,
    /// "idle · 5m" / "suspended · 2h" when there is no status line.
    pub idle_text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PinView {
    pub id: String,
    pub lane: Lane,
    pub asking: bool,
    pub current: bool,
    pub tooltip: String,
    pub char_name: String,
    pub char_role: String,
    /// Electron shows the title only next to a character name (None otherwise).
    pub title: Option<String>,
    pub controller: bool,
    pub host: String,
    pub status: Status,
    pub time: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfflinePin {
    pub id: String,
    pub name: String,
    pub host: String,
    pub host_label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum HostMenuItem {
    Separator {
        separator: bool,
    },
    Item {
        label: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        enabled: Option<bool>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Footer {
    /// `new` ("+ New session on …") | `reconnect` ("Reconnect host").
    pub kind: &'static str,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Column {
    pub host: Option<String>,
    pub label: String,
    pub tooltip: String,
    /// `connected` | `reconnecting` | `offline`.
    pub state: &'static str,
    pub dot_title: &'static str,
    pub total: usize,
    pub summary: String,
    pub empty_text: Option<&'static str>,
    pub footer: Footer,
    pub menu: Vec<HostMenuItem>,
    pub cards: Vec<CardView>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardModel {
    pub searching: bool,
    pub columns: Vec<Column>,
    pub pins: Vec<PinView>,
    pub offline_pins: Vec<OfflinePin>,
    /// Every pinned session that is live or cached on a known host.
    pub pin_total: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Counts {
    pub needs: usize,
    pub running: usize,
    pub scheduled: usize,
    pub idle: usize,
}

impl Counts {
    fn add(&mut self, l: Lane) {
        match l {
            Lane::Needs => self.needs += 1,
            Lane::Running => self.running += 1,
            Lane::Scheduled => self.scheduled += 1,
            Lane::Idle => self.idle += 1,
        }
    }

    fn total(&self) -> usize {
        self.needs + self.running + self.scheduled + self.idle
    }
}

/// `countsLabel`: "1 running · 1 needs you · 5 idle"; "no sessions".
pub fn counts_label(c: &Counts) -> String {
    let mut parts = Vec::new();
    for (n, w) in [(c.running, "running"), (c.needs, "needs you"), (c.scheduled, "scheduled"), (c.idle, "idle")] {
        if n > 0 {
            parts.push(format!("{n} {w}"));
        }
    }
    if parts.is_empty() {
        "no sessions".into()
    } else {
        parts.join(" · ")
    }
}

#[derive(Clone, Copy)]
struct Card<'a> {
    s: &'a SessionMeta,
    lane: Lane,
    done: bool,
    done_at: Option<i64>,
    snoozed: bool,
    pinned: bool,
}

fn scheduled(s: &SessionMeta) -> bool {
    s.schedule.as_ref().is_some_and(|v| !v.is_null())
}

/// `cardStatus` (BOARD-006).
fn card_status(c: &Card) -> Option<Status> {
    let s = c.s;
    if s.status == "exited" {
        return Some(if is_agent_task(s) { st("idle", "Exited") } else { st("needs", "Exited — needs a restart") });
    }
    match s.claude_status.as_deref() {
        Some("waiting") => {
            return Some(if c.snoozed { st("snoozed", "Waiting — snoozed") } else { st("needs", "Waiting for your approval") })
        }
        Some("working") => return Some(st("running", "Running · turn in progress")),
        _ => {}
    }
    if c.done {
        return Some(st("done", "Done · not yet viewed"));
    }
    scheduled(s).then(|| st("scheduled", "Scheduled"))
}

/// `pinStatus`: the tile's one word.
fn pin_status(c: &Card) -> Status {
    let s = c.s;
    if s.status == "exited" {
        return st(if is_agent_task(s) { "idle" } else { "needs" }, "Exited");
    }
    match s.claude_status.as_deref() {
        Some("waiting") => return if c.snoozed { st("snoozed", "Snoozed") } else { st("needs", "Needs you") },
        Some("working") => return st("running", "Running"),
        _ => {}
    }
    if c.done {
        return st("done", "Done");
    }
    if scheduled(s) {
        return st("scheduled", "Scheduled");
    }
    st("idle", if s.status == "suspended" { "Suspended" } else { "Idle" })
}

fn lane_rank(l: Lane) -> u8 {
    match l {
        Lane::Needs => 0,
        Lane::Running => 1,
        Lane::Scheduled => 2,
        Lane::Idle => 3,
    }
}

/// `byUrgency`: lane, snoozed below asking, newest activity first.
fn by_urgency(a: &Card, b: &Card) -> Ordering {
    lane_rank(a.lane).cmp(&lane_rank(b.lane)).then(a.snoozed.cmp(&b.snoozed)).then_with(|| {
        match (session_activity(a.s), session_activity(b.s)) {
            (Some(x), Some(y)) => y.partial_cmp(&x).unwrap_or(Ordering::Equal),
            // JS compares NaN as "equal" (the sort keeps their order).
            _ => Ordering::Equal,
        }
    })
}

fn card_time(c: &Card, now: f64) -> String {
    let t = match (c.done, c.done_at) {
        (true, Some(d)) if d != 0 => Some(d as f64),
        _ => session_activity(c.s),
    };
    rel_time(t, now)
}

fn card_view(c: &Card, input: &BoardInput, now: f64) -> CardView {
    let s = c.s;
    let character = input.chars.session_character(&s.id);
    let shown = display_title(&character.name, &s.name);
    let status = match input.busy.get(&s.id) {
        Some(b) => Some(Status { cls: "busy", text: format!("{b}…") }),
        None => card_status(c),
    };
    let time = card_time(c, now);
    let idle_text = status.is_none().then(|| {
        let w = if s.status == "suspended" { "suspended" } else { "idle" };
        if time.is_empty() {
            w.to_string()
        } else {
            format!("{w} · {time}")
        }
    });
    CardView {
        id: s.id.clone(),
        lane: c.lane,
        snoozed: c.snoozed,
        pinned: c.pinned,
        unread: input.unread.get(&s.id).copied().unwrap_or(false),
        asking: s.claude_status.as_deref() == Some("waiting") && !c.snoozed,
        current: input.current.as_deref() == Some(s.id.as_str()),
        suspended: s.status == "suspended",
        title: shown.title,
        tooltip: s.name.clone(),
        chip: shown.name,
        controller: s.controller == Some(true),
        schedule: s.schedule.as_ref().filter(|v| !v.is_null()).map(|v| schedule_label(v, now)),
        project: project_label(&s.cwd),
        cwd: s.cwd.clone(),
        tag: input.session_tag.get(&s.id).cloned(),
        captures: input.captures.get(&s.id).map(|l| l.iter().map(|c| c.label.clone()).collect()).unwrap_or_default(),
        status,
        time,
        idle_text,
    }
}

fn pin_view(c: &Card, input: &BoardInput, now: f64) -> PinView {
    let s = c.s;
    let character = input.chars.session_character(&s.id);
    let shown = display_title(&character.name, &s.name);
    let name = character.name.trim().to_string();
    PinView {
        id: s.id.clone(),
        lane: c.lane,
        asking: s.claude_status.as_deref() == Some("waiting") && !c.snoozed,
        current: input.current.as_deref() == Some(s.id.as_str()),
        tooltip: s.name.clone(),
        char_role: if name.is_empty() { String::new() } else { character.role.trim().to_string() },
        char_name: name,
        title: (!shown.name.is_empty()).then_some(shown.title),
        controller: s.controller == Some(true),
        host: host_label(s.host.as_deref()),
        status: pin_status(c),
        time: card_time(c, now),
    }
}

/// JS `String.prototype.toLowerCase().includes` (Unicode lower-casing).
fn has(text: &str, q: &str) -> bool {
    text.to_lowercase().contains(q)
}

/// The board: columns (this machine, then remote hosts by label), the pinned
/// strip (live pins in urgency order, then offline pins) and the pin total.
pub fn board_model(input: &BoardInput, now: f64) -> BoardModel {
    let q = input.query.trim().to_lowercase();
    let searching = !q.is_empty();
    let tag_name =
        |sid: &str| input.session_tag.get(sid).and_then(|t| input.tags.iter().find(|d| &d.id == t)).map(|d| d.name.trim().to_lowercase());
    let matches = |s: &SessionMeta| {
        !searching
            || [s.name.as_str(), s.cwd.as_str(), &host_label(s.host.as_deref())].iter().any(|t| has(t, &q))
            || input.captures.get(&s.id).is_some_and(|l| l.iter().any(|c| has(&c.id, &q) || has(&c.label, &q)))
            || tag_name(&s.id).is_some_and(|n| n.contains(&q))
    };
    let passes = |c: &Card| match input.filter {
        Filter::All => true,
        Filter::Needs => c.lane == Lane::Needs && !c.snoozed,
        Filter::Active => c.lane != Lane::Idle,
    };
    let mut hosts: Vec<Option<String>> = vec![None];
    let mut remotes = input.remote_hosts.clone();
    remotes.sort_by_key(|h| host_label(Some(h)));
    hosts.extend(remotes.into_iter().map(Some));
    let mut pins: Vec<Card> = Vec::new();
    let mut columns = Vec::new();
    for host in hosts {
        let status = host.as_ref().and_then(|h| input.engine_status.get(&format!("ssh:{h}"))).map(String::as_str);
        let state = match status {
            Some("lost") => "offline",
            Some("reconnecting") => "reconnecting",
            _ => "connected",
        };
        let mut counts = Counts::default();
        let mut cards: Vec<Card> = Vec::new();
        for s in input.sessions.iter().filter(|s| s.host == host) {
            let done_at = input.attention.done.get(&s.id).copied();
            let card = Card {
                s,
                lane: input.attention.lane(s),
                done: done_at.is_some_and(|t| t != 0),
                done_at,
                snoozed: input.attention.is_snoozed(s),
                pinned: input.pinned.get(&s.id).copied().unwrap_or(false),
            };
            counts.add(card.lane);
            if matches(s) && passes(&card) {
                if card.pinned {
                    pins.push(card);
                }
                cards.push(card);
            }
        }
        cards.sort_by(by_urgency);
        let total = counts.total();
        let offline = state == "offline";
        let empty = if total == 0 {
            "No sessions yet"
        } else if input.filter == Filter::Needs {
            "Nothing needs you here"
        } else if searching {
            "No matches"
        } else {
            "Nothing active"
        };
        let label = host_label(host.as_deref());
        let mut menu = vec![HostMenuItem::Item { label: "New session here", enabled: Some(state == "connected") }];
        if host.is_some() {
            menu.push(HostMenuItem::Separator { separator: true });
            if offline {
                menu.push(HostMenuItem::Item { label: "Reconnect", enabled: None });
                menu.push(HostMenuItem::Item { label: "Forget host", enabled: None });
            } else {
                menu.push(HostMenuItem::Item { label: "Disconnect", enabled: None });
            }
        }
        columns.push(Column {
            tooltip: host.clone().unwrap_or_else(|| "This machine".into()),
            state,
            dot_title: if offline {
                "Disconnected"
            } else if state == "reconnecting" {
                "Reconnecting…"
            } else {
                "Connected"
            },
            total,
            summary: if offline {
                "offline".into()
            } else if state == "reconnecting" {
                "reconnecting…".into()
            } else {
                counts_label(&counts)
            },
            empty_text: (cards.is_empty() && !offline).then_some(empty),
            footer: if offline && host.is_some() {
                Footer { kind: "reconnect", text: "Reconnect host".into(), enabled: None }
            } else {
                Footer { kind: "new", text: format!("+ New session on {label}"), enabled: Some(state == "connected") }
            },
            menu,
            cards: cards.iter().map(|c| card_view(c, input, now)).collect(),
            label,
            host,
        });
    }
    pins.sort_by(by_urgency);
    let live: HashSet<&str> = input.sessions.iter().map(|s| s.id.as_str()).collect();
    let known: HashSet<&str> = input.remote_hosts.iter().map(String::as_str).collect();
    let mut offline_pins = Vec::new();
    for (id, meta) in &input.pinned_meta {
        let Some(h) = meta.host.as_deref().filter(|h| !h.is_empty()) else { continue };
        if !input.pinned.get(id).copied().unwrap_or(false) || live.contains(id.as_str()) {
            continue;
        }
        if !known.contains(h) || input.engine_status.get(&format!("ssh:{h}")).map(String::as_str) == Some("connected") {
            continue;
        }
        if input.filter != Filter::All {
            continue;
        }
        if searching && ![meta.name.as_str(), meta.cwd.as_str(), &host_label(Some(h))].iter().any(|t| has(t, &q)) {
            continue;
        }
        offline_pins.push(OfflinePin { id: id.clone(), name: meta.name.clone(), host: h.to_string(), host_label: host_label(Some(h)) });
    }
    let pin_total = input
        .pinned
        .iter()
        .filter(|(id, on)| {
            **on && (live.contains(id.as_str())
                || input.pinned_meta.get(*id).and_then(|m| m.host.as_deref()).is_some_and(|h| !h.is_empty() && known.contains(h)))
        })
        .count();
    BoardModel { searching, columns, pins: pins.iter().map(|c| pin_view(c, input, now)).collect(), offline_pins, pin_total }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IdleSplit {
    pub shown: usize,
    pub hidden: usize,
    pub show_less: bool,
}

/// BOARD-004: of `idle` idle cards next to `active` active ones, how many show;
/// "Show N more idle" (hidden) and "Show less".
pub fn idle_split(active: usize, idle: usize, searching: bool, show_all: bool) -> IdleSplit {
    let default_idle = MIN_IDLE.max(CARD_CAP.saturating_sub(active));
    let shown = if searching || show_all { idle } else { idle.min(default_idle) };
    IdleSplit { shown, hidden: idle - shown, show_less: show_all && !searching && idle > default_idle }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct PinsLimit {
    pub limit: usize,
    pub hidden: usize,
    /// "Show all pinned" / "Show less" shows.
    pub toggle: bool,
}

/// BOARD-011: how many of `count` tiles fit in a row `width` px wide.
pub fn pins_limit(width: f64, count: usize, expanded: bool) -> PinsLimit {
    let fit_all = (((width + PIN_GAP) / (PIN_W + PIN_GAP)).floor()).max(1.0) as usize;
    let fit_more = (((width - PIN_MORE_W) / (PIN_W + PIN_GAP)).floor()).max(1.0) as usize;
    let limit = if expanded || count <= fit_all { count } else { fit_more };
    let hidden = count - limit.min(count);
    PinsLimit { limit, hidden, toggle: hidden > 0 || expanded }
}

/// The captures per session from the persisted capture store
/// (`{ state: { capturesBySid, patterns }, version }`); anything unreadable → none.
pub fn captures_from_json(text: &str) -> HashMap<String, Vec<Capture>> {
    let v: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
    v.pointer("/state/capturesBySid").and_then(|m| serde_json::from_value(m.clone()).ok()).unwrap_or_default()
}

/// The tag definitions from the persisted tags store (`{ state: { tags }, version }`).
pub fn tags_from_json(text: &str) -> Option<Vec<TagDef>> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    serde_json::from_value(v.pointer("/state/tags")?.clone()).ok()
}

/// BOARD-005 (`CaptureBadges max="fit"`): how many badges fit in `avail` px,
/// given each one's measured width, the gap and the "+N" badge's width.
pub fn fit_count(widths: &[f64], gap: f64, more_w: f64, avail: f64) -> usize {
    let span = |k: usize| widths[..k].iter().sum::<f64>() + gap * k.saturating_sub(1) as f64;
    let mut k = widths.len();
    if span(k) > avail {
        while k > 0 && span(k) + more_w + gap > avail {
            k -= 1;
        }
    }
    k
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FilterTab {
    pub key: Filter,
    pub label: &'static str,
    pub count: Option<usize>,
}

/// BOARD-008: All / Active only / Needs me with their live counts.
pub fn board_filters(sessions: &[SessionMeta], a: &Attention) -> Vec<FilterTab> {
    let needs = a.needs_you_list(sessions).len();
    let active = sessions.iter().filter(|s| a.lane(s) != Lane::Idle).count();
    vec![
        FilterTab { key: Filter::All, label: "All", count: None },
        FilterTab { key: Filter::Active, label: "Active only", count: (active > 0).then_some(active) },
        FilterTab { key: Filter::Needs, label: "Needs me", count: (needs > 0).then_some(needs) },
    ]
}

/// NAV-002 / ROSTER-014: the activity bar's board button tooltip.
pub fn board_button_title(open: bool, n: usize) -> String {
    let mut t = format!("{} Sessions Board (Ctrl+Space)", if open { "Close" } else { "Open" });
    if n > 0 {
        t += &format!(" — {n} need{} you", if n == 1 { "s" } else { "" });
    }
    t
}

/// PREF-002: the metadata to cache for the pinned live sessions.
pub fn pinned_metas(sessions: &[SessionMeta], pinned: &BTreeMap<String, bool>) -> Vec<(String, PinnedMeta)> {
    sessions
        .iter()
        .filter(|s| pinned.get(&s.id).copied().unwrap_or(false))
        .map(|s| (s.id.clone(), PinnedMeta { name: s.name.clone(), cwd: s.cwd.clone(), host: s.host.clone() }))
        .collect()
}
