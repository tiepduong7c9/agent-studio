//! P2-M8: moving agents between hosts (AGENT-008 Export, AGENT-009 Import,
//! AGENT-010 Copy to host) — Electron's `AgentTransferDialog.tsx`. What the
//! dialogs show and decide is `studio_core::transfer` (fixture
//! `agent-transfer.json`); the archive's transport is
//! `engine_client::transfer`. Each dialog is its own view, does its engine and
//! file work on the background executor and tells the workspace what
//! happened through an event.
//!
//! Hosts: the app knows only this computer until SSH (Phase 3), so Copy has
//! no target yet; the flow works over [`Hosts`], which Phase 3 fills.

use crate::agents::{field_box, help, input, modal_shell, primary, rand_u64};
use crate::workspace::button;
use engine_client::api::{AgentInfo, ClaudeAccount, SessionMeta};
use engine_client::transfer::{copy_temp_file, download_export, stage, Staged};
use engine_client::Client;
use gpui::{
    div, prelude::*, px, rgb, App, Context, Entity, EventEmitter, FocusHandle, FontWeight, PathPromptOptions, SharedString, Subscription,
    Window,
};
use gpui_component::input::{Enter, Escape, TextareaState};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use studio_core::agents::{self as agents_logic, ADD_ACCOUNT};
use studio_core::characters::{random_look, AgentRef, Character};
use studio_core::motion::STILL;
use studio_core::transfer::{self as logic, FolderRow, Phase};
use ui::assets::icon;
use ui::menu::{MenuEvent, MenuItem, OpenMenu};
use ui::theme::*;

/// An agent on a host (None = this computer).
#[derive(Clone, Debug, PartialEq)]
pub struct AgentTarget {
    pub id: String,
    pub host: Option<String>,
}

/// The engine connections the app has: this computer's, plus SSH hosts'
/// from Phase 3 on.
#[derive(Clone)]
pub struct Hosts {
    pub local: Client,
    pub remotes: Vec<(String, Client)>,
    /// Probe only: offer this computer as a Copy target too, so the whole
    /// Copy flow runs against the one sandboxed daemon.
    pub copy_to_self: bool,
}

impl Hosts {
    pub fn client(&self, host: Option<&str>) -> Option<Client> {
        match host {
            None => Some(self.local.clone()),
            Some(h) => self.remotes.iter().find(|(n, _)| n == h).map(|(_, c)| c.clone()),
        }
    }

    fn remote_names(&self) -> Vec<String> {
        self.remotes.iter().map(|(n, _)| n.clone()).collect()
    }

    /// Where an agent on `source` can be copied.
    pub fn copy_targets(&self, source: Option<&str>) -> Vec<Option<String>> {
        let mut t = logic::copy_targets(source, &self.remote_names());
        if self.copy_to_self && !t.iter().any(|h| h.as_deref() == source) {
            t.insert(0, source.map(str::to_string));
        }
        t
    }

    /// Import targets: this computer, then every SSH host.
    fn import_targets(&self) -> Vec<Option<String>> {
        std::iter::once(None).chain(self.remote_names().into_iter().map(Some)).collect()
    }
}

/// The app data an archive carries: the agent's character (face).
pub fn app_data(store: &studio_core::characters::CharacterStore, t: &AgentTarget) -> Option<Value> {
    let c = store.characters.iter().find(|c| c.agent.as_ref().is_some_and(|a| a.id == t.id && a.host == t.host));
    logic::app_data(c)
}

fn title(text: impl Into<SharedString>) -> gpui::Div {
    div().text_size(px(15.)).font_weight(FontWeight::BOLD).child(text.into())
}

fn label(text: &str) -> gpui::Div {
    div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(TEXT())).child(text.to_string())
}

fn error_line(text: &str) -> gpui::Div {
    div().px_2().py_1().rounded_md().bg(rgb(ERROR_BG())).text_size(px(12.)).text_color(rgb(RED())).child(text.to_string())
}

fn mono(text: impl Into<SharedString>) -> gpui::Div {
    div().font_family(ui::markdown_view::MONO).text_size(px(12.)).child(text.into())
}

fn check(id: &'static str, on: bool, text: &str, help_text: &str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_start()
        .gap_2()
        .cursor_pointer()
        .child(icon(if on { "square-check" } else { "square" }, px(15.), rgb(if on { ACCENT() } else { DIM() })))
        .child(
            div()
                .flex()
                .flex_wrap()
                .text_size(px(12.5))
                .child(text.to_string())
                .child(div().text_size(px(11.5)).text_color(rgb(DIM())).child(help_text.to_string())),
        )
}

