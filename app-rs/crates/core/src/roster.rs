//! The sessions roster down the right (ROSTER-*), the running strip under the
//! title bar (WIN-010…012) and the roster toggle (WIN-007).
//!
//! - `build_team_groups` / `team_count`: port of `roster-groups.ts`
//!   (fixture `roster-groups.json`).
//! - The rest is the inline logic of `SessionRoster.tsx` (useActiveSessions,
//!   statusOf, the rows and sections), `RunningBar.tsx` (reasonOf, cards,
//!   lanes), `RunningBar.css` (Recent cards by width), `TitleBar.tsx`
//!   (ActiveBarToggle) and `App.tsx` (clampRosterWidth), transcribed in
//!   `tests/unit/roster.mjs` (fixture `roster.json`).

use crate::attention::{is_agent_task, Attention};
use crate::characters::{display_title, Character, CharacterStore};
use crate::recent::pick_recent;
use crate::session::{
    host_label, is_scheduled, project_label, rel_time, schedule_label, schedule_short, session_activity, Lane, SessionMeta,
};
use serde::Serialize;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Where a session already shows above Team.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ActiveLane {
    Needs,
    Scheduled,
}

impl ActiveLane {
    fn label(self) -> &'static str {
        match self {
            ActiveLane::Needs => "Needs you",
            ActiveLane::Scheduled => "Scheduled",
        }
    }
}

/// What heads one character's group in Team.
#[derive(Clone, Debug, PartialEq)]
pub enum TeamHead<'a> {
    /// Its own session rows (an agent's front chat, a plain character's sessions).
    Sessions(Vec<&'a SessionMeta>),
    /// The agent's front chat is in an active section above; a header stands in.
    Elsewhere(&'a SessionMeta, ActiveLane),
    /// An agent with no front chat on this machine.
    Agent,
    /// A character with only task sessions and no agent: a label.
    Label,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TeamGroup<'a> {
    pub character_id: String,
    pub head: TeamHead<'a>,
    pub tasks: Vec<&'a SessionMeta>,
}

/// `sessionActivity`, NaN as None; compares like `b - a` in a JS sort (NaN = equal).
fn by_activity(a: &SessionMeta, b: &SessionMeta) -> Ordering {
    match (session_activity(a), session_activity(b)) {
        (Some(x), Some(y)) => y.partial_cmp(&x).unwrap_or(Ordering::Equal),
        _ => Ordering::Equal,
    }
}

/// `buildTeamGroups`: groups newest first (character-list order for ties and
/// groups with no activity).
pub fn build_team_groups<'a>(
    sessions: &'a [SessionMeta],
    active: &HashMap<String, ActiveLane>,
    characters: &[Character],
    assignments: &BTreeMap<String, String>,
) -> Vec<TeamGroup<'a>> {
    let mut groups = Vec::new();
    for c in characters {
        let mine: Vec<&SessionMeta> = sessions.iter().filter(|s| assignments.get(&s.id) == Some(&c.id)).collect();
        let fronts: Vec<&SessionMeta> = mine.iter().copied().filter(|s| !is_agent_task(s)).collect();
        let mut own: Vec<&SessionMeta> = fronts.iter().copied().filter(|s| !active.contains_key(&s.id)).collect();
        own.sort_by(|a, b| by_activity(a, b));
        let mut tasks: Vec<&SessionMeta> = mine.iter().copied().filter(|s| is_agent_task(s) && !active.contains_key(&s.id)).collect();
        tasks.sort_by(|a, b| by_activity(a, b));
        let head = if !own.is_empty() {
            TeamHead::Sessions(own)
        } else if !fronts.is_empty() {
            if tasks.is_empty() {
                continue;
            }
            // Several active front chats: point at the most urgent one.
            let rank = |s: &SessionMeta| match active[&s.id] {
                ActiveLane::Needs => 0,
                ActiveLane::Scheduled => 1,
            };
            let mut f = fronts.clone();
            f.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| by_activity(a, b)));
            TeamHead::Elsewhere(f[0], active[&f[0].id])
        } else if c.agent.is_some() {
            TeamHead::Agent
        } else if !tasks.is_empty() {
            TeamHead::Label
        } else {
            continue;
        };
        groups.push(TeamGroup { character_id: c.id.clone(), head, tasks });
    }
    let latest = |g: &TeamGroup| -> f64 {
        let head: Vec<&SessionMeta> = match &g.head {
            TeamHead::Sessions(s) => s.clone(),
            TeamHead::Elsewhere(s, _) => vec![s],
            _ => vec![],
        };
        head.into_iter().chain(g.tasks.iter().copied()).filter_map(session_activity).filter(|v| v.is_finite()).fold(0.0, f64::max)
    };
    let mut keyed: Vec<(f64, TeamGroup)> = groups.into_iter().map(|g| (latest(&g), g)).collect();
    keyed.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(Ordering::Equal));
    keyed.into_iter().map(|(_, g)| g).collect()
}

