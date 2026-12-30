//! The window chrome around the chat (M5): the title-bar session pill and its
//! actions (WIN-005/006), the session menu (SESS-006 Phase 1 items: Rename,
//! Regenerate title, Restart session, Delete Session; SESS-007…011), the
//! error banner (UI-001), toasts (UI-002), prompt / confirm / error dialogs
//! (UI-004/005), the connection banner (CHAT-005), the loading overlay
//! (CHAT-004) and the New Session picker host (SESS-001/002).

use crate::palette::{Palette, PaletteEvent};
use crate::switcher::{SessionSwitcher, SwitcherEvent};
use crate::workspace::Workspace;
use gpui::{
    div, percentage, prelude::*, px, rgb, Animation, AnimationExt, AnyElement, App, Context, Entity, FontWeight, KeyBinding, MouseButton,
    PathPromptOptions, Pixels, Point, SharedString, Subscription, Transformation, Window,
};
use gpui_component::input::{Enter, Escape, InputEvent, Textarea, TextareaState};
use std::collections::HashMap;
use std::time::Duration;
use studio_core::navigation::Step;
use studio_core::new_session::TargetAction;
use studio_core::session::{connection_banner, EngineStatus};
use ui::assets::icon;
use ui::menu::{MenuEvent, OpenMenu};
use ui::theme::*;

gpui::actions!(dialog, [DialogCancel, DialogConfirm]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", DialogCancel, Some("Dialog")), KeyBinding::new("enter", DialogConfirm, Some("Dialog"))]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    #[cfg_attr(not(feature = "screenshot"), allow(dead_code))]
    Info,
    Warn,
    /// Raised by the Phase 2+ areas (usage, skills, MCP, editor).
    #[allow(dead_code)]
    Danger,
}

pub struct Toast {
    pub id: u64,
    pub kind: ToastKind,
    pub text: String,
    pub details: Option<String>,
}

/// What a confirmed dialog does.
#[derive(Clone, Debug, PartialEq)]
pub enum DialogAction {
    DeleteSession(String),
    /// UI-004 used for the probe / later Save As: report the value.
    Prompt(String),
}

pub enum Dialog {
    /// UI-005 confirm.
    Confirm { message: String, detail: Option<String>, confirm: String, danger: bool, action: DialogAction },
    /// UI-005 error: "Operation failed" (first callers: Phase 4 editor saves; the probe).
    #[cfg_attr(not(feature = "screenshot"), allow(dead_code))]
    Error { message: String },
    /// UI-002 "Details": title + monospace text.
    Details { title: String, text: String },
    /// UI-004: title, input (name before the extension preselected), Cancel / submit.
    Prompt { title: String, submit: String, input: Entity<TextareaState>, action: DialogAction, _sub: Subscription },
    /// UI-006: gear menu → About (plus where the imported Electron data came from).
    About { source: Option<String> },
}

/// Where an inline rename edits the title (SESS-007: the pill, a roster row
/// or a strip card — wherever its menu was opened).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenameAt {
    Pill,
    Roster,
    Strip,
    /// A board card (also from its pin tile, which has no title field of its own).
    Board,
}

impl RenameAt {
    fn tag(self) -> &'static str {
        match self {
            RenameAt::Pill => "pill",
            RenameAt::Roster => "roster",
            RenameAt::Strip => "strip",
            RenameAt::Board => "board",
        }
    }

    fn from_tag(t: &str) -> RenameAt {
        match t {
            "roster" => RenameAt::Roster,
            "strip" => RenameAt::Strip,
            "board" => RenameAt::Board,
            _ => RenameAt::Pill,
        }
    }
}

pub struct Rename {
    pub sid: String,
    pub origin: RenameAt,
    pub input: Entity<TextareaState>,
    _sub: Subscription,
}