fn find_agent(c: &Client, id: &str) -> Result<Option<AgentInfo>, String> {
    c.list_agents().map(|l| l.into_iter().find(|a| a.id == id)).map_err(|e| logic::transfer_error(&e.message))
}

// ── Export (AGENT-008) ───────────────────────────────────────────────────────

pub enum ExportEvent {
    Close,
}

impl EventEmitter<ExportEvent> for ExportDialog {}

pub struct ExportDialog {
    pub target: AgentTarget,
    client: Option<Client>,
    focus: FocusHandle,
    pub agent: Option<AgentInfo>,
    pub lookup_error: Option<String>,
    pub history: bool,
    pub busy: bool,
    pub error: Option<String>,
    /// Saved: path, size, what was left out.
    pub done: Option<(PathBuf, u64, Vec<String>)>,
    pub show_skipped: bool,
    pub sessions: Vec<SessionMeta>,
    app: Option<Value>,
    pub hits: Option<crate::roster::Hits>,
}

impl ExportDialog {
    pub fn new(
        target: AgentTarget,
        hosts: &Hosts,
        sessions: Vec<SessionMeta>,
        app: Option<Value>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let client = hosts.client(target.host.as_deref());
        let mut d = ExportDialog {
            target,
            client,
            focus,
            agent: None,
            lookup_error: None,
            history: true,
            busy: false,
            error: None,
            done: None,
            show_skipped: false,
            sessions,
            app,
            hits: None,
        };
        d.lookup(cx);
        d
    }

    fn lookup(&mut self, cx: &mut Context<Self>) {
        let Some(c) = self.client.clone() else {
            self.lookup_error = Some(logic::NOT_FOUND.into());
            return;
        };
        let id = self.target.id.clone();
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { find_agent(&c, &id) }).await;
            let _ = this.update(cx, |this, cx| {
                match r {
                    Ok(Some(a)) => this.agent = Some(a),
                    Ok(None) => this.lookup_error = Some(logic::NOT_FOUND.into()),
                    Err(e) => this.lookup_error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// "<name> is busy (…)" while one of its sessions works or waits.
    pub fn busy_now(&self) -> Option<String> {
        let a = self.agent.as_ref()?;
        logic::busy_reason(&a.id, &a.name, self.target.host.as_deref(), &self.sessions)
    }

    pub fn can_export(&self) -> bool {
        self.agent.is_some() && !self.busy && self.busy_now().is_none() && self.done.is_none()
    }

    pub fn texts(&self) -> logic::ExportTexts {
        let done = self.done.as_ref().map(|(p, s, _)| (p.to_str().unwrap_or_default(), *s));
        let mut t = logic::export_texts(self.agent.as_ref().map(|a| a.name.as_str()), self.target.host.as_deref(), done);
        if let Some((p, _, _)) = &self.done {
            // A path that isn't UTF-8 still shows.
            if p.to_str().is_none() {
                t.detail = t.detail.replacen("Saved to  (", &format!("Saved to {} (", p.display()), 1);
            }
        }
        t
    }

    /// Export… : where to save, then stream the archive there.
    pub fn choose_and_export(&mut self, cx: &mut Context<Self>) {
        if !self.can_export() {
            return;
        }
        let name = logic::export_file_name(&self.agent.as_ref().map(|a| a.name.clone()).unwrap_or_default());
        let dir = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let rx = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else { return };
            let _ = this.update(cx, |this, cx| this.export_to(path, cx));
        })
        .detach();
    }

    /// Stream the archive into `path` (the probe calls this directly).
    pub fn export_to(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !self.can_export() {
            return;
        }
        let Some(c) = self.client.clone() else { return };
        self.busy = true;
        self.error = None;
        let (id, history, app) = (self.target.id.clone(), self.history, self.app.clone());
        let label = self.target.host.clone();
        cx.spawn(async move |this, cx| {
            let dest = path.clone();
            let r = cx
                .background_executor()
                .spawn(async move { download_export(&c, &id, history, label.as_deref(), app.as_ref(), &dest, |_, _| {}) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match r {
                    Ok(res) => {
                        eprintln!("[transfer] exported {} ({} bytes)", path.display(), res.size);
                        this.done = Some((path, res.size, res.skipped));
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn set_history(&mut self, on: bool, cx: &mut Context<Self>) {
        if !self.busy {
            self.history = on;
            cx.notify();
        }
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if !self.busy {
            cx.emit(ExportEvent::Close);
        }
    }
}

impl Render for ExportDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.texts();
        let busy = self.busy;
        let mut body = modal_shell("export-dialog", 520.)
            .track_focus(&self.focus)
            .capture_action(cx.listener(|this, _: &Escape, _, cx| {
                cx.stop_propagation();
                this.cancel(cx);
            }))
            .on_action(cx.listener(|this, _: &crate::chrome::DialogCancel, _, cx| this.cancel(cx)))
            .child(title(t.title));
        if let Some((_, _, skipped)) = &self.done {
            body = body.child(help(t.detail));
            if !skipped.is_empty() {
                let open = self.show_skipped;
                body = body.child(
                    div()
                        .id("transfer-skipped")
                        .flex()
                        .items_center()
                        .gap_1()
                        .cursor_pointer()
                        .text_size(px(12.))
                        .child(icon(if open { "chevron-down" } else { "chevron-right" }, px(12.), rgb(DIM())))
                        .child(format!("Left out ({})", skipped.len()))
                        .children(crate::roster::hit_el(self.hits.as_ref(), "transfer-skipped".into()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_skipped = !this.show_skipped;
                            cx.notify();
                        })),
                );
                if open {
                    let mut list = div().flex().flex_col().gap(px(2.)).pl_4();
                    for s in skipped {
                        let r = logic::skipped_row(s);
                        list = list.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_1()
                                .text_size(px(11.5))
                                .child(mono(r.path))
                                .when(!r.why.is_empty(), |d| d.child(div().text_color(rgb(DIM())).child(format!("— {}", r.why)))),
                        );
                    }
                    body = body.child(list);
                }
            }
            body = body.child(
                div().flex().justify_end().child(
                    primary("transfer-done", "Done", true, false)
                        .children(crate::roster::hit_el(self.hits.as_ref(), "transfer-done".into()))
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(ExportEvent::Close))),
                ),
            );
            return div().child(body);
        }
        let history = self.history;
        body = body.child(help(t.detail)).child(help(logic::WHAT_MOVES)).child(
            check("transfer-history", history, logic::HISTORY_LABEL, logic::HISTORY_HELP)
                .when(busy, |d| d.opacity(0.6))
                .children(crate::roster::hit_el(self.hits.as_ref(), "transfer-history".into()))
                .on_click(cx.listener(move |this, _, _, cx| this.set_history(!history, cx))),
        );
        if let Some(e) = self.lookup_error.clone().or_else(|| self.error.clone()).or_else(|| self.busy_now()) {
            body = body.child(error_line(&e));
        }
        let can = self.can_export();
        body = body.child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    button("transfer-cancel", "Cancel", if busy { FAINT() } else { DIM() })
                        .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                )
                .child(
                    primary("transfer-export", if busy { "Exporting…" } else { "Export…" }, can, false)
                        .children(crate::roster::hit_el(self.hits.as_ref(), "transfer-export".into()))
                        .on_click(cx.listener(|this, _, _, cx| this.choose_and_export(cx))),
                ),
        );
        div().child(body)
    }
}