/// `teamCount`: session rows plus agents that aren't running.
pub fn team_count(groups: &[TeamGroup]) -> usize {
    groups
        .iter()
        .map(|g| {
            g.tasks.len()
                + match &g.head {
                    TeamHead::Sessions(s) => s.len(),
                    TeamHead::Agent => 1,
                    _ => 0,
                }
        })
        .sum()
}

// ── SessionRoster.tsx ────────────────────────────────────────────────────────

/// `useActiveSessions`: the sessions per lane, in session-list order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActiveSessions<'a> {
    pub needs: Vec<&'a SessionMeta>,
    pub running: Vec<&'a SessionMeta>,
    pub scheduled: Vec<&'a SessionMeta>,
}

pub fn active_sessions<'a>(sessions: &'a [SessionMeta], a: &Attention, exclude: Option<&str>) -> ActiveSessions<'a> {
    let mut out = ActiveSessions::default();
    for s in sessions {
        if Some(s.id.as_str()) == exclude || a.is_snoozed(s) {
            continue;
        }
        match a.lane(s) {
            Lane::Needs => out.needs.push(s),
            Lane::Running => out.running.push(s),
            Lane::Scheduled => out.scheduled.push(s),
            Lane::Idle => {}
        }
    }
    out
}

/// What an animated avatar is doing (`AvatarMotion`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Motion {
    /// Breathes (3.2 s).
    Idle,
    /// Bobs (0.9 s).
    Busy,
    /// Wiggles (1.6 s).
    Alert,
    /// Hops once (0.7 s).
    Done,
}

/// The status line's colour class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StatusClass {
    Needs,
    Running,
    Done,
    Scheduled,
    Idle,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RowStatus {
    pub cls: StatusClass,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub motion: Option<Motion>,
}

/// `statusOf`: an active row (needs you / running / scheduled) animates;
/// others show when they were last used.
pub fn status_of(s: &SessionMeta, done: bool, active: bool, now: f64) -> RowStatus {
    let st = |cls, text: &str, motion| RowStatus { cls, text: text.to_string(), motion };
    if !active {
        if done {
            return st(StatusClass::Done, "Done · not viewed", None);
        }
        let when = rel_time(session_activity(s), now);
        let word = if s.status == "suspended" { "Suspended" } else { "Idle" };
        return st(StatusClass::Idle, &if when.is_empty() { word.to_string() } else { format!("{word} · {when}") }, None);
    }
    if s.claude_status.as_deref() == Some("waiting") {
        return st(StatusClass::Needs, "Needs your approval", Some(Motion::Alert));
    }
    if s.status == "exited" {
        return st(StatusClass::Needs, "Exited", Some(Motion::Alert));
    }
    if done {
        return st(StatusClass::Done, "Done · not viewed", Some(Motion::Done));
    }
    if s.claude_status.as_deref() != Some("working") && is_scheduled(s) {
        return RowStatus {
            cls: StatusClass::Scheduled,
            text: schedule_short(s.schedule.as_ref().unwrap_or(&serde_json::Value::Null), now),
            motion: Some(Motion::Idle),
        };
    }
    st(StatusClass::Running, "Running", Some(Motion::Busy))
}

