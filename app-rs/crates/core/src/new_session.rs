//! The New Session picker (SESS-001/002): what the command palette's
//! "targets" step lists and how typing ranks it. Port of `CommandPalette.tsx`'s
//! inline `targets` / `results` memos and `choose`. Shared fixture:
//! `new-session.json`.

use crate::fuzzy::fuzzy_match;
use crate::session::{norm_root, SessionMeta};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const MAX_RESULTS: usize = 200;

/// An open folder (Phase 4 adds workspaces to the Rust app; the field is here
/// so the order and de-duplication match from the start).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceRef {
    pub id: String,
    pub name: String,
    pub root_path: String,
    #[serde(default)]
    pub host: Option<String>,
}

/// `ProjectConversations` from the engine's `listProjects` (conversations unused here).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRef {
    pub cwd: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub host: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetInput {
    #[serde(default)]
    pub workspaces: Vec<WorkspaceRef>,
    #[serde(default)]
    pub projects: Vec<ProjectRef>,
    #[serde(default)]
    pub sessions: Vec<SessionMeta>,
    #[serde(default)]
    pub remote_hosts: Vec<String>,
    /// A board column's host filter: `Some(None)` = the local machine only.
    #[serde(default, deserialize_with = "scope_de")]
    pub scope: Option<Option<String>>,
}

fn scope_de<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    #[derive(Deserialize)]
    struct Scope {
        host: Option<String>,
    }
    Ok(Option::<Scope>::deserialize(d)?.map(|s| s.host))
}

/// What picking a row does.
#[derive(Clone, Debug, PartialEq)]
pub enum TargetAction {
    /// Create a session in `path` on `host` (None = local).
    Create(String, Option<String>),
    /// Native folder picker on this machine, then create.
    BrowseLocal,
    /// The remote folder picker (Phase 3).
    BrowseRemote(String),
}

impl Serialize for TargetAction {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde_json::json;
        match self {
            TargetAction::Create(p, h) => json!(["create", p, h]),
            TargetAction::BrowseLocal => json!(["browseLocal"]),
            TargetAction::BrowseRemote(h) => json!(["browseRemote", h]),
        }
        .serialize(s)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Target {
    pub key: String,
    /// codicon name (`root-folder`, `folder`, `search`).
    pub icon: &'static str,
    pub label: String,
    pub detail: String,
    pub badge: String,
    pub host: Option<String>,
    pub action: TargetAction,
}

fn host_label(host: Option<&str>) -> String {
    host.unwrap_or("Local").to_string()
}

fn target_key(host: Option<&str>, path: &str) -> String {
    format!("{}:{}", host.unwrap_or("local"), norm_root(path))
}

fn base_name(p: &str) -> String {
    p.rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or(p).to_string()
}

pub fn new_session_targets(input: &TargetInput) -> Vec<Target> {
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    for ws in &input.workspaces {
        let host = ws.host.clone();
        seen.insert(target_key(host.as_deref(), &ws.root_path));
        items.push(Target {
            key: format!("ws:{}", ws.id),
            icon: "root-folder",
            label: ws.name.clone(),
            detail: ws.root_path.clone(),
            badge: host_label(host.as_deref()),
            action: TargetAction::Create(ws.root_path.clone(), host.clone()),
            host,
        });
    }
    for p in &input.projects {
        let host = p.host.clone();
        let key = target_key(host.as_deref(), &p.cwd);
        if !seen.insert(key.clone()) {
            continue;
        }
        items.push(Target {
            key: format!("proj:{key}"),
            icon: "folder",
            label: p.name.clone(),
            detail: p.cwd.clone(),
            badge: host_label(host.as_deref()),
            action: TargetAction::Create(p.cwd.clone(), host.clone()),
            host,
        });
    }
    for s in &input.sessions {
        let host = s.host.clone();
        let key = target_key(host.as_deref(), &s.cwd);
        if !seen.insert(key.clone()) {
            continue;
        }
        items.push(Target {
            key: format!("sess:{key}"),
            icon: "folder",
            label: base_name(&s.cwd),
            detail: s.cwd.clone(),
            badge: host_label(host.as_deref()),
            action: TargetAction::Create(s.cwd.clone(), host.clone()),
            host,
        });
    }
    items.push(Target {
        key: "browse:local".into(),
        icon: "search",
        label: "Browse folder…".into(),
        detail: "Pick a folder on this machine".into(),
        badge: "Local".into(),
        host: None,
        action: TargetAction::BrowseLocal,
    });
    for h in &input.remote_hosts {
        items.push(Target {
            key: format!("browse:{h}"),
            icon: "search",
            label: "Browse folder…".into(),
            detail: format!("Pick a folder on {h}"),
            badge: h.clone(),
            host: Some(h.clone()),
            action: TargetAction::BrowseRemote(h.clone()),
        });
    }
    match &input.scope {
        None => items,
        Some(host) => items.into_iter().filter(|t| &t.host == host).collect(),
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Ranked {
    pub key: String,
    /// Highlighted label chars (only for a label hit).
    pub positions: Vec<usize>,
}

/// Index into `source` + highlight positions, best first (`results` memo).
pub fn rank_targets(query: &str, source: &[Target]) -> Vec<(usize, Vec<usize>)> {
    let q = query.trim();
    if q.is_empty() {
        return (0..source.len().min(MAX_RESULTS)).map(|i| (i, Vec::new())).collect();
    }
    let mut scored: Vec<(usize, Vec<usize>, i64)> = Vec::new();
    for (i, t) in source.iter().enumerate() {
        if let Some(m) = fuzzy_match(q, &t.label) {
            scored.push((i, m.positions, m.score + 1000));
            continue;
        }
        if let Some(m) = fuzzy_match(q, &format!("{} {}", t.detail, t.badge)) {
            scored.push((i, Vec::new(), m.score));
        }
    }
    // Stable sort, as Array.sort: score desc, then the shorter label.
    scored.sort_by(|a, b| b.2.cmp(&a.2).then(source[a.0].label.chars().count().cmp(&source[b.0].label.chars().count())));
    scored.into_iter().take(MAX_RESULTS).map(|(i, p, _)| (i, p)).collect()
}

/// `choose`: a remote "Browse folder…" (and the New Session command) keep the
/// palette open; every other row closes it.
pub fn keeps_palette_open(key: &str) -> bool {
    key == "new-session" || (key.starts_with("browse:") && key != "browse:local")
}
