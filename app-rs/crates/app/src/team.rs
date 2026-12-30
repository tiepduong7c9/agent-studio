//! P2-M2 in the workspace: the agent dialogs and the Characters dialog
//! (`agents.rs`) opened from the session menu (SESS-006: Character ▸, Agent
//! settings…, Delete agent…), the roster (ROSTER-005's "+", a not-running
//! agent's right-click) and the gear menu (NAV-004, UI-006 About); what their
//! events change; and the Electron data import (`import.rs`) at runtime.

use crate::agents::{
    rand_u64, AgentDialog, AgentDialogEvent, AgentMode, CharactersDialog, CharactersEvent, DeleteAgentDialog, DeleteAgentEvent,
};
use crate::chrome::Dialog;
use crate::import::{import_files, Outcome};
use crate::transfer::{AgentTarget, ExportDialog, ExportEvent, Hosts, ImportDialog, ImportEvent};
use crate::workspace::Workspace;
use gpui::{div, prelude::*, AnyElement, Context, MouseButton, Pixels, Point, Window};
use studio_core::agents::{agent_row_menu, character_menu, gear_menu, session_menu, team_menu, SessionMenuState};
use studio_core::characters::{new_character_id, random_look, AgentRef, Character};
use ui::menu::{MenuEvent, MenuItem, OpenMenu};

/// The gear menu's items that open dialogs of later milestones.
fn later_dialog(label: &str) -> Option<&'static str> {
    match label {
        "Skills" => Some("Skills manager: Phase 4"),
        "Remote Hosts" => Some("The hosts list comes with P3-M2; use Connect host… for now"),
        _ => None,
    }
}

impl Workspace {
    // ── opening ──────────────────────────────────────────────────────────────