/// How many recently used sessions the roster lists (`RECENT_LIMIT`).
pub const RECENT_LIMIT: usize = 12;

/// One session row.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    pub id: String,
    pub current: bool,
    /// An agent's task listed under the agent (24 px avatar).
    pub nested: bool,
    pub avatar: u32,
    pub character: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sub: Option<String>,
    pub status: RowStatus,
    pub tooltip: String,
}

fn row(s: &SessionMeta, chars: &CharacterStore, a: &Attention, current: Option<&str>, active: bool, nested: bool, now: f64) -> Row {
    let c = chars.session_character(&s.id);
    let status = status_of(s, a.is_done(&s.id), active, now);
    let named = c.named();
    let short = display_title(&c.name, &s.name).title;
    let sub = (!named.is_empty() && !nested).then(|| if is_agent_task(s) { format!("Task · {short}") } else { short.clone() });
    let mut tooltip = String::new();
    if !named.is_empty() {
        tooltip += &format!("{named} — ");
    }
    tooltip += &format!("{}\n{} › {}", s.name, host_label(s.host.as_deref()), project_label(&s.cwd));
    if let Some(sch) = s.schedule.as_ref().filter(|v| !v.is_null()) {
        tooltip += &format!("\n{}", schedule_label(sch, now));
    }
    Row {
        id: s.id.clone(),
        current: current == Some(s.id.as_str()),
        nested,
        avatar: if nested { 24 } else { 36 },
        character: c.id.clone(),
        name: if nested {
            short
        } else if !named.is_empty() {
            named.to_string()
        } else {
            s.name.clone()
        },
        sub,
        status,
        tooltip,
    }
}

/// The head of a Team group as shown.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum HeadView {
    Sessions {
        rows: Vec<Row>,
    },
    /// Stands in for an agent whose front chat is listed above; opens it.
    Elsewhere {
        session: String,
        name: String,
        text: String,
        lane: ActiveLane,
        tooltip: String,
    },
    /// "Not running · click to start".
    Agent {
        name: String,
        text: String,
        tooltip: String,
    },
    Label {
        name: String,
        text: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupView {
    pub character_id: String,
    pub head: HeadView,
    pub tasks: Vec<Row>,
}

/// The roster's sections, top to bottom.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RosterModel {
    pub needs: Vec<Row>,
    pub scheduled: Vec<Row>,
    /// "Nothing waiting on you."
    pub empty: bool,
    pub team_count: usize,
    pub team: Vec<GroupView>,
    pub recent: Vec<Row>,
}