#[derive(Default)]
pub struct Chrome {
    /// sid → running action ("restarting" / "generating title").
    pub busy: HashMap<String, &'static str>,
    pub renaming: Option<Rename>,
    pub menu: Option<OpenMenu>,
    pub dialog: Option<Dialog>,
    pub toasts: Vec<Toast>,
    next_toast: u64,
    pub palette: Option<Entity<Palette>>,
    _palette_sub: Option<Subscription>,
    /// NAV-013
    pub switcher: Option<(Entity<SessionSwitcher>, Subscription)>,
    /// The last value a prompt dialog submitted (probe).
    pub last_prompt: Option<String>,
    /// P2-M2 dialogs (`agents.rs`), drawn above the others in this order:
    /// delete confirmation, new agent / agent settings, characters.
    pub agent_dialog: Option<(Entity<crate::agents::AgentDialog>, Subscription)>,
    pub delete_dialog: Option<(Entity<crate::agents::DeleteAgentDialog>, Subscription)>,
    pub characters: Option<(Entity<crate::agents::CharactersDialog>, Subscription)>,
    /// P2-M5: the sign-in dialog (ACCT-003), above every other dialog.
    pub login: Option<(Entity<crate::login::LoginDialog>, Subscription)>,
    /// P2-M8: Export (AGENT-008) and Import / Copy to host (AGENT-009/010).
    pub export_dialog: Option<(Entity<crate::transfer::ExportDialog>, Subscription)>,
    pub import_dialog: Option<(Entity<crate::transfer::ImportDialog>, Subscription)>,
    /// Probe only: Copy may target this computer (one sandboxed daemon).
    pub copy_to_self: bool,
}

pub const TOAST_MS: u64 = 12_000;

impl Chrome {
    pub fn toast(&mut self, kind: ToastKind, text: String, details: Option<String>, cx: &mut Context<Workspace>) {
        self.next_toast += 1;
        let id = self.next_toast;
        self.toasts.push(Toast { id, kind, text, details });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(TOAST_MS)).await;
            let _ = this.update(cx, |this, cx| {
                this.chrome.toasts.retain(|t| t.id != id);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

/// UI-004: the part of a file name before its extension (preselected).
pub fn stem_len(name: &str) -> usize {
    match name.rfind('.') {
        Some(i) if i > 0 => i,
        _ => name.len(),
    }
}

impl Workspace {
    // ── session menu (SESS-006) ──────────────────────────────────────────────

    pub(crate) fn open_session_menu(&mut self, sid: String, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_session_menu_at(sid, at, RenameAt::Pill, window, cx);
    }

    /// The session menu opened from `origin` (its Rename edits there).
    pub(crate) fn open_session_menu_at(
        &mut self,
        sid: String,
        at: Point<Pixels>,
        origin: RenameAt,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // SESS-006 as of P2-M3: Character ▸, Agent settings…, Delete agent…,
        // Rename, Regenerate, Restart, the controller role, Delete (pins / unread / tags later).
        let items = self.session_menu_items(&sid);
        let tag = format!("{}:{sid}", origin.tag());
        self.chrome.menu = Some(OpenMenu::new(items, at, tag, window, cx, |this: &mut Self, tag, ev, window, cx| {
            this.chrome.menu = None;
            if let MenuEvent::Chose(id) = ev {
                let (origin, sid) = tag.split_once(':').unwrap_or(("pill", tag));
                this.session_menu_action_at(sid.to_string(), id, RenameAt::from_tag(origin), window, cx);
            }
            cx.notify();
        }));
        cx.notify();
    }

    #[cfg_attr(not(feature = "screenshot"), allow(dead_code))]
    pub(crate) fn session_menu_action(&mut self, sid: String, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.session_menu_action_at(sid, id, RenameAt::Pill, window, cx);
    }

    pub(crate) fn session_menu_action_at(&mut self, sid: String, id: &str, origin: RenameAt, window: &mut Window, cx: &mut Context<Self>) {
        if self.team_menu_action(&sid, id, window, cx) {
            cx.notify();
            return;
        }
        match id {
            "pin" => self.toggle_pin(&sid, cx),
            "unread" => self.toggle_unread(&sid, cx),
            "rename" => self.start_rename_at(sid, origin, window, cx),
            "regenerate" => self.regenerate_title(sid, cx),
            "restart" => self.restart_session(sid, cx),
            "controller" => self.toggle_controller(sid, cx),
            "delete" => {
                let name = self.sessions.iter().find(|m| m.id == sid).map(|m| m.name.clone()).unwrap_or_default();
                self.chrome.dialog = Some(Dialog::Confirm {
                    message: "Delete this session?".into(),
                    detail: Some(format!("This permanently ends the agent for “{name}”.")),
                    confirm: "Delete".into(),
                    danger: true,
                    action: DialogAction::DeleteSession(sid),
                });
            }
            _ => {}
        }
        cx.notify();
    }

    // ── SESS-007: inline rename in the pill ──────────────────────────────────

    #[cfg_attr(not(feature = "screenshot"), allow(dead_code))]
    pub(crate) fn start_rename(&mut self, sid: String, window: &mut Window, cx: &mut Context<Self>) {
        self.start_rename_at(sid, RenameAt::Pill, window, cx);
    }

    pub(crate) fn start_rename_at(&mut self, sid: String, origin: RenameAt, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.sessions.iter().find(|m| m.id == sid).map(|m| m.name.clone()).unwrap_or_default();
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 1));
        input.update(cx, |s, cx| {
            s.set_value(name.clone(), window, cx);
            s.set_selected_range(0..name.len(), cx);
            s.focus(window, cx);
        });
        // Blur commits (Enter / Escape are captured around the field).
        let sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, _window, cx| {
            if matches!(ev, InputEvent::Blur) {
                this.commit_rename(true, cx);
            }
        });
        self.chrome.renaming = Some(Rename { sid, origin, input, _sub: sub });
        cx.notify();
    }