    /// AGENT-001 (gear menu "New Agent…", the Team "+").
    pub(crate) fn open_new_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_agent_dialog(AgentMode::New, window, cx);
    }

    /// AGENT-004 (session menu "Agent settings…", a not-running agent's menu).
    pub(crate) fn open_agent_settings(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_agent_dialog(AgentMode::Settings { id }, window, cx);
    }

    fn open_agent_dialog(&mut self, mode: AgentMode, window: &mut Window, cx: &mut Context<Self>) {
        self.chrome.menu = None;
        let (client, reduced) = (self.client.clone(), self.roster.reduced_motion);
        let can_copy = self.can_copy(None);
        let d = cx.new(|cx| {
            let mut d = AgentDialog::new(mode, client, reduced, window, cx);
            d.can_copy = can_copy;
            d
        });
        #[cfg(feature = "screenshot")]
        d.update(cx, |d, _| d.hits = Some(self.roster.hits.clone()));
        let sub = cx.subscribe_in(&d, window, |this, _, ev: &AgentDialogEvent, window, cx| this.on_agent_dialog(ev, window, cx));
        self.chrome.agent_dialog = Some((d, sub));
        cx.notify();
    }

    /// AGENT-005 (session menu "Delete agent…", settings' danger zone).
    pub(crate) fn ask_delete_agent(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.chrome.menu = None;
        let client = self.client.clone();
        let d = cx.new(|cx| DeleteAgentDialog::new(id, client, window, cx));
        let sub = cx.subscribe_in(&d, window, |this, _, ev: &DeleteAgentEvent, window, cx| this.on_delete_agent(ev, window, cx));
        self.chrome.delete_dialog = Some((d, sub));
        cx.notify();
    }

    /// CHAR-004 (gear menu "Characters", the Character submenu).
    pub(crate) fn open_characters(&mut self, initial: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.chrome.menu = None;
        let store = self.roster.store.clone();
        let source = studio_core::electron_data::source_line(&self.import.state, crate::workspace::now_ms_u64());
        let reduced = self.roster.reduced_motion;
        let d = cx.new(|cx| CharactersDialog::new(store, initial, source, reduced, window, cx));
        let sub = cx.subscribe_in(&d, window, |this, _, ev: &CharactersEvent, window, cx| match ev {
            CharactersEvent::Changed(store) => {
                this.roster.store = store.clone();
                this.roster_store_changed(cx);
            }
            CharactersEvent::Close => {
                this.chrome.characters = None;
                this.composer_focus(window, cx);
                cx.notify();
            }
        });
        self.chrome.characters = Some((d, sub));
        cx.notify();
    }

    /// UI-006.
    pub(crate) fn open_about(&mut self, cx: &mut Context<Self>) {
        let source = studio_core::electron_data::source_line(&self.import.state, crate::workspace::now_ms_u64());
        self.chrome.dialog = Some(Dialog::About { source });
        cx.notify();
    }

    /// NAV-004: the gear menu, under the gear.
    pub(crate) fn open_gear_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let mut items: Vec<MenuItem> = gear_menu()
            .iter()
            .map(|e| {
                if e.is_separator() {
                    return MenuItem::Separator;
                }
                let l = e.text();
                let item = MenuItem::action(l.to_string(), l.to_string());
                match later_dialog(l) {
                    Some(why) => item.enabled(false).description(Some(why)),
                    None => item,
                }
            })
            .collect();
        // P3-M1 (PLAN Phase 3): "Connect host…" sits in the gear until the
        // Remote Hosts dialog (P3-M2) has the button.
        if let Some(i) = items.iter().position(|m| matches!(m, MenuItem::Action { label, .. } if label.as_ref() == "Remote Hosts")) {
            items.insert(i + 1, MenuItem::action("connect-host", "Connect host…").icon("server"));
        }
        // Rust-app addition (PLAN §2.4): re-copy the Electron app's data.
        let about = items.len() - 1;
        items.insert(about, MenuItem::action("reimport", "Re-import from Agent Studio (Electron)").icon("refresh-cw"));
        items.insert(about + 1, MenuItem::Separator);
        self.chrome.menu = Some(OpenMenu::new(items, at, "gear", window, cx, |this: &mut Self, _, ev, window, cx| {
            this.chrome.menu = None;
            if let MenuEvent::Chose(id) = ev {
                this.gear_action(id, window, cx);
            }
            cx.notify();
        }));
        cx.notify();
    }

    pub(crate) fn gear_action(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        match id {
            "New Agent…" => self.open_new_agent(window, cx),
            "Import Agent…" => self.open_import(None, window, cx),
            "Characters" => self.open_characters(None, window, cx),
            "Ticket Patterns" => self.open_patterns(window, cx),
            "About" => self.open_about(cx),
            "reimport" => {
                self.electron_check(true, cx);
                // D27: the SSH hosts too.
                self.hosts_import(true, cx);
            }
            "connect-host" => self.open_connect_dialog(window, cx),
            _ => {}
        }
    }

    // ── the session menu's P2-M2 items (SESS-006) ───────────────────────────

    /// The session menu for `sid` as this milestone shows it.
    pub(crate) fn session_menu_items(&self, sid: &str) -> Vec<MenuItem> {
        let Some(m) = self.sessions.iter().find(|m| m.id == sid) else { return Vec::new() };
        let busy = self.chrome.busy.contains_key(sid);
        let st = SessionMenuState { busy, pinned: self.roster.prefs.is_pinned(sid), unread: self.roster.prefs.is_unread(sid) };
        session_menu(m, &st)
            .iter()
            .map(|e| {
                if e.is_separator() {
                    return MenuItem::Separator;
                }
                match e.text() {
                    // BOARD-012 / BOARD-013 (P2-M4)
                    l @ ("Pin" | "Unpin") => MenuItem::action("pin", l.to_string()).icon("pin"),
                    l @ ("Mark as unread" | "Mark as read") => MenuItem::action("unread", l.to_string()).icon("mail"),
                    "Character" => MenuItem::submenu("Character", self.character_items(sid)),
                    "Agent settings…" => MenuItem::action("agent-settings", "Agent settings…").icon("settings"),
                    "Delete agent…" => MenuItem::action("agent-delete", "Delete agent…"),
                    // AGENT-008 / AGENT-010 (P2-M8)
                    "Export agent…" => MenuItem::action("agent-export", "Export agent…").icon("download"),
                    "Copy agent to host…" => {
                        crate::transfer::copy_item("agent-copy", "Copy agent to host…", self.can_copy(m.host.as_deref()))
                    }
                    "Rename" => MenuItem::action("rename", "Rename").icon("pencil"),
                    "Regenerate title" => MenuItem::action("regenerate", "Regenerate title").enabled(e.enabled != Some(false)),
                    "Restart session" => MenuItem::action("restart", "Restart session").enabled(e.enabled != Some(false)),
                    // SESS-010 (P2-M3)
                    l @ ("Make Controller Session" | "Remove Controller Role") => {
                        MenuItem::action("controller", l.to_string()).icon("network").enabled(e.enabled != Some(false))
                    }
                    "Delete Session" => MenuItem::action("delete", "Delete Session").icon("trash"),
                    other => MenuItem::action(other.to_string(), other.to_string()).enabled(false),
                }
            })
            .collect()
    }

    /// CHAR-003: the saved characters (radio), Generic, New / Manage.
    fn character_items(&self, sid: &str) -> Vec<MenuItem> {
        let saved = &self.roster.store.characters;
        let current = self.roster.chars.assignments.get(sid).filter(|c| self.roster.store.get(c).is_some()).cloned();
        character_menu(saved, current.as_deref())
            .iter()
            .enumerate()
            .map(|(i, e)| {
                if e.is_separator() {
                    return MenuItem::Separator;
                }
                let checked = e.checked == Some(true);
                match e.text() {
                    "Generic" => MenuItem::action("char-generic", "Generic").checked(checked).face(studio_core::characters::GENERIC_LOOK),
                    "New character…" => MenuItem::action("char-new", "New character…"),
                    "Manage characters…" => MenuItem::action("char-manage", "Manage characters…"),
                    label => {
                        let c = &saved[i];
                        MenuItem::action(format!("char:{}", c.id), label.to_string()).checked(checked).face(c.animal())
                    }
                }
            })
            .collect()
    }

    /// The P2-M2 session menu actions; false if `id` isn't one of them.
    pub(crate) fn team_menu_action(&mut self, sid: &str, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let agent = self.sessions.iter().find(|m| m.id == sid).and_then(|m| m.agent_id.clone());
        match id {
            "agent-settings" => {
                if let Some(a) = agent {
                    self.open_agent_settings(a, window, cx);
                }
            }
            "agent-delete" => {
                if let Some(a) = agent {
                    self.ask_delete_agent(a, window, cx);
                }
            }
            "agent-export" | "agent-copy" => {
                let host = self.sessions.iter().find(|m| m.id == sid).and_then(|m| m.host.clone());
                if let Some(a) = agent {
                    let t = AgentTarget { id: a, host };
                    if id == "agent-export" {
                        self.open_export(t, window, cx);
                    } else {
                        self.open_copy(t, window, cx);
                    }
                }
            }
            "char-generic" => self.assign_character(sid, None, cx),
            "char-new" => {
                let c = Character {
                    id: new_character_id(crate::workspace::now_ms_u64(), rand_u64()),
                    look: random_look(rand_u64()).into(),
                    ..Default::default()
                };
                let cid = self.roster.store.add_character(c);
                self.assign_character(sid, Some(cid.clone()), cx);
                self.open_characters(Some(cid), window, cx);
            }
            "char-manage" => {
                let current = self.roster.store.assignments.get(sid).cloned();
                self.open_characters(current, window, cx);
            }
            other => match other.strip_prefix("char:") {
                Some(cid) => self.assign_character(sid, Some(cid.to_string()), cx),
                None => return false,
            },
        }
        true
    }

    /// CHAR-003: assign (None = back to Generic), saved at once.
    pub(crate) fn assign_character(&mut self, sid: &str, cid: Option<String>, cx: &mut Context<Self>) {
        self.roster.store.assign(sid, cid.as_deref());
        self.roster_store_changed(cx);
    }

    /// ROSTER-007 (part): a not-running agent's right-click menu.
    pub(crate) fn open_agent_row_menu(&mut self, agent_id: String, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let can_copy = self.can_copy(None);
        let items = agent_row_menu()
            .iter()
            .map(|e| match e.text() {
                _ if e.is_separator() => MenuItem::Separator,
                "Agent settings…" => MenuItem::action("agent-settings", "Agent settings…").icon("settings"),
                "Export…" => MenuItem::action("agent-export", "Export…").icon("download"),
                "Copy to host…" => crate::transfer::copy_item("agent-copy", "Copy to host…", can_copy),
                l => MenuItem::action("agent-delete", l.to_string()),
            })
            .collect();
        self.chrome.menu =
            Some(OpenMenu::new(items, at, format!("agent:{agent_id}"), window, cx, |this: &mut Self, tag, ev, window, cx| {
                this.chrome.menu = None;
                let id = tag.trim_start_matches("agent:").to_string();
                if let MenuEvent::Chose(x) = ev {
                    match x.as_ref() {
                        "agent-settings" => this.open_agent_settings(id, window, cx),
                        "agent-delete" => this.ask_delete_agent(id, window, cx),
                        "agent-export" => this.open_export(AgentTarget { id, host: None }, window, cx),
                        "agent-copy" => this.open_copy(AgentTarget { id, host: None }, window, cx),
                        _ => {}
                    }
                }
                cx.notify();
            }));
        cx.notify();
    }

    /// ROSTER-005 / AGENT-009: the Team header's "…" menu.
    pub(crate) fn open_team_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let items = team_menu()
            .iter()
            .map(|e| match e.text() {
                "New agent…" => MenuItem::action("team-new", "New agent…").icon("plus"),
                l => MenuItem::action("team-import", l.to_string()).icon("upload"),
            })
            .collect();
        self.chrome.menu = Some(OpenMenu::new(items, at, "team", window, cx, |this: &mut Self, _, ev, window, cx| {
            this.chrome.menu = None;
            if let MenuEvent::Chose(x) = ev {
                match x.as_ref() {
                    "team-new" => this.open_new_agent(window, cx),
                    "team-import" => this.open_import(None, window, cx),
                    _ => {}
                }
            }
            cx.notify();
        }));
        cx.notify();
    }

    // ── P2-M8: export / import / copy to host ───────────────────────────────

    /// The hosts the app can reach (only this computer until Phase 3).
    pub(crate) fn hosts(&self) -> Hosts {
        Hosts { local: self.client.clone(), remotes: Vec::new(), copy_to_self: self.chrome.copy_to_self }
    }

    /// Whether "Copy to host…" has anywhere to go for an agent on `host`.
    pub(crate) fn can_copy(&self, host: Option<&str>) -> bool {
        !self.hosts().copy_targets(host).is_empty()
    }

    /// AGENT-008.
    pub(crate) fn open_export(&mut self, t: AgentTarget, window: &mut Window, cx: &mut Context<Self>) {
        self.chrome.menu = None;
        self.chrome.agent_dialog = None;
        let (hosts, sessions, app) = (self.hosts(), self.sessions.clone(), crate::transfer::app_data(&self.roster.store, &t));
        let d = cx.new(|cx| ExportDialog::new(t, &hosts, sessions, app, window, cx));
        #[cfg(feature = "screenshot")]
        d.update(cx, |d, _| d.hits = Some(self.roster.hits.clone()));
        let sub = cx.subscribe_in(&d, window, |this, _, ev: &ExportEvent, window, cx| match ev {
            ExportEvent::Close => {
                this.chrome.export_dialog = None;
                this.composer_focus(window, cx);
                cx.notify();
            }
        });
        self.chrome.export_dialog = Some((d, sub));
        cx.notify();
    }

    /// AGENT-009 (`file` = Some skips the open-file dialog: the probe).
    pub(crate) fn open_import(&mut self, file: Option<std::path::PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_transfer(None, file, window, cx);
    }

    /// AGENT-010.
    pub(crate) fn open_copy(&mut self, t: AgentTarget, window: &mut Window, cx: &mut Context<Self>) {
        self.open_transfer(Some(t), None, window, cx);
    }

    fn open_transfer(&mut self, copy: Option<AgentTarget>, file: Option<std::path::PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        self.chrome.menu = None;
        self.chrome.agent_dialog = None;
        let app = copy.as_ref().and_then(|t| crate::transfer::app_data(&self.roster.store, t));
        let (hosts, sessions) = (self.hosts(), self.sessions.clone());
        let d = cx.new(|cx| ImportDialog::new(copy, hosts, sessions, app, file, window, cx));
        #[cfg(feature = "screenshot")]
        d.update(cx, |d, _| d.hits = Some(self.roster.hits.clone()));
        let sub = cx.subscribe_in(&d, window, |this, _, ev: &ImportEvent, window, cx| this.on_import(ev, window, cx));
        self.chrome.import_dialog = Some((d, sub));
        cx.notify();
    }

    fn on_import(&mut self, ev: &ImportEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            // The face, linked to the new agent; the Team section lists it.
            ImportEvent::Imported { character } => {
                self.roster.store.add_character((**character).clone());
                self.roster_store_changed(cx);
                self.refresh_agents(cx);
            }
            ImportEvent::Finish { open, delete_original } => {
                self.chrome.import_dialog = None;
                if let Some(c) = open {
                    self.open_agent(c, cx);
                }
                // The usual delete confirmation for the original (unticked by default).
                if let Some(t) = delete_original {
                    self.ask_delete_agent(t.id.clone(), window, cx);
                } else if open.is_none() {
                    self.composer_focus(window, cx);
                }
            }
            ImportEvent::Close => {
                self.chrome.import_dialog = None;
                self.composer_focus(window, cx);
            }
        }
        cx.notify();
    }

    /// The session list changed: the busy checks follow it.
    pub(crate) fn transfer_sessions_changed(&mut self, cx: &mut Context<Self>) {
        let s = self.sessions.clone();
        if let Some((d, _)) = &self.chrome.export_dialog {
            let s = s.clone();
            d.update(cx, |d, cx| {
                d.sessions = s;
                cx.notify();
            });
        }
        if let Some((d, _)) = &self.chrome.import_dialog {
            d.update(cx, |d, _| d.sessions = s);
        }
    }

    // ── dialog events ────────────────────────────────────────────────────────

    fn on_agent_dialog(&mut self, ev: &AgentDialogEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            // AGENT-001: a character with the name / role / face, linked to the
            // agent and assigned to its front chat; then the chat opens.
            AgentDialogEvent::Created { agent, session, name, role, look } => {
                let c = Character {
                    id: new_character_id(crate::workspace::now_ms_u64(), rand_u64()),
                    name: name.clone(),
                    role: role.clone(),
                    look: (*look).into(),
                    agent: Some(AgentRef { id: agent.id.clone(), host: None }),
                    ..Default::default()
                };
                let cid = self.roster.store.add_character(c);
                self.roster.store.assign(&session.id, Some(&cid));
                self.roster_store_changed(cx);
                self.chrome.agent_dialog = None;
                self.refresh_agents(cx);
                self.named = true;
                self.select(session.id.clone(), window, cx);
            }
            // AGENT-004: saved → its idle sessions restart to pick it up.
            AgentDialogEvent::Saved { restart } => {
                self.chrome.agent_dialog = None;
                for sid in restart {
                    self.restart_session(sid.clone(), cx);
                }
                self.refresh_agents(cx);
                self.composer_focus(window, cx);
            }
            AgentDialogEvent::AskDelete { id } => self.ask_delete_agent(id.clone(), window, cx),
            // "Move to another host" (AGENT-008 / AGENT-010).
            AgentDialogEvent::Export { id } => self.open_export(AgentTarget { id: id.clone(), host: None }, window, cx),
            AgentDialogEvent::Copy { id } => self.open_copy(AgentTarget { id: id.clone(), host: None }, window, cx),
            AgentDialogEvent::SignIn(account) => self.open_login((**account).clone(), window, cx),
            AgentDialogEvent::Close => {
                self.chrome.agent_dialog = None;
                self.composer_focus(window, cx);
            }
        }
        cx.notify();
    }

    fn on_delete_agent(&mut self, ev: &DeleteAgentEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let DeleteAgentEvent::Removed { id } = ev {
            // Its character(s) leave the team; its sessions drop out of the
            // pushed session list (which closes the open chat).
            self.roster.store.remove_agent(id, None);
            self.roster_store_changed(cx);
            if self.chrome.agent_dialog.as_ref().is_some_and(|(d, _)| d.read(cx).mode == AgentMode::Settings { id: id.clone() }) {
                self.chrome.agent_dialog = None;
            }
            self.refresh_agents(cx);
        }
        self.chrome.delete_dialog = None;
        self.composer_focus(window, cx);
        cx.notify();
    }

    /// The topmost P2-M2 dialog, for the modal layer.
    pub(crate) fn render_team_modal(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (view, cancel): (AnyElement, fn(&mut Workspace, &mut Context<Workspace>)) = if let Some((d, _)) = &self.chrome.login {
            // ACCT-003: an outside click doesn't close it (Done does).
            (d.clone().into_any_element(), |_, _| {})
        } else if let Some((d, _)) = &self.chrome.delete_dialog {
            (d.clone().into_any_element(), |this, cx| {
                if let Some(d) = this.chrome.delete_dialog.as_ref().map(|(d, _)| d.clone()) {
                    d.update(cx, |d, cx| d.cancel(cx));
                }
            })
        } else if let Some((d, _)) = &self.chrome.import_dialog {
            (d.clone().into_any_element(), |this, cx| {
                if let Some(d) = this.chrome.import_dialog.as_ref().map(|(d, _)| d.clone()) {
                    d.update(cx, |d, cx| d.cancel(cx));
                }
            })
        } else if let Some((d, _)) = &self.chrome.export_dialog {
            (d.clone().into_any_element(), |this, cx| {
                if let Some(d) = this.chrome.export_dialog.as_ref().map(|(d, _)| d.clone()) {
                    d.update(cx, |d, cx| d.cancel(cx));
                }
            })
        } else if let Some((d, _)) = &self.chrome.agent_dialog {
            (d.clone().into_any_element(), |this, cx| {
                if let Some(d) = this.chrome.agent_dialog.as_ref().map(|(d, _)| d.clone()) {
                    d.update(cx, |d, cx| d.cancel(cx));
                }
            })
        } else if let Some((d, _)) = &self.chrome.characters {
            (d.clone().into_any_element(), |this, cx| {
                this.chrome.characters = None;
                cx.notify();
            })
        } else if let Some((d, _)) = &self.links.patterns {
            // TAG-005: Escape / backdrop / Done close it.
            (d.clone().into_any_element(), |this, cx| {
                this.links.patterns = None;
                cx.notify();
            })
        } else if let Some((d, _)) = &self.links.dialog {
            // LINK-002: Escape / × / backdrop close it.
            (d.clone().into_any_element(), |this, cx| {
                this.links.dialog = None;
                cx.notify();
            })
        } else {
            return None;
        };
        Some(
            div()
                .id("team-overlay")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::rgba(0x0000_0066))
                .occlude()
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| cancel(this, cx)))
                .child(view)
                .into_any_element(),
        )
    }

    /// Screenshot helper (P2-M2): `mode` = new-agent | settings | delete |
    /// characters | char-menu | gear | about. Mia's front chat is open.
    #[cfg(feature = "screenshot")]
    pub fn demo_p2m2(&mut self, mode: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.demo_p2("team", window, cx);
        let mia = self.roster.agents.iter().find(|a| a.name == crate::workspace::TEAM_AGENT).map(|a| a.id.clone());
        let open = self.chrome.agent_dialog.is_some() || self.chrome.characters.is_some() || self.chrome.delete_dialog.is_some();
        if open || self.chrome.menu.is_some() || self.chrome.dialog.is_some() {
            return;
        }
        match mode {
            "new-agent" => {
                self.open_new_agent(window, cx);
                if let Some((d, _)) = &self.chrome.agent_dialog {
                    d.update(cx, |d, cx| {
                        d.name.update(cx, |s, cx| s.set_value("Ticket Assistant", window, cx));
                        d.role.update(cx, |s, cx| s.set_value("works through Clachan tickets and opens PRs", window, cx));
                        d.add_folder("/Users/me/projects/agent-studio/", cx);
                        d.set_gh(true, cx);
                    });
                }
            }
            "settings" => {
                if let Some(id) = mia {
                    self.open_agent_settings(id, window, cx);
                }
            }
            "delete" => {
                if let Some(id) = mia {
                    self.ask_delete_agent(id, window, cx);
                }
            }
            "characters" => {
                let first = self.roster.store.characters.first().map(|c| c.id.clone());
                self.open_characters(first, window, cx);
            }
            "char-menu" => {
                if let Some(sid) = self.selected.clone() {
                    self.open_session_menu(sid, gpui::point(gpui::px(420.), gpui::px(40.)), window, cx);
                    if let Some(m) = &self.chrome.menu {
                        m.menu.update(cx, |m, cx| m.open_first_submenu(cx));
                    }
                }
            }
            "gear" => self.open_gear_menu(gpui::point(gpui::px(60.), gpui::px(700.)), window, cx),
            "about" => self.open_about(cx),
            _ => {}
        }
        cx.notify();
    }

    // ── the Electron import at runtime (PLAN D10) ───────────────────────────

    /// Check the Electron data again: import if it changed (or always, `force`),
    /// then reload the stores it writes.
    pub(crate) fn electron_check(&mut self, force: bool, cx: &mut Context<Self>) {
        let (Some(data), Some(electron)) = (self.import.data_dir.clone(), self.import.electron.clone()) else { return };
        // Pending writes first, so the merge starts from what's on screen.
        self.flush_prefs_now();
        self.links.save_now();
        self.import.stamp = crate::import::stamp(&electron);
        match import_files(&data, &electron, force) {
            Outcome::Imported(report) => {
                self.import.state = crate::import::load_state(&data);
                self.reload_imported_stores(cx);
                self.theme_reload(cx);
                let text = format!("Imported from Agent Studio (Electron): {}", report.summary());
                self.chrome.toast(crate::chrome::ToastKind::Info, text, None, cx);
            }
            Outcome::NoSource if force => self.chrome.toast(
                crate::chrome::ToastKind::Warn,
                format!("No Agent Studio (Electron) data in {}", electron.display()),
                None,
                cx,
            ),
            Outcome::Unchanged if force => {}
            Outcome::Failed(e) => {
                eprintln!("[import] failed: {e}");
                if force {
                    self.chrome.toast(crate::chrome::ToastKind::Warn, format!("Couldn't read the Electron app's data: {e}"), None, cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    /// Re-read the files an import may have changed.
    fn reload_imported_stores(&mut self, cx: &mut Context<Self>) {
        let Some(data) = self.import.data_dir.clone() else { return };
        let text = |f: &str| std::fs::read_to_string(data.join(f)).ok();
        if let Some(t) = text(crate::import::CHARACTERS_FILE) {
            self.roster.store = studio_core::characters::CharacterStore::from_json(&t);
        }
        if let Some(t) = text(crate::import::PREFS_FILE) {
            self.roster.prefs = studio_core::view_prefs::ViewPrefs::from_json(&t);
        }
        self.reload_bookmarks(text(crate::import::BOOKMARKS_FILE), cx);
        self.links.reload();
        self.links_sync(cx);
        if let Some(t) = text(crate::import::RECENT_FILE) {
            if let Ok(r) = serde_json::from_str(&t) {
                self.set_recent_commands(r, cx);
            }
        }
        let sessions = self.sessions.clone();
        self.roster.rebuild_chars(&sessions);
        if let Some(d) = self.chrome.characters.as_ref().map(|(d, _)| d.clone()) {
            let store = self.roster.store.clone();
            d.update(cx, |d, cx| {
                d.store = store;
                cx.notify();
            });
        }
    }

    /// Poll the source for changes every `import::POLL`.
    pub(crate) fn start_import_poll(&mut self, cx: &mut Context<Self>) {
        let Some(electron) = self.import.electron.clone() else { return };
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(crate::import::POLL).await;
            let e = electron.clone();
            let now = cx.background_executor().spawn(async move { crate::import::stamp(&e) }).await;
            let r = this.update(cx, |this, cx| {
                if now.is_some() && now != this.import.stamp {
                    this.electron_check(false, cx);
                }
            });
            if r.is_err() {
                break;
            }
        })
        .detach();
    }
}
