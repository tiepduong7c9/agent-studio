//! The command palette's command step (NAV-011, NAV-012's step rules) and the
//! session switcher (NAV-013). Port of the inline logic of
//! `CommandPalette.tsx` and `SessionSwitcher.tsx`, transcribed in
//! `tests/unit/navigation.mjs`; shared fixture `navigation.json`.
//!
//! Positions are char indices (the fixture maps JS's UTF-16 offsets); ties
//! sort by UTF-16 length, as JS's `.length` does.

use crate::board::Capture;
use crate::fuzzy::fuzzy_match;
use crate::session::{host_label, project_label, session_activity, SessionMeta};
use serde::Serialize;
use std::cmp::Ordering;
use std::collections::HashMap;

pub const MAX_RESULTS: usize = 200;

/// A palette row: its key, codicon name, label and the detail / badge text
/// that also match (unhighlighted).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PaletteItem {
    pub key: String,
    pub icon: &'static str,
    pub label: String,
    pub detail: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub badge: String,
}

/// The palette's command list (NAV-011).
pub fn palette_commands(has_sessions: bool) -> Vec<PaletteItem> {
    let item = |key: &str, icon, label: &str, detail: &str| PaletteItem {
        key: key.into(),
        icon,
        label: label.into(),
        detail: detail.into(),
        badge: String::new(),
    };
    let mut out = vec![item("new-session", "add", "New Session", "Create a Claude Code session")];
    if has_sessions {
        out.push(item("goto-session", "robot", "Go to Session", "Jump to an open session (Ctrl/Cmd+E)"));
    }
    out.push(item("open-board", "editor-layout", "Open Sessions Board", "Every host and session side by side (Ctrl/Cmd+Space)"));
    out
}

pub(crate) fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// `results`: rows matching `query` best first — a label hit (highlighted)
/// beats a detail / badge hit; ties go to the shorter label. (index, positions).
pub fn rank_items<'a>(query: &str, items: impl IntoIterator<Item = (&'a str, &'a str, &'a str)>) -> Vec<(usize, Vec<usize>)> {
    let items: Vec<(&str, &str, &str)> = items.into_iter().collect();
    let q = query.trim();
    if q.is_empty() {
        return (0..items.len().min(MAX_RESULTS)).map(|i| (i, Vec::new())).collect();
    }
    let mut scored: Vec<(usize, Vec<usize>, i64)> = Vec::new();
    for (i, (label, detail, badge)) in items.iter().enumerate() {
        if let Some(m) = fuzzy_match(q, label) {
            scored.push((i, m.positions, m.score + 1000));
        } else if let Some(m) = fuzzy_match(q, &format!("{detail} {badge}")) {
            scored.push((i, Vec::new(), m.score));
        }
    }
    // Stable, as Array.prototype.sort.
    scored.sort_by(|a, b| b.2.cmp(&a.2).then(utf16_len(items[a.0].0).cmp(&utf16_len(items[b.0].0))));
    scored.into_iter().take(MAX_RESULTS).map(|(i, p, _)| (i, p)).collect()
}

/// Ranks palette rows.
pub fn rank_palette(query: &str, items: &[PaletteItem]) -> Vec<(usize, Vec<usize>)> {
    rank_items(query, items.iter().map(|i| (i.label.as_str(), i.detail.as_str(), i.badge.as_str())))
}