    /// Enter / blur commit the trimmed value (empty or unchanged: nothing);
    /// Escape cancels.
    pub(crate) fn commit_rename(&mut self, commit: bool, cx: &mut Context<Self>) {
        let Some(r) = self.chrome.renaming.take() else { return };
        if commit {
            let value = r.input.read(cx).value().trim().to_string();
            let old = self.sessions.iter().find(|m| m.id == r.sid).map(|m| m.name.clone()).unwrap_or_default();
            if !value.is_empty() && value != old {
                self.rename_session(r.sid, value, cx);
            }
        }
        cx.notify();
    }

    // ── dialogs (UI-004/005) ─────────────────────────────────────────────────

    pub(crate) fn dialog_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.chrome.dialog.take() else { return };
        match d {
            Dialog::Confirm { action: DialogAction::DeleteSession(sid), .. } => self.delete_session(sid, cx),
            Dialog::Prompt { input, action, title, submit, _sub } => {
                let v = input.read(cx).value().trim().to_string();
                if v.is_empty() {
                    // Submit is disabled while empty: keep the dialog.
                    self.chrome.dialog = Some(Dialog::Prompt { input, action, title, submit, _sub });
                    return;
                }
                self.chrome.last_prompt = Some(v);
            }
            _ => {}
        }
        self.composer_focus(window, cx);
        cx.notify();
    }

    pub(crate) fn dialog_cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.chrome.dialog = None;
        self.composer_focus(window, cx);
        cx.notify();
    }

    /// UI-004 (no Phase 1 caller yet besides the probe; Save As is Phase 4).
    #[allow(dead_code)]
    pub(crate) fn open_prompt(&mut self, title: &str, value: &str, submit: &str, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 1));
        let stem = stem_len(value);
        input.update(cx, |s, cx| {
            s.set_value(value.to_string(), window, cx);
            s.set_selected_range(0..stem, cx);
            s.focus(window, cx);
        });
        let sub = cx.observe(&input, |_, _, cx| cx.notify());
        self.chrome.dialog = Some(Dialog::Prompt {
            title: title.into(),
            submit: submit.into(),
            input,
            action: DialogAction::Prompt(String::new()),
            _sub: sub,
        });
        cx.notify();
    }

    // ── NAV-011/012, SESS-001/002: the command palette ───────────────────────

    /// NAV-011: the palette on its command list.
    pub(crate) fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_palette_at(Step::Commands, None, window, cx);
    }

    /// SESS-001 / BOARD-010: straight to the New Session targets, optionally
    /// scoped to a board column's host (`Some(None)` = this machine).
    pub(crate) fn open_palette_targets(&mut self, scope: Option<Option<String>>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_palette_at(Step::Targets, scope, window, cx);
    }

    fn open_palette_at(&mut self, step: Step, scope: Option<Option<String>>, window: &mut Window, cx: &mut Context<Self>) {
        self.chrome.menu = None;
        self.chrome.switcher = None;
        let sessions = self.sessions.clone();
        let pal = cx.new(|cx| Palette::new(sessions, step, scope, window, cx));
        let sub = cx.subscribe_in(&pal, window, |this, _, ev: &PaletteEvent, window, cx| {
            this.chrome.palette = None;
            match ev {
                PaletteEvent::Pick(TargetAction::Create(path, _)) => this.create_session_at(path.clone(), cx),
                PaletteEvent::Pick(TargetAction::BrowseLocal) => this.browse_local(cx),
                PaletteEvent::Pick(TargetAction::BrowseRemote(_)) => {}
                PaletteEvent::GoToSession => return this.open_switcher(window, cx),
                PaletteEvent::OpenBoard => return this.open_board(window, cx),
                PaletteEvent::Close => {}
            }
            this.refocus(window, cx);
            cx.notify();
        });
        self.chrome.palette = Some(pal);
        self.chrome._palette_sub = Some(sub);
        self.load_projects(cx);
        cx.notify();
    }

    /// Ctrl/Cmd+Shift+P toggles the palette on its command list.
    pub(crate) fn toggle_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.chrome.palette.take().is_some() {
            self.refocus(window, cx);
            cx.notify();
        } else {
            self.open_palette(window, cx);
        }
    }

    // ── NAV-013: the session switcher ────────────────────────────────────────

    pub(crate) fn open_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.chrome.menu = None;
        self.chrome.palette = None;
        let (sessions, captures, chars) = (self.sessions.clone(), self.links.captures(), self.roster.chars.clone());
        let sw = cx.new(|cx| SessionSwitcher::new(sessions, captures, chars, window, cx));
        let sub = cx.subscribe_in(&sw, window, |this, _, ev: &SwitcherEvent, window, cx| {
            this.chrome.switcher = None;
            match ev {
                // NAV-009: picking a session closes the board.
                SwitcherEvent::Open(sid) => this.select(sid.clone(), window, cx),
                SwitcherEvent::Close => this.refocus(window, cx),
            }
            cx.notify();
        });
        self.chrome.switcher = Some((sw, sub));
        cx.notify();
    }

    /// Ctrl/Cmd+E toggles the switcher.
    pub(crate) fn toggle_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.chrome.switcher.take().is_some() {
            self.refocus(window, cx);
            cx.notify();
        } else {
            self.open_switcher(window, cx);
        }
    }

    /// Focus back where typing goes: the board search, else the composer.
    pub(crate) fn refocus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.board.search.clone().filter(|_| self.board.open) {
            Some(s) => s.update(cx, |s, cx| s.focus(window, cx)),
            None => self.composer_focus(window, cx),
        }
    }

    /// SESS-002: the native folder picker; Cancel creates nothing.
    fn browse_local(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Start session".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(p) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |this, cx| this.create_session_at(p.to_string_lossy().into_owned(), cx));
        })
        .detach();
    }

    // ── rendering ────────────────────────────────────────────────────────────

    /// UI-001 error strip and the CHAT-005 connection banner.
    pub(crate) fn render_banners(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        let refused = self.engine_refused.clone().filter(|_| self.engine_status == EngineStatus::Lost);
        // P3-M2: the open session's SSH host first (its own link), then the local one.
        let local = refused.or_else(|| connection_banner(self.engine_status).map(String::from));
        if let Some(text) = self.remote_banner().or(local) {
            out.push(
                div()
                    .id("connection-banner")
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_5()
                    .py_1()
                    .bg(rgb(WARN_BG()))
                    .text_color(rgb(YELLOW()))
                    .text_size(px(12.5))
                    .child(icon("unplug", px(13.), rgb(YELLOW())))
                    .child(text)
                    .into_any_element(),
            );
        }
        if let Some(e) = self.status.clone() {
            out.push(
                div()
                    .id("error-banner")
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_5()
                    .py_1()
                    .bg(rgb(ERROR_BG()))
                    .text_color(rgb(RED()))
                    .text_size(px(12.5))
                    .child(div().flex_1().child(e))
                    .child(div().id("error-dismiss").cursor_pointer().child(icon("x", px(13.), rgb(RED()))).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.status = None;
                            cx.notify();
                        },
                    )))
                    .into_any_element(),
            );
        }
        out
    }

    /// CHAT-004: a spinner over the thread.
    pub(crate) fn render_overlay(&self) -> Option<AnyElement> {
        self.overlay.is_shown().then(|| {
            div()
                .id("loading-overlay")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::rgba((BG() << 8) | 0xd9))
                .occlude()
                .child(icon("loader-circle", px(28.), rgb(ACCENT())).with_animation(
                    "overlay-spin",
                    Animation::new(Duration::from_millis(900)).repeat(),
                    |svg, t| svg.with_transformation(Transformation::rotate(percentage(t))),
                ))
                .into_any_element()
        })
    }

    /// UI-002: bottom-right stack.
    pub(crate) fn render_toasts(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.chrome.toasts.is_empty() {
            return None;
        }
        let items = self.chrome.toasts.iter().map(|t| {
            let id = t.id;
            let color = match t.kind {
                ToastKind::Info => ACCENT(),
                ToastKind::Warn => ORANGE(),
                ToastKind::Danger => RED(),
            };
            let details = t.details.clone().map(|d| (t.text.clone(), d));
            div()
                .id(("toast", id as usize))
                .flex()
                .items_start()
                .gap_2()
                .p_2()
                .rounded_md()
                .bg(rgb(PANEL()))
                .border_1()
                .border_color(rgb(color))
                .shadow_lg()
                .child(div().flex_1().min_w_0().text_size(px(12.5)).child(t.text.clone()))
                .when_some(details, |d, (title, text)| {
                    d.child(crate::workspace::button(SharedString::from(format!("toast-details-{id}")), "Details", TEXT()).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.chrome.dialog = Some(Dialog::Details { title: title.clone(), text: text.clone() });
                            cx.notify();
                        }),
                    ))
                })
                .child(div().id(("toast-x", id as usize)).cursor_pointer().child(icon("x", px(12.), rgb(DIM()))).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.chrome.toasts.retain(|t| t.id != id);
                        cx.notify();
                    },
                )))
        });
        Some(div().absolute().bottom(px(96.)).right_4().w(px(360.)).flex().flex_col().gap_2().children(items).into_any_element())
    }

    /// The modal layer: palette or dialog.
    pub(crate) fn render_modal(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // P3-M1: ssh's questions come at any time; above everything.
        if let Some(m) = self.render_hosts_modal(cx) {
            return Some(m);
        }
        if let Some(m) = self.render_team_modal(cx) {
            return Some(m);
        }
        let picker: Option<AnyElement> = match (&self.chrome.palette, &self.chrome.switcher) {
            (Some(p), _) => Some(p.clone().into_any_element()),
            (None, Some((s, _))) => Some(s.clone().into_any_element()),
            _ => None,
        };
        if let Some(p) = picker {
            return Some(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .justify_center()
                    .items_start()
                    .pt(px(70.))
                    .bg(gpui::rgba(0x0000_0055))
                    .occlude()
                    .child(p)
                    .into_any_element(),
            );
        }
        let d = self.chrome.dialog.as_ref()?;
        let body: AnyElement = match d {
            Dialog::Confirm { message, detail, confirm, danger, .. } => div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(message.clone()))
                .when_some(detail.clone(), |d, t| d.child(div().text_size(px(12.5)).text_color(rgb(DIM())).child(t)))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .pt_2()
                        .child(
                            crate::workspace::button("dlg-cancel", "Cancel", DIM())
                                .on_click(cx.listener(|this, _, w, cx| this.dialog_cancel(w, cx))),
                        )
                        .child(
                            crate::workspace::button("dlg-confirm", confirm.clone(), if *danger { RED() } else { ACCENT() })
                                .on_click(cx.listener(|this, _, w, cx| this.dialog_confirm(w, cx))),
                        ),
                )
                .into_any_element(),
            Dialog::Error { message } => div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().flex().items_center().gap_2().child(icon("circle-slash", px(15.), rgb(RED()))).child("Operation failed"))
                .child(div().text_size(px(12.5)).child(message.clone()))
                .child(div().flex().justify_end().child(
                    crate::workspace::button("dlg-ok", "OK", ACCENT()).on_click(cx.listener(|this, _, w, cx| this.dialog_cancel(w, cx))),
                ))
                .into_any_element(),
            Dialog::About { source } => {
                let a = studio_core::agents::about(Some(env!("CARGO_PKG_VERSION")));
                div()
                    .id("about-dialog")
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child(a.title))
                    .child(div().text_size(px(12.5)).text_color(rgb(DIM())).child(format!("{} (Rust app)", a.version)))
                    .child(div().text_size(px(12.5)).child(a.detail))
                    .child(div().text_size(px(11.5)).text_color(rgb(DIM())).child(a.credits))
                    .when_some(source.clone(), |d, s| d.child(div().text_size(px(11.)).text_color(rgb(FAINT())).child(s)))
                    .child(
                        div().flex().justify_end().child(
                            crate::workspace::button("dlg-ok", "OK", ACCENT())
                                .on_click(cx.listener(|this, _, w, cx| this.dialog_cancel(w, cx))),
                        ),
                    )
                    .into_any_element()
            }
            Dialog::Details { title, text } => div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title.clone()))
                .child(
                    div()
                        .id("dlg-details")
                        .max_h(px(320.))
                        .overflow_y_scroll()
                        .p_2()
                        .rounded_md()
                        .bg(rgb(BG()))
                        .font_family("Menlo")
                        .text_size(px(12.))
                        .child(text.clone()),
                )
                .child(
                    div().flex().justify_end().child(
                        crate::workspace::button("dlg-close", "Close", ACCENT())
                            .on_click(cx.listener(|this, _, w, cx| this.dialog_cancel(w, cx))),
                    ),
                )
                .into_any_element(),
            Dialog::Prompt { title, submit, input, .. } => {
                let empty = input.read(cx).value().trim().is_empty();
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title.clone()))
                    .child(
                        div()
                            .key_context("PromptInput")
                            .capture_action(cx.listener(|this, _: &Enter, w, cx| {
                                cx.stop_propagation();
                                this.dialog_confirm(w, cx);
                            }))
                            .capture_action(cx.listener(|this, _: &Escape, w, cx| {
                                cx.stop_propagation();
                                this.dialog_cancel(w, cx);
                            }))
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(SURFACE()))
                            .child(Textarea::new(input).appearance(false)),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                crate::workspace::button("dlg-cancel", "Cancel", DIM())
                                    .on_click(cx.listener(|this, _, w, cx| this.dialog_cancel(w, cx))),
                            )
                            .child(
                                crate::workspace::button("dlg-submit", submit.clone(), if empty { FAINT() } else { ACCENT() })
                                    .on_click(cx.listener(|this, _, w, cx| this.dialog_confirm(w, cx))),
                            ),
                    )
                    .into_any_element()
            }
        };
        let prompt = matches!(d, Dialog::Prompt { .. });
        Some(
            div()
                .id("dialog-overlay")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::rgba(0x0000_0066))
                .occlude()
                // A click on the overlay outside the dialog cancels it.
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, w, cx| this.dialog_cancel(w, cx)))
                .child(
                    div()
                        .id("dialog")
                        .when(!prompt, |d| d.key_context("Dialog"))
                        .on_action(cx.listener(|this, _: &DialogCancel, w, cx| this.dialog_cancel(w, cx)))
                        .on_action(cx.listener(|this, _: &DialogConfirm, w, cx| this.dialog_confirm(w, cx)))
                        .w(px(420.))
                        .p_4()
                        .rounded_lg()
                        .bg(rgb(PANEL()))
                        .border_1()
                        .border_color(rgb(BORDER()))
                        .shadow_lg()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(body),
                )
                .into_any_element(),
        )
    }

    pub(crate) fn render_menu(&self) -> Option<AnyElement> {
        self.chrome.menu.as_ref().map(|m| m.render())
    }
}