pub fn roster_model(sessions: &[SessionMeta], a: &Attention, chars: &CharacterStore, current: Option<&str>, now: f64) -> RosterModel {
    let act = active_sessions(sessions, a, None);
    let running: HashSet<&str> = act.running.iter().map(|s| s.id.as_str()).collect();
    let mut active = HashMap::new();
    for s in &act.needs {
        active.insert(s.id.clone(), ActiveLane::Needs);
    }
    for s in &act.scheduled {
        active.insert(s.id.clone(), ActiveLane::Scheduled);
    }
    let groups = build_team_groups(sessions, &active, &chars.characters, &chars.assignments);
    let mut shown: HashSet<&str> = active.keys().map(String::as_str).collect();
    for g in &groups {
        if let TeamHead::Sessions(ss) = &g.head {
            shown.extend(ss.iter().map(|s| s.id.as_str()));
        }
        shown.extend(g.tasks.iter().map(|s| s.id.as_str()));
    }
    let mut recent: Vec<&SessionMeta> = sessions.iter().filter(|s| !shown.contains(s.id.as_str())).collect();
    recent.sort_by(|x, y| by_activity(x, y));
    recent.truncate(RECENT_LIMIT);
    let r = |s: &SessionMeta, is_active: bool, nested: bool| {
        row(s, chars, a, current, is_active || running.contains(s.id.as_str()), nested, now)
    };
    let team = groups
        .iter()
        .map(|g| {
            let c = chars.get(&g.character_id).cloned().unwrap_or_else(Character::generic);
            let head = match &g.head {
                TeamHead::Sessions(ss) => HeadView::Sessions { rows: ss.iter().map(|s| r(s, false, false)).collect() },
                TeamHead::Elsewhere(s, lane) => HeadView::Elsewhere {
                    session: s.id.clone(),
                    name: c.name.clone(),
                    text: format!("{} · listed above", lane.label()),
                    lane: *lane,
                    tooltip: format!("{}: front chat is under {} above. Click to open it.", c.name, lane.label()),
                },
                TeamHead::Agent => HeadView::Agent {
                    name: c.name.clone(),
                    text: "Not running · click to start".into(),
                    tooltip: format!("{}\n{} · agent", c.name, host_label(c.agent.as_ref().and_then(|x| x.host.as_deref()))),
                },
                TeamHead::Label => HeadView::Label { name: c.name.clone(), text: "Tasks".into() },
            };
            GroupView { character_id: g.character_id.clone(), head, tasks: g.tasks.iter().map(|s| r(s, false, true)).collect() }
        })
        .collect();
    RosterModel {
        needs: act.needs.iter().map(|s| r(s, true, false)).collect(),
        scheduled: act.scheduled.iter().map(|s| r(s, true, false)).collect(),
        empty: act.needs.is_empty() && act.scheduled.is_empty(),
        team_count: team_count(&groups),
        team,
        recent: recent.into_iter().map(|s| r(s, false, false)).collect(),
    }
}

// ── RunningBar.tsx ───────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Reason {
    pub text: &'static str,
    pub motion: Motion,
}