// ── Import (AGENT-009) and Copy to host (AGENT-010) ─────────────────────────

pub enum ImportEvent {
    /// Imported: the workspace re-creates the character linked to the new agent.
    Imported {
        character: Box<Character>,
    },
    /// Done / Open its chat (and, after a Copy, maybe delete the original).
    Finish {
        open: Option<Box<Character>>,
        delete_original: Option<AgentTarget>,
    },
    Close,
}

impl EventEmitter<ImportEvent> for ImportDialog {}

/// The archive the dialog works from: the user's file, or Copy's temp file.
struct Source {
    file: PathBuf,
    temp: bool,
    /// The picked file's name (Import only).
    name: Option<String>,
}

pub struct ImportDialog {
    pub copy_from: Option<AgentTarget>,
    hosts: Hosts,
    focus: FocusHandle,
    /// Copy: the original as its host lists it.
    pub original: Option<AgentInfo>,
    source: Option<Source>,
    pub targets: Vec<Option<String>>,
    pub host: Option<String>,
    /// Host → token of the copy staged there (closed when the dialog goes).
    staged_tokens: HashMap<Option<String>, String>,
    pub stage: Option<Staged>,
    pub phase: Phase,
    pub error: Option<String>,
    pub name: Entity<TextareaState>,
    pub accounts: Vec<ClaudeAccount>,
    pub account_id: Option<String>,
    pub allow_gh: bool,
    pub rows: Vec<FolderRow>,
    row_inputs: Vec<Entity<TextareaState>>,
    pub delete_original: bool,
    /// Imported: the agent and the character made for it.
    pub done: Option<(AgentInfo, Character)>,
    pub sessions: Vec<SessionMeta>,
    /// Bumped per staging: a late answer for another host is dropped.
    gen: u64,
    /// The suggested name, to put in the fields on the next render.
    fill: Option<String>,
    menu: Option<OpenMenu>,
    pub hits: Option<crate::roster::Hits>,
    _subs: Vec<Subscription>,
}