/// `choose`: navigation rows keep the palette open.
pub fn keeps_open(key: &str) -> bool {
    key == "new-session" || (key.starts_with("browse:") && key != "browse:local")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Step {
    Commands,
    Targets,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum KeyAction {
    /// Back to the command list (the host scope is dropped).
    Back,
    Close,
}

/// What Escape / Backspace do on a step (None: the key just types).
pub fn palette_key(step: Step, key: &str, query: &str) -> Option<KeyAction> {
    match key {
        "Escape" => Some(if step == Step::Targets { KeyAction::Back } else { KeyAction::Close }),
        "Backspace" if query.is_empty() && step == Step::Targets => Some(KeyAction::Back),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PaletteChrome {
    pub placeholder: String,
    pub crumb: Option<String>,
}

/// The input's placeholder and the "New Session [on host]" crumb; `scope` is a
/// board column's host (`Some(None)` = this machine).
pub fn palette_chrome(step: Step, scope: Option<Option<&str>>) -> PaletteChrome {
    let scoped = scope.map(|h| h.unwrap_or("Local").to_string());
    let placeholder = match (step, &scoped) {
        (Step::Commands, _) => "Type a command".to_string(),
        (Step::Targets, Some(h)) => format!("Select a project on {h}, or browse a folder"),
        (Step::Targets, None) => "Select a project or browse a folder to start a session".to_string(),
    };
    let crumb = (step == Step::Targets).then(|| match &scoped {
        Some(h) => format!("New Session on {h}"),
        None => "New Session".to_string(),
    });
    PaletteChrome { placeholder, crumb }
}

/// A switcher row.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SwitcherRow {
    pub id: String,
    /// Highlighted chars of the session name (a title hit).
    pub positions: Vec<usize>,
    /// Matching PR / ticket labels (shown as badges).
    pub hits: Vec<String>,
    pub project: String,
    pub host: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Switcher {
    /// Every session, most recently active first.
    pub order: Vec<String>,
    pub results: Vec<SwitcherRow>,
    pub status: Option<&'static str>,
}

/// NAV-013: the switcher's rows for `query` — an exact capture id / label
/// first, then a partial capture, then a fuzzy title, then project / host.
pub fn switcher(sessions: &[SessionMeta], captures: &HashMap<String, Vec<Capture>>, query: &str) -> Switcher {
    let mut entries: Vec<&SessionMeta> = sessions.iter().collect();
    // Stable sort, activity desc (NaN compares equal, as in JS).
    entries.sort_by(|a, b| match (session_activity(a), session_activity(b)) {
        (Some(x), Some(y)) => y.partial_cmp(&x).unwrap_or(Ordering::Equal),
        _ => Ordering::Equal,
    });
    let row = |s: &SessionMeta, positions: Vec<usize>, hits: Vec<String>| SwitcherRow {
        id: s.id.clone(),
        positions,
        hits,
        project: project_label(&s.cwd),
        host: host_label(s.host.as_deref()),
    };
    let q = query.trim();
    let results: Vec<SwitcherRow> = if q.is_empty() {
        entries.iter().map(|s| row(s, Vec::new(), Vec::new())).collect()
    } else {
        let lower = q.to_lowercase();
        let mut scored: Vec<(SwitcherRow, i64, usize)> = Vec::new();
        for s in &entries {
            let caps = captures.get(&s.id).map(Vec::as_slice).unwrap_or(&[]);
            let hits: Vec<&Capture> =
                caps.iter().filter(|c| c.id.to_lowercase().contains(&lower) || c.label.to_lowercase().contains(&lower)).collect();
            let on_name = fuzzy_match(q, &s.name);
            let len = utf16_len(&s.name);
            if !hits.is_empty() {
                let exact = hits.iter().any(|c| c.id.to_lowercase() == lower || c.label.to_lowercase() == lower);
                let score = if exact { 3000 } else { 2000 } + on_name.as_ref().map_or(0, |m| m.score);
                let labels = hits.iter().map(|c| c.label.clone()).collect();
                scored.push((row(s, on_name.map(|m| m.positions).unwrap_or_default(), labels), score, len));
                continue;
            }
            if let Some(m) = on_name {
                scored.push((row(s, m.positions, Vec::new()), m.score + 1000, len));
                continue;
            }
            let (project, host) = (project_label(&s.cwd), host_label(s.host.as_deref()));
            if let Some(m) = fuzzy_match(q, &format!("{project} {host}")) {
                scored.push((row(s, Vec::new(), Vec::new()), m.score, len));
            }
        }
        scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)));
        scored.into_iter().map(|(r, _, _)| r).collect()
    };
    let status = if sessions.is_empty() {
        Some("No open sessions")
    } else if results.is_empty() {
        Some("No matching sessions")
    } else {
        None
    };
    Switcher { order: entries.iter().map(|s| s.id.clone()).collect(), results, status }
}