/// `reasonOf`: what a needs-you session waits for.
pub fn reason_of(s: &SessionMeta, done: bool) -> Reason {
    if s.claude_status.as_deref() == Some("waiting") {
        Reason { text: "Needs approval", motion: Motion::Alert }
    } else if s.status == "exited" {
        Reason { text: "Exited", motion: Motion::Alert }
    } else if done {
        Reason { text: "Done", motion: Motion::Done }
    } else {
        Reason { text: "Needs you", motion: Motion::Alert }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CardLane {
    Needs,
    Running,
    Recent,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Card {
    pub id: String,
    pub lane: CardLane,
    pub current: bool,
    /// A status dot (not on Recent cards).
    pub dot: bool,
    pub character: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub motion: Option<Motion>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sub: Option<String>,
    pub tooltip: String,
}

fn card(
    s: &SessionMeta,
    lane: CardLane,
    chars: &CharacterStore,
    a: &Attention,
    last_viewed: &BTreeMap<String, i64>,
    current: Option<&str>,
    now: f64,
) -> Card {
    let c = chars.session_character(&s.id);
    let named = c.named();
    let short = display_title(&c.name, &s.name).title;
    let reason = (lane == CardLane::Needs).then(|| reason_of(s, a.is_done(&s.id)));
    let title_text = (!named.is_empty()).then(|| if is_agent_task(s) { format!("Task · {short}") } else { short.clone() });
    let viewed = last_viewed.get(&s.id).copied().filter(|t| *t != 0);
    let when = rel_time(viewed.map(|v| v as f64).or_else(|| session_activity(s)), now);
    let recent_text = format!(
        "{} {}",
        if viewed.is_some() { "viewed" } else { "used" },
        if when == "now" { "just now".to_string() } else { format!("{when} ago") }
    );
    let motion = match (&reason, lane) {
        (Some(r), _) => Some(r.motion),
        (None, CardLane::Recent) => None,
        _ => Some(Motion::Busy),
    };
    let tail = match (&reason, lane) {
        (Some(r), _) => r.text.to_lowercase(),
        (None, CardLane::Recent) => recent_text,
        _ => "running".into(),
    };
    Card {
        id: s.id.clone(),
        lane,
        current: current == Some(s.id.as_str()),
        dot: lane != CardLane::Recent,
        character: c.id.clone(),
        motion,
        name: if named.is_empty() { s.name.clone() } else { named.to_string() },
        reason: reason.map(|r| r.text.to_string()),
        sub: title_text,
        tooltip: format!(
            "{}{}\n{} › {} — {tail}",
            if named.is_empty() { String::new() } else { format!("{named} — ") },
            s.name,
            host_label(s.host.as_deref()),
            project_label(&s.cwd)
        ),
    }
}

/// The strip's colour: amber while anything needs you, blue with only
/// running sessions, quiet with only Recent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Tone {
    Needs,
    Running,
    Recent,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RunningBar {
    pub tone: Tone,
    pub needs: Vec<Card>,
    pub running: Vec<Card>,
    pub recent: Vec<Card>,
}

/// The strip under the title bar; None when hidden. Needs you lists main
/// chats only; Recent leaves out the session on screen and the ones on the
/// strip, and is never shown on the board.
pub fn running_bar(
    sessions: &[SessionMeta],
    a: &Attention,
    chars: &CharacterStore,
    last_viewed: &BTreeMap<String, i64>,
    current: Option<&str>,
    on_board: bool,
    now: f64,
) -> Option<RunningBar> {
    let act = active_sessions(sessions, a, None);
    let needs: Vec<&SessionMeta> = act.needs.into_iter().filter(|s| !is_agent_task(s)).collect();
    let running = act.running;
    let mut shown: HashSet<String> = needs.iter().chain(running.iter()).map(|s| s.id.clone()).collect();
    if let Some(c) = current {
        shown.insert(c.to_string());
    }
    let recent = if on_board { Vec::new() } else { pick_recent(sessions, last_viewed, &shown, 3) };
    let hidden = if on_board { needs.is_empty() } else { needs.is_empty() && running.is_empty() && recent.is_empty() };
    if hidden {
        return None;
    }
    let tone = if !needs.is_empty() {
        Tone::Needs
    } else if !running.is_empty() {
        Tone::Running
    } else {
        Tone::Recent
    };
    let c = |s: &SessionMeta, lane| card(s, lane, chars, a, last_viewed, current, now);
    Some(RunningBar {
        tone,
        needs: needs.iter().map(|s| c(s, CardLane::Needs)).collect(),
        running: running.iter().map(|s| c(s, CardLane::Running)).collect(),
        recent: recent.iter().map(|s| c(s, CardLane::Recent)).collect(),
    })
}

/// WIN-012 (RunningBar.css container queries): how many Recent cards fit in
/// `width` px of the room the lanes leave; the oldest drops first.
pub fn recent_cards_shown(width: f64, count: usize) -> usize {
    let fit = if width < 180.0 {
        0
    } else if width < 306.0 {
        1
    } else if width < 432.0 {
        2
    } else {
        3
    };
    fit.min(count)
}

// ── TitleBar.tsx ActiveBarToggle, App.tsx clampRosterWidth ───────────────────

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RosterToggle {
    /// Highlighted while the roster is visible.
    pub active: bool,
    /// The other sessions that need you, while the roster is hidden (0 = none).
    pub badge: usize,
    pub tooltip: String,
}

pub fn roster_toggle(sessions: &[SessionMeta], a: &Attention, current: Option<&str>, visible: bool) -> RosterToggle {
    let n = active_sessions(sessions, a, current).needs.len();
    let mut tooltip = format!("{} the sessions roster", if visible { "Hide" } else { "Show" });
    if !visible && n > 0 {
        tooltip += &format!(" — {n} need{} you", if n == 1 { "s" } else { "" });
    }
    RosterToggle { active: visible, badge: if visible { 0 } else { n }, tooltip }
}

/// Roster width: default 220.
pub const ROSTER_DEFAULT_WIDTH: f64 = 220.0;

/// `clampRosterWidth`: at least 160, at most a third of the window.
pub fn clamp_roster_width(w: f64, window_width: f64) -> f64 {
    js_round(w.max(160.0).min(160f64.max((window_width / 3.0).floor())))
}

fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}