impl ImportDialog {
    /// `file` = Some: import that file (the probe); None with no `copy_from`:
    /// the open-file dialog first.
    pub fn new(
        copy_from: Option<AgentTarget>,
        hosts: Hosts,
        sessions: Vec<SessionMeta>,
        app: Option<Value>,
        file: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = input(window, cx, "Name");
        let subs = vec![cx.observe(&name, |_, _, cx| cx.notify())];
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let targets = match &copy_from {
            Some(t) => hosts.copy_targets(t.host.as_deref()),
            None => hosts.import_targets(),
        };
        let host = targets.first().cloned().flatten();
        let mut d = ImportDialog {
            copy_from,
            hosts,
            focus,
            original: None,
            source: None,
            targets,
            host,
            staged_tokens: HashMap::new(),
            stage: None,
            phase: Phase::Source,
            error: None,
            name,
            accounts: Vec::new(),
            account_id: None,
            allow_gh: false,
            rows: Vec::new(),
            row_inputs: Vec::new(),
            delete_original: false,
            done: None,
            sessions,
            gen: 0,
            fill: None,
            menu: None,
            hits: None,
            _subs: subs,
        };
        match (d.copy_from.clone(), file) {
            (None, Some(f)) => d.take_file(f, cx),
            (None, None) => d.pick_file(cx),
            (Some(t), _) => d.export_original(t, app, cx),
        }
        d
    }

    fn copying(&self) -> bool {
        self.copy_from.is_some()
    }

    /// 1a. Import: the open-file dialog; Cancel there closes this dialog.
    fn pick_file(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Import".into()) });
        cx.spawn(async move |this, cx| {
            let picked = match rx.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let _ = this.update(cx, |this, cx| match picked {
                Some(p) => this.take_file(p, cx),
                None => cx.emit(ImportEvent::Close),
            });
        })
        .detach();
    }

    fn take_file(&mut self, file: PathBuf, cx: &mut Context<Self>) {
        let name = file.file_name().map(|n| n.to_string_lossy().to_string());
        self.source = Some(Source { file, temp: false, name });
        self.stage_on_host(cx);
    }

