//! Agents and accounts as the app shows them (P2-M2): the agent dialogs
//! (AGENT-001…005), the account picker (ACCT-001), the Characters dialog and
//! the Character submenu (CHAR-003/004), the session menu (SESS-006), the gear
//! menu (NAV-004) and About (UI-006). Port of the inline TSX logic transcribed
//! in `tests/unit/agents.mjs`; fixture `agents.json`.

use crate::characters::{Character, CharacterStore, GENERIC_ID};
use crate::session::{host_label, SessionMeta};
use serde::{Deserialize, Serialize};

/// `AgentInfo` (ENGINE-PROTOCOL §5).
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// One line given at creation ('' when none).
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub home: String,
    #[serde(default)]
    pub created_at: String,
    /// Its front chat, when one exists.
    #[serde(default)]
    pub front_sid: Option<String>,
    #[serde(default)]
    pub setup_done: bool,
    #[serde(default)]
    pub allowed_folders: Vec<String>,
    #[serde(default)]
    pub allow_gh: bool,
    #[serde(default)]
    pub account_id: Option<String>,
    /// Unfinished tasks (older engines omit it).
    #[serde(default)]
    pub open_tasks: Option<u32>,
}

/// `ClaudeAccount` (ENGINE-PROTOCOL §5).
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeAccount {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub config_dir: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub logged_in: bool,
    #[serde(default)]
    pub email: Option<String>,
}

/// What an agent's settings dialog edits (and what `updateAgent` sends).
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentEdit {
    pub folders: Vec<String>,
    pub allow_gh: bool,
    pub account_id: Option<String>,
}

impl AgentEdit {
    pub fn of(a: &AgentInfo) -> AgentEdit {
        AgentEdit { folders: a.allowed_folders.clone(), allow_gh: a.allow_gh, account_id: a.account_id.clone() }
    }
}

/// AGENT-002: `AllowedFoldersEditor` add — trimmed, trailing slashes dropped,
/// duplicates and empties ignored.
pub fn add_folder(folders: &[String], typed: &str) -> Vec<String> {
    let dir = typed.trim().trim_end_matches('/');
    let mut out = folders.to_vec();
    if !dir.is_empty() && !folders.iter().any(|f| f == dir) {
        out.push(dir.to_string());
    }
    out
}

/// AGENT-004: Save is enabled only when something changed.
pub fn settings_changed(agent: Option<&AgentInfo>, edit: &AgentEdit) -> bool {
    agent.is_some_and(|a| edit.folders != a.allowed_folders || edit.allow_gh != a.allow_gh || edit.account_id != a.account_id)
}

pub const NOT_FOUND: &str = "This agent was not found. Is its host connected?";
pub const RESTART_NOTE: &str = "Saving restarts its idle sessions so they pick this up (their conversations reload).";
pub const FOLDERS_HELP: &str = "Its sessions work only in its home and these folders. Its file tools can't edit other paths, reading keys and logins is denied, and its instructions and auto mode keep it away from your other files.";
pub const NO_FOLDERS: &str = "No folders yet: it can only use its own home.";
pub const GH_LABEL: &str = "Allow GitHub CLI (gh)";
pub const GH_HELP: &str = " — uses your gh login on its host. Its role still decides what needs your approval.";
pub const NEW_AGENT_DETAIL: &str =
    "An agent keeps its own role and memory across conversations. After you create it, it asks you a few questions to set itself up.";

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsTexts {
    pub title: String,
    pub detail: Option<String>,
    pub error: Option<String>,
    pub restart_note: Option<String>,
    pub permissions_note: Option<String>,
}

/// AGENT-004: the settings dialog's texts (`agent` None = not found on its host).
pub fn settings_texts(agent: Option<&AgentInfo>, host: Option<&str>, changed: bool) -> SettingsTexts {
    SettingsTexts {
        title: agent.map_or_else(|| "Agent settings".to_string(), |a| format!("{}: settings", a.name)),
        detail: agent.map(|a| format!("Lives on {} · home {}", host_label(host), a.home)),
        error: agent.is_none().then(|| NOT_FOUND.to_string()),
        restart_note: changed.then(|| RESTART_NOTE.to_string()),
        permissions_note: agent.map(|a| {
            format!(
                "Its sessions run in auto mode. Permission rules come from {}/.claude/settings.json (and settings.local.json), and its instructions from CLAUDE.md there. Edit them by hand; the agent can't change its settings files. They apply to its chat and tasks from their next session start.",
                a.home
            )
        }),
    }
}