/// SESS-007: the inline rename field (Enter / blur commit, Escape cancels).
pub(crate) fn rename_field(r: &Rename, width: Pixels, cx: &mut Context<Workspace>) -> AnyElement {
    div()
        .key_context("Rename")
        .capture_action(cx.listener(|this, _: &Enter, _, cx| {
            cx.stop_propagation();
            this.commit_rename(true, cx);
        }))
        .capture_action(cx.listener(|this, _: &Escape, _, cx| {
            cx.stop_propagation();
            this.commit_rename(false, cx);
        }))
        .w(width)
        .px_1()
        .rounded_sm()
        .bg(rgb(BG()))
        .border_1()
        .border_color(rgb(ACCENT()))
        .child(Textarea::new(&r.input).appearance(false))
        .into_any_element()
}

/// A plain text tooltip.
pub struct Tip(pub SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(rgb(PANEL()))
            .border_1()
            .border_color(rgb(BORDER()))
            .text_size(px(12.))
            .text_color(rgb(TEXT()))
            .child(self.0.clone())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn stem() {
        assert_eq!(super::stem_len("notes.md"), 5);
        assert_eq!(super::stem_len("archive.tar.gz"), 11);
        assert_eq!(super::stem_len(".env"), 4);
        assert_eq!(super::stem_len("Makefile"), 8);
    }
}