    /// 1b. Copy: the original exported to a temp file (history always included).
    fn export_original(&mut self, t: AgentTarget, app: Option<Value>, cx: &mut Context<Self>) {
        let Some(c) = self.hosts.client(t.host.as_deref()) else {
            self.error = Some(logic::NOT_FOUND.into());
            self.phase = Phase::Form;
            return;
        };
        let sessions = self.sessions.clone();
        let no_target = self.targets.is_empty();
        cx.spawn(async move |this, cx| {
            let (id, host) = (t.id.clone(), t.host.clone());
            let r = cx
                .background_executor()
                .spawn(async move {
                    let a = find_agent(&c, &id)?.ok_or_else(|| logic::NOT_FOUND.to_string())?;
                    if let Some(why) = logic::busy_reason(&a.id, &a.name, host.as_deref(), &sessions) {
                        return Ok((a, Err(why)));
                    }
                    if no_target {
                        return Ok((a, Err(logic::NO_OTHER_HOST.to_string())));
                    }
                    let file = copy_temp_file(rand_u64());
                    let label = host.clone();
                    let r = download_export(&c, &id, true, label.as_deref(), app.as_ref(), &file, |_, _| {}).map(|_| file);
                    Ok::<_, String>((a, r))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match r {
                    Ok((a, Ok(file))) => {
                        this.original = Some(a);
                        this.source = Some(Source { file, temp: true, name: None });
                        this.stage_on_host(cx);
                    }
                    Ok((a, Err(e))) => {
                        this.original = Some(a);
                        this.error = Some(e);
                        this.phase = Phase::Form;
                    }
                    Err(e) => {
                        this.error = Some(e);
                        this.phase = Phase::Form;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 2. Upload to the target host and preview there (again on every host change).
    fn stage_on_host(&mut self, cx: &mut Context<Self>) {
        let Some(src) = self.source.as_ref() else { return };
        let host = self.host.clone();
        let Some(c) = self.hosts.client(host.as_deref()) else {
            self.error = Some(logic::NOT_FOUND.into());
            self.phase = Phase::Form;
            return;
        };
        self.gen += 1;
        let gen = self.gen;
        self.phase = Phase::Staging;
        self.error = None;
        self.stage = None;
        let file = src.file.clone();
        let old = self.staged_tokens.remove(&host);
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_executor()
                .spawn(async move {
                    if let Some(t) = old {
                        let _ = c.close_transfer(&t);
                    }
                    let st = stage(&c, &file)?;
                    // Older engines have no accounts: an empty list (ACCT-001).
                    Ok::<_, String>((st, c.list_accounts().unwrap_or_default()))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.gen != gen {
                    // Another host was picked meanwhile: drop this copy.
                    if let (Ok((st, _)), Some(c)) = (&r, this.hosts.client(host.as_deref())) {
                        let token = st.token.clone();
                        std::thread::spawn(move || {
                            let _ = c.close_transfer(&token);
                        });
                    }
                    return;
                }
                match r {
                    Ok((st, accounts)) => this.take_stage(host, st, accounts, cx),
                    Err(e) => {
                        this.error = Some(e);
                        this.phase = Phase::Form;
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn take_stage(&mut self, host: Option<String>, st: Staged, accounts: Vec<ClaudeAccount>, cx: &mut Context<Self>) {
        self.staged_tokens.insert(host, st.token.clone());
        self.accounts = accounts;
        self.account_id = st.preview.account_match.clone();
        self.allow_gh = st.preview.manifest.agent.allow_gh;
        self.rows = logic::folder_rows(&st.preview.folders);
        // The fields are filled on the next render (it has the window).
        self.fill = Some(st.preview.suggested_name.clone());
        self.row_inputs.clear();
        self._subs.truncate(1);
        self.stage = Some(st);
        self.phase = Phase::Form;
        cx.notify();
    }

    /// After staging: the name and one field per folder row.
    fn apply_fill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.fill.take() else { return };
        self.name.update(cx, |s, cx| s.set_value(name, window, cx));
        let rows = self.rows.clone();
        self.row_inputs = rows
            .iter()
            .map(|r| {
                let e = input(window, cx, "Folder");
                let t = r.target.clone();
                e.update(cx, |s, cx| s.set_value(t, window, cx));
                e
            })
            .collect();
        let subs: Vec<Subscription> = self.row_inputs.iter().map(|e| cx.observe(e, |_, _, cx| cx.notify())).collect();
        self._subs.extend(subs);
    }

    /// The rows with the targets as typed.
    pub fn rows_now(&self, cx: &App) -> Vec<FolderRow> {
        self.rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let target = self.row_inputs.get(i).map_or(r.target.clone(), |e| e.read(cx).value().to_string());
                FolderRow { target, ..r.clone() }
            })
            .collect()
    }

    pub fn name_now(&self, cx: &App) -> String {
        self.name.read(cx).value().to_string()
    }

    /// Why Import is disabled ([] = ready).
    pub fn blockers(&self, cx: &App) -> Vec<String> {
        match &self.stage {
            Some(st) => logic::import_blockers(&self.name_now(cx), &st.taken_names, &self.rows_now(cx)),
            None => Vec::new(),
        }
    }

    pub fn can_import(&self, cx: &App) -> bool {
        self.stage.is_some() && !self.phase.busy() && self.blockers(cx).is_empty()
    }

    /// Probe / typed edits: set a row's target.
    #[cfg(feature = "screenshot")]
    pub fn set_row_target(&mut self, i: usize, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(e) = self.row_inputs.get(i).cloned() {
            let t = text.to_string();
            e.update(cx, |s, cx| s.set_value(t, window, cx));
        }
        cx.notify();
    }

    pub fn toggle_row(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.phase.busy() {
            return;
        }
        if let Some(r) = self.rows.get_mut(i) {
            r.removed = !r.removed;
        }
        cx.notify();
    }

    pub fn set_gh(&mut self, on: bool, cx: &mut Context<Self>) {
        if !self.phase.busy() {
            self.allow_gh = on;
            cx.notify();
        }
    }

    pub fn set_host(&mut self, host: Option<String>, cx: &mut Context<Self>) {
        if self.phase.busy() || host == self.host {
            return;
        }
        self.host = host;
        self.stage_on_host(cx);
    }

    /// 3. Import / Copy.
    pub fn run(&mut self, cx: &mut Context<Self>) {
        if !self.can_import(cx) {
            return;
        }
        let Some(st) = self.stage.as_ref() else { return };
        let Some(c) = self.hosts.client(self.host.as_deref()) else { return };
        let opts = logic::import_options(&self.name_now(cx), self.account_id.as_deref(), self.allow_gh, &self.rows_now(cx));
        let token = st.token.clone();
        let app = st.preview.manifest.app.clone();
        let host = self.host.clone();
        self.phase = Phase::Importing;
        self.error = None;
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { c.import_agent(&token, &opts) }).await;
            let _ = this.update(cx, |this, cx| {
                match r {
                    Ok(agent) => {
                        // The face travels as app data; re-created linked to the new agent.
                        let ic = logic::imported_character(&agent, host.as_deref(), app.as_ref());
                        let character = Character {
                            id: studio_core::characters::new_character_id(crate::workspace::now_ms_u64(), rand_u64()),
                            name: ic.name,
                            role: ic.role,
                            look: ic.look.unwrap_or_else(|| random_look(rand_u64())).into(),
                            agent: Some(AgentRef { id: agent.id.clone(), host: host.clone() }),
                            ..Default::default()
                        };
                        eprintln!("[transfer] imported {} as {}", agent.name, agent.id);
                        cx.emit(ImportEvent::Imported { character: Box::new(character.clone()) });
                        // The staged copy was consumed by the import.
                        this.staged_tokens.remove(&host);
                        this.done = Some((agent, character));
                        this.phase = Phase::Done;
                    }
                    Err(e) => {
                        this.error = Some(logic::transfer_error(&e.message));
                        this.phase = Phase::Form;
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Done (`open` false) or Open its chat.
    pub fn finish(&mut self, open: bool, cx: &mut Context<Self>) {
        let Some((_, character)) = self.done.clone() else {
            self.cancel(cx);
            return;
        };
        let delete_original = self.copy_from.clone().filter(|_| self.delete_original);
        cx.emit(ImportEvent::Finish { open: open.then(|| Box::new(character)), delete_original });
    }

    pub fn set_delete_original(&mut self, on: bool, cx: &mut Context<Self>) {
        self.delete_original = on;
        cx.notify();
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.phase == Phase::Done {
            self.finish(false, cx);
        } else if self.phase != Phase::Importing {
            cx.emit(ImportEvent::Close);
        }
    }

    pub fn chrome(&self) -> logic::ImportChrome {
        let name = self.original.as_ref().map(|a| a.name.as_str());
        logic::import_chrome(name, self.copying(), self.phase)
    }

    /// Probe: the archive it works from (Copy's temp file).
    #[cfg(feature = "screenshot")]
    pub fn source_file(&self) -> Option<PathBuf> {
        self.source.as_ref().map(|s| s.file.clone())
    }

    /// Probe: focus the name field (to type into it).
    #[cfg(feature = "screenshot")]
    pub fn focus_name(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.name.update(cx, |s, cx| s.focus(window, cx));
    }

    fn open_accounts(&mut self, at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let p = agents_logic::account_picker(&self.accounts, self.account_id.as_deref(), self.host.as_deref());
        let current = self.account_id.clone().unwrap_or_default();
        // Accounts are added from Agent settings / New agent (ACCT-002).
        let items = p
            .options
            .iter()
            .filter(|o| o.value != ADD_ACCOUNT)
            .map(|o| MenuItem::action(o.value.clone(), o.label.clone()).checked(o.value == current))
            .collect();
        self.menu = Some(OpenMenu::new(items, at, "accounts", window, cx, |this: &mut Self, _, ev, _, cx| {
            this.menu = None;
            if let MenuEvent::Chose(v) = ev {
                this.account_id = (!v.is_empty()).then(|| v.to_string());
            }
            cx.notify();
        }));
        cx.notify();
    }

    fn open_hosts(&mut self, at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let items = self
            .targets
            .iter()
            .map(|h| {
                let v = h.clone().unwrap_or_default();
                MenuItem::action(v.clone(), h.clone().unwrap_or_else(|| "This computer".into())).checked(*h == self.host)
            })
            .collect();
        self.menu = Some(OpenMenu::new(items, at, "hosts", window, cx, |this: &mut Self, _, ev, _, cx| {
            this.menu = None;
            if let MenuEvent::Chose(v) = ev {
                let h = (!v.is_empty()).then(|| v.to_string());
                this.set_host(h, cx);
            }
            cx.notify();
        }));
        cx.notify();
    }

    fn select_box(&self, id: &'static str, text: String, enabled: bool) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .py(px(4.))
            .rounded_md()
            .bg(rgb(SURFACE()))
            .border_1()
            .border_color(rgb(BORDER()))
            .when(enabled, |d| d.cursor_pointer())
            .when(!enabled, |d| d.text_color(rgb(DIM())))
            .child(div().flex_1().truncate().child(text))
            .when(enabled, |d| d.child(icon("chevron-down", px(12.), rgb(DIM()))))
            .children(crate::roster::hit_el(self.hits.as_ref(), id.into()))
    }

    fn render_done(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let (agent, character) = self.done.clone().unwrap_or_default();
        let chrome = self.chrome();
        let mut body = modal_shell("import-dialog", 540.)
            .track_focus(&self.focus)
            .capture_action(cx.listener(|this, _: &Escape, _, cx| {
                cx.stop_propagation();
                this.finish(false, cx);
            }))
            .capture_action(cx.listener(|this, _: &Enter, _, cx| {
                cx.stop_propagation();
                this.finish(true, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::chrome::DialogCancel, _, cx| this.finish(false, cx)))
            .child(title(chrome.done_title))
            .child(
                div()
                    .flex()
                    .gap_3()
                    .items_center()
                    .child(ui::avatar::avatar(character.animal(), 56., STILL, false))
                    .child(div().flex_1().min_w_0().child(help(logic::done_text(&agent, self.host.as_deref())))),
            );
        if let Some(from) = &self.copy_from {
            let on = self.delete_original;
            let text = format!("Delete the original on {}", logic::host_name(from.host.as_deref()));
            body = body.child(
                check("transfer-delete-original", on, &text, logic::DELETE_ORIGINAL_HELP)
                    .children(crate::roster::hit_el(self.hits.as_ref(), "transfer-delete-original".into()))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_delete_original(!on, cx))),
            );
        }
        body.child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    button("transfer-done", "Done", DIM())
                        .children(crate::roster::hit_el(self.hits.as_ref(), "transfer-done".into()))
                        .on_click(cx.listener(|this, _, _, cx| this.finish(false, cx))),
                )
                .child(
                    primary("transfer-open", "Open its chat", true, false)
                        .children(crate::roster::hit_el(self.hits.as_ref(), "transfer-open".into()))
                        .on_click(cx.listener(|this, _, _, cx| this.finish(true, cx))),
                ),
        )
    }

    fn render_rows(&self, rows: &[FolderRow], cx: &mut Context<Self>) -> gpui::Div {
        let busy = self.phase.busy();
        let mut d = div().flex().flex_col().gap_2();
        if rows.is_empty() {
            return d.child(div().text_size(px(12.)).text_color(rgb(FAINT())).child(logic::NO_FOLDERS));
        }
        for (i, r) in rows.iter().enumerate() {
            let flagged = logic::row_flagged(r);
            let mut row = div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .when(r.removed, |d| d.opacity(0.5))
                .child(mono(r.source.clone()).text_color(rgb(DIM())).truncate());
            let field = self.row_inputs.get(i).map(|e| field_box(e, busy || r.removed)).unwrap_or_else(|| div());
            row = row.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().text_color(rgb(DIM())).child("→"))
                    .child(field.flex_1().when(flagged, |d| d.border_color(rgb(ORANGE()))))
                    .child(
                        div()
                            .id(("transfer-row-toggle", i))
                            .cursor_pointer()
                            .child(icon(if r.removed { "rotate-ccw" } else { "x" }, px(13.), rgb(DIM())))
                            .children(crate::roster::hit_el(self.hits.as_ref(), format!("transfer-row-toggle-{i}")))
                            .on_click(cx.listener(move |this, _, _, cx| this.toggle_row(i, cx))),
                    ),
            );
            if let Some(f) = logic::flag_text(r, self.host.as_deref(), flagged) {
                row = row.child(div().text_size(px(11.5)).text_color(rgb(ORANGE())).child(f));
            }
            d = d.child(row);
        }
        d
    }
}

impl Drop for ImportDialog {
    /// Close the staged copies on every host and delete Copy's temp file.
    fn drop(&mut self) {
        let jobs: Vec<(Client, String)> =
            self.staged_tokens.drain().filter_map(|(h, t)| self.hosts.client(h.as_deref()).map(|c| (c, t))).collect();
        let temp = self.source.as_ref().filter(|s| s.temp).map(|s| s.file.clone());
        if jobs.is_empty() && temp.is_none() {
            return;
        }
        std::thread::spawn(move || {
            for (c, t) in jobs {
                let _ = c.close_transfer(&t);
            }
            if let Some(f) = temp {
                let _ = std::fs::remove_file(f);
            }
        });
    }
}

impl Render for ImportDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.apply_fill(window, cx);
        if self.phase == Phase::Done {
            return div().child(self.render_done(cx)).children(self.menu.as_ref().map(|m| m.render()));
        }
        let chrome = self.chrome();
        let busy = self.phase.busy();
        let mut body = modal_shell("import-dialog", 560.)
            .track_focus(&self.focus)
            .capture_action(cx.listener(|this, _: &Escape, _, cx| {
                cx.stop_propagation();
                this.cancel(cx);
            }))
            .capture_action(cx.listener(|this, _: &Enter, _, cx| {
                cx.stop_propagation();
                this.run(cx);
            }))
            .on_action(cx.listener(|this, _: &crate::chrome::DialogCancel, _, cx| this.cancel(cx)))
            .child(title(chrome.title.clone()));
        if self.phase == Phase::Source && self.error.is_none() {
            body = body.child(help(chrome.source_line.clone()));
        }
        let preview = self.stage.as_ref().map(|s| s.preview.clone());
        if self.source.is_some() || self.phase != Phase::Source {
            let name = self.name_now(cx);
            let look = logic::preview_look(preview.as_ref().and_then(|p| p.manifest.app.as_ref()), &name);
            let mut fields = div().flex_1().min_w_0().flex().flex_col().gap_2();
            if let Some(p) = &preview {
                let when = studio_core::session::parse_iso_ms(&p.manifest.exported_at)
                    .map(|ms| studio_core::resume::time_ago(ms, crate::workspace::now_ms_u64() as f64));
                let file = self.source.as_ref().and_then(|s| s.name.clone());
                fields = fields.child(help(logic::source_line(file.as_deref(), p, when.as_deref())));
            }
            let host_text = self.host.clone().unwrap_or_else(|| "This computer".into());
            let many = self.targets.len() > 1 && !busy;
            fields = fields.child(label(&chrome.host_label)).child(self.select_box("transfer-host", host_text, many).on_click(
                cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
                    if many {
                        let p = ev.position();
                        this.open_hosts(gpui::point(p.x - px(40.), p.y + px(12.)), window, cx);
                    }
                }),
            ));
            fields = fields.child(label("Name")).child(field_box(&self.name, busy || preview.is_none()));
            if let Some(p) = &preview {
                let notes = logic::import_notes(
                    &p.manifest.agent.name,
                    p.manifest.agent.account_name.as_deref(),
                    p.account_match.as_deref(),
                    p.name_taken,
                    self.host.as_deref(),
                );
                if let Some(n) = notes.name_taken {
                    fields = fields.child(help(n));
                }
            }
            body = body.child(div().flex().gap_4().child(ui::avatar::avatar(look, 72., STILL, false)).child(fields));
            if self.phase == Phase::Staging {
                body = body.child(help(format!("Checking it on {}…", logic::host_name(self.host.as_deref()))));
            }
            if let Some(p) = &preview {
                let h = logic::host_name(self.host.as_deref());
                let notes = logic::import_notes(
                    &p.manifest.agent.name,
                    p.manifest.agent.account_name.as_deref(),
                    p.account_match.as_deref(),
                    p.name_taken,
                    self.host.as_deref(),
                );
                let picker = agents_logic::account_picker(&self.accounts, self.account_id.as_deref(), self.host.as_deref());
                let current = self.account_id.clone().unwrap_or_default();
                let shown = picker.options.iter().find(|o| o.value == current).map(|o| o.label.clone()).unwrap_or_default();
                body = body
                    .child(label(&format!("Claude account on {h}")))
                    .child(self.select_box("transfer-account", shown, !busy).on_click(cx.listener(
                        |this, ev: &gpui::ClickEvent, window, cx| {
                            if !this.phase.busy() {
                                let p = ev.position();
                                this.open_accounts(gpui::point(p.x - px(40.), p.y + px(12.)), window, cx);
                            }
                        },
                    )))
                    .children(notes.account.map(help))
                    .child(label("Allowed folders"))
                    .child(self.render_rows(&self.rows_now(cx), cx))
                    .child(label("Tools"));
                let gh = self.allow_gh;
                body = body
                    .child(
                        check("transfer-gh", gh, agents_logic::GH_LABEL, agents_logic::GH_HELP)
                            .children(crate::roster::hit_el(self.hits.as_ref(), "transfer-gh".into()))
                            .on_click(cx.listener(move |this, _, _, cx| this.set_gh(!gh, cx))),
                    )
                    .child(help(format!("{} {}", logic::WHAT_MOVES, notes.permissions)));
            }
        }
        let blockers = self.blockers(cx);
        if let Some(e) = self.error.clone().or_else(|| (!blockers.is_empty()).then(|| blockers.join(" "))) {
            body = body.child(error_line(&e));
        }
        let can = self.can_import(cx);
        let importing = self.phase == Phase::Importing;
        body = body.child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    button("transfer-cancel", "Cancel", if importing { FAINT() } else { DIM() })
                        .children(crate::roster::hit_el(self.hits.as_ref(), "transfer-cancel".into()))
                        .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                )
                .child(
                    primary("transfer-import", &chrome.button, can, false)
                        .children(crate::roster::hit_el(self.hits.as_ref(), "transfer-import".into()))
                        .on_click(cx.listener(|this, _, _, cx| this.run(cx))),
                ),
        );
        div().child(body).children(self.menu.as_ref().map(|m| m.render()))
    }
}

/// The menus' "Copy to host…" until Phase 3: disabled with why.
pub fn copy_item(id: &str, label: &str, hosts_have_target: bool) -> MenuItem {
    let item = MenuItem::action(id.to_string(), label.to_string());
    if hosts_have_target {
        item
    } else {
        item.enabled(false).description(Some(logic::REMOTE_LATER))
    }
}