/// `trashOf`: where deleting moves an agent's home (agents/.trash beside it).
pub fn trash_of(home: &str) -> String {
    // home.replace(/[\\/][^\\/]+[\\/]?$/, '') + '/.trash'
    let sep = |c: char| c == '/' || c == '\\';
    let mut s = home;
    if s.ends_with(sep) {
        s = &s[..s.len() - 1];
    }
    match s.rfind(sep) {
        Some(i) if i + 1 < s.len() => format!("{}/.trash", &s[..i]),
        _ => format!("{home}/.trash"),
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DeleteTexts {
    pub title: String,
    pub lines: Vec<String>,
    pub missing: Option<String>,
    pub confirm: String,
}

/// AGENT-005: the delete confirmation. `missing` = its host answered without it.
pub fn delete_texts(agent: Option<&AgentInfo>, host: Option<&str>, missing: bool) -> DeleteTexts {
    let lines = match agent {
        Some(a) => {
            let open = a.open_tasks.unwrap_or(0);
            let tasks = if open > 0 { format!(", including {open} open task{}", if open == 1 { "" } else { "s" }) } else { String::new() };
            let on = host.map(|h| format!(" on {}", host_label(Some(h)))).unwrap_or_default();
            vec![
                format!("Its sessions are stopped{tasks}."),
                format!(
                    "Its home (ROLE.md, MEMORY.md, state, cloned repos and task worktrees) is moved to {}{on}, not erased.",
                    trash_of(&a.home)
                ),
                "Branches are kept, including any already pushed to remotes.".to_string(),
            ]
        }
        None => Vec::new(),
    };
    DeleteTexts {
        title: agent.map_or_else(|| "Delete agent?".to_string(), |a| format!("Delete agent “{}”?", a.name)),
        lines,
        missing: missing.then(|| format!("It no longer exists on {}. Remove it from the Team list?", host_label(host))),
        confirm: if missing { "Remove from team" } else { "Delete agent" }.to_string(),
    }
}

/// `ipcError`: drops Electron's "Error invoking remote method '…': Error:"
/// wrapper (engine errors reach the Rust app unwrapped; kept for parity).
pub fn ipc_error(msg: &str) -> String {
    const P: &str = "Error invoking remote method '";
    if let Some(rest) = msg.strip_prefix(P) {
        if let Some(i) = rest.find("': ") {
            let rest = &rest[i + 3..];
            return rest.strip_prefix("Error: ").unwrap_or(rest).to_string();
        }
    }
    msg.to_string()
}

/// AGENT-001: the New agent form.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewAgentForm {
    pub name: String,
    pub role: String,
    /// "" = this computer.
    pub host: String,
    pub folders: Vec<String>,
    pub allow_gh: bool,
    pub account_id: Option<String>,
    pub look: String,
    pub busy: bool,
}

/// What `createAgent` gets.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateAgentRequest {
    pub host: Option<String>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub allowed_folders: Vec<String>,
    pub allow_gh: bool,
    pub account_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NewCharacter {
    pub name: String,
    pub role: String,
    pub look: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewAgent {
    pub can_create: bool,
    pub button: String,
    pub request: CreateAgentRequest,
    pub character: NewCharacter,
}

pub fn new_agent(f: &NewAgentForm) -> NewAgent {
    let name = f.name.trim().to_string();
    let role = f.role.trim().to_string();
    NewAgent {
        can_create: !name.is_empty() && !f.busy,
        button: if f.busy { "Creating…" } else { "Create and set up" }.to_string(),
        request: CreateAgentRequest {
            host: (!f.host.is_empty()).then(|| f.host.clone()),
            name: name.clone(),
            role: (!role.is_empty()).then(|| role.clone()),
            allowed_folders: f.folders.clone(),
            allow_gh: f.allow_gh,
            account_id: f.account_id.clone(),
        },
        character: NewCharacter { name, role, look: f.look.clone() },
    }
}

/// The account select's value for "Add account…".
pub const ADD_ACCOUNT: &str = "__add";

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AccountOption {
    pub value: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AccountStatus {
    pub text: String,
    pub warn: bool,
    pub button: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AccountPicker {
    pub options: Vec<AccountOption>,
    pub status: Option<AccountStatus>,
}

/// ACCT-001: the options (value "" = the host user's own login) and the line
/// under a selected account.
pub fn account_picker(accounts: &[ClaudeAccount], value: Option<&str>, host: Option<&str>) -> AccountPicker {
    let opt = |value: &str, label: String| AccountOption { value: value.to_string(), label };
    let mut options = vec![opt("", format!("Your own Claude login{}", host.map(|h| format!(" on {h}")).unwrap_or_default()))];
    for a in accounts {
        let tail =
            if a.logged_in { a.email.as_deref().map(|e| format!(" — {e}")).unwrap_or_default() } else { " — not signed in".into() };
        options.push(opt(&a.id, format!("{}{tail}", a.name)));
    }
    let value = value.filter(|v| !v.is_empty());
    let selected = value.and_then(|v| accounts.iter().find(|a| a.id == v));
    if let (Some(v), None, false) = (value, selected, accounts.is_empty()) {
        options.push(opt(v, "(missing account)".into()));
    }
    options.push(opt(ADD_ACCOUNT, "Add account…".into()));
    let status = selected.map(|a| AccountStatus {
        text: if a.logged_in {
            format!("Signed in{}.", a.email.as_deref().map(|e| format!(" as {e}")).unwrap_or_default())
        } else {
            "Not signed in: the agent can't work until it is.".into()
        },
        warn: !a.logged_in,
        button: if a.logged_in { "Sign in again" } else { "Sign in" }.into(),
    });
    AccountPicker { options, status }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CharacterRow {
    pub id: String,
    pub label: String,
    pub sub: String,
    pub count: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CharactersDialog {
    pub rows: Vec<CharacterRow>,
    pub selected: String,
    pub assigned: Option<String>,
    pub duplicate_name: String,
}

/// CHAR-004: the list (generic first), the selection (unknown → generic), the
/// "Assigned to N sessions." line and Duplicate's name.
pub fn characters_dialog(store: &CharacterStore, selected: &str) -> CharactersDialog {
    let row = |c: &Character| CharacterRow {
        id: c.id.clone(),
        label: c.label(),
        sub: if c.is_generic() {
            "Unassigned sessions".into()
        } else if c.role.is_empty() {
            "—".into()
        } else {
            c.role.clone()
        },
        count: store.assigned_count(&c.id),
    };
    let generic = Character::generic();
    let sel = store.get(selected).cloned().unwrap_or_else(Character::generic);
    let n = store.assigned_count(&sel.id);
    CharactersDialog {
        rows: std::iter::once(row(&generic)).chain(store.characters.iter().map(row)).collect(),
        selected: sel.id.clone(),
        assigned: (sel.id != GENERIC_ID).then(|| {
            if n == 0 {
                "Not assigned yet — assign it from a session’s right-click menu (Character).".into()
            } else {
                format!("Assigned to {n} session{}.", if n == 1 { "" } else { "s" })
            }
        }),
        duplicate_name: if sel.name.is_empty() { String::new() } else { format!("{} 2", sel.name) },
    }
}

/// A menu row as the fixtures describe it (absent fields = not set).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct MenuEntry {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub submenu: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub separator: Option<bool>,
}

impl MenuEntry {
    pub fn item(label: &str) -> Self {
        MenuEntry { label: Some(label.into()), ..Default::default() }
    }
    pub fn sep() -> Self {
        MenuEntry { separator: Some(true), ..Default::default() }
    }
    fn checked(mut self, on: bool) -> Self {
        self.checked = Some(on);
        self
    }
    fn enabled(mut self, on: bool) -> Self {
        self.enabled = Some(on);
        self
    }
    fn sub(mut self) -> Self {
        self.submenu = Some(true);
        self
    }
    pub fn is_separator(&self) -> bool {
        self.separator == Some(true)
    }
    pub fn text(&self) -> &str {
        self.label.as_deref().unwrap_or("")
    }
}

/// CHAR-003: the Character submenu — the characters ("<name> · <role>"), the
/// generic one, then New / Manage.
pub fn character_menu(characters: &[Character], current: Option<&str>) -> Vec<MenuEntry> {
    let mut out: Vec<MenuEntry> = characters
        .iter()
        .map(|c| {
            let role = c.role.trim();
            let label = if role.is_empty() { c.label() } else { format!("{} · {role}", c.label()) };
            MenuEntry::item(&label).checked(current == Some(c.id.as_str()))
        })
        .collect();
    if !characters.is_empty() {
        out.push(MenuEntry::sep());
    }
    out.push(MenuEntry::item("Generic").checked(current.is_none()));
    out.push(MenuEntry::sep());
    out.push(MenuEntry::item("New character…"));
    out.push(MenuEntry::item("Manage characters…"));
    out
}

/// The session menu's per-session state.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct SessionMenuState {
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub unread: bool,
    #[serde(default)]
    pub busy: bool,
}

/// SESS-006: Electron's menu, in order, without "Tag ▸" (tags are dropped
/// from the rewrite, PLAN D21) — the whole menu since P2-M7.
pub fn session_menu(s: &SessionMeta, st: &SessionMenuState) -> Vec<MenuEntry> {
    let mut out = vec![
        MenuEntry::item(if st.pinned { "Unpin" } else { "Pin" }),
        MenuEntry::item(if st.unread { "Mark as read" } else { "Mark as unread" }),
        MenuEntry::item("Character").sub(),
    ];
    if s.agent_id.is_some() {
        out.push(MenuEntry::item("Agent settings…"));
        // On the agent's front chat (not its tasks): AGENT-008 / 010 / 005.
        if s.agent_task.is_none() {
            out.push(MenuEntry::item("Export agent…"));
            out.push(MenuEntry::item("Copy agent to host…"));
            out.push(MenuEntry::item("Delete agent…"));
        }
    }
    out.push(MenuEntry::sep());
    out.push(MenuEntry::item("Rename"));
    out.push(MenuEntry::item("Regenerate title").enabled(!st.busy));
    out.push(MenuEntry::item("Restart session").enabled(!st.busy));
    if s.host.is_none() {
        out.push(
            MenuEntry::item(if s.controller == Some(true) { "Remove Controller Role" } else { "Make Controller Session" })
                .enabled(!st.busy),
        );
    }
    out.push(MenuEntry::sep());
    out.push(MenuEntry::item("Delete Session"));
    out
}

/// NAV-004: the gear (Manage) menu — Electron's without "Tags" (PLAN D21).
pub fn gear_menu() -> Vec<MenuEntry> {
    let mut out = vec![MenuEntry::item("New Agent…"), MenuEntry::item("Import Agent…"), MenuEntry::sep()];
    for l in ["Skills", "Characters", "Ticket Patterns", "Remote Hosts"] {
        out.push(MenuEntry::item(l));
    }
    out.push(MenuEntry::sep());
    out.push(MenuEntry::item("About"));
    out
}

/// ROSTER-007: a not-running agent's right-click menu.
pub fn agent_row_menu() -> Vec<MenuEntry> {
    vec![
        MenuEntry::item("Agent settings…"),
        MenuEntry::item("Export…"),
        MenuEntry::item("Copy to host…"),
        MenuEntry::sep(),
        MenuEntry::item("Delete agent…"),
    ]
}

/// ROSTER-005 / AGENT-009: the Team header's "…" menu.
pub fn team_menu() -> Vec<MenuEntry> {
    vec![MenuEntry::item("New agent…"), MenuEntry::item("Import agent…")]
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct About {
    pub title: String,
    pub version: String,
    pub detail: String,
    pub credits: String,
}

/// UI-006.
pub fn about(version: Option<&str>) -> About {
    About {
        title: "Agent Studio".into(),
        version: format!("Version {}", version.unwrap_or("—")),
        detail: "Desktop workspace for Claude Code agents.".into(),
        credits: "Animal faces: ‘Charming kawaii animal face graphic’ by Vecteezy — https://www.vecteezy.com/ (asset 87102205), Free License, attribution required.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trash_paths() {
        assert_eq!(trash_of("/h/.agent-studio/agents/mia-x1"), "/h/.agent-studio/agents/.trash");
        assert_eq!(trash_of("/h/agents/bo/"), "/h/agents/.trash");
    }

    #[test]
    fn menu_has_no_tag_item() {
        let s = SessionMeta { id: "s".into(), agent_id: Some("a".into()), ..Default::default() };
        let labels: Vec<String> = session_menu(&s, &SessionMenuState::default()).iter().map(|e| e.text().to_string()).collect();
        assert_eq!(
            labels,
            [
                "Pin",
                "Mark as unread",
                "Character",
                "Agent settings…",
                "Export agent…",
                "Copy agent to host…",
                "Delete agent…",
                "",
                "Rename",
                "Regenerate title",
                "Restart session",
                "Make Controller Session",
                "",
                "Delete Session"
            ]
        );
        // SESS-010: a remote session has no controller item; the controller reads "Remove".
        let remote = SessionMeta { host: Some("me@vm".into()), ..s.clone() };
        assert!(!session_menu(&remote, &SessionMenuState::default()).iter().any(|e| e.text().contains("Controller")));
        let ctl = SessionMeta { controller: Some(true), ..s };
        assert!(session_menu(&ctl, &SessionMenuState::default()).iter().any(|e| e.text() == "Remove Controller Role"));
    }
}
