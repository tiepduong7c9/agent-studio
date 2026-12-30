//! P2-M2 dialogs: New agent (AGENT-001…003, ACCT-001), Agent settings
//! (AGENT-004), Delete agent (AGENT-005) and the Characters dialog (CHAR-004).
//! What they show and decide is `studio_core::agents` (fixture `agents.json`);
//! each dialog is its own view, does its engine calls on the background
//! executor and tells the workspace what happened through an event.

use crate::workspace::button;
use engine_client::api::{AgentEdit, AgentInfo, ClaudeAccount, SessionMeta};
use engine_client::Client;
use gpui::{
    div, prelude::*, px, rgb, AnyElement, App, Context, Entity, EventEmitter, FocusHandle, FontWeight, MouseButton, PathPromptOptions,
    SharedString, Subscription, Task, Window,
};
use gpui_component::input::{Enter, Escape, InputEvent, Textarea, TextareaState};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};
use studio_core::agents::{self as logic, AccountPicker, ADD_ACCOUNT};
use studio_core::characters::{random_look, Character, CharacterStore, ANIMALS};
use studio_core::motion::{frame, STILL};
use studio_core::roster::Motion;
use ui::assets::icon;
use ui::menu::{MenuEvent, MenuItem, OpenMenu};
use ui::theme::*;

/// A random number for faces and ids (no RNG crate: the clock's nanoseconds
/// through a mixer is plenty for picking a face).
pub fn rand_u64() -> u64 {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    let mut x = n ^ 0x9e37_79b9_7f4a_7c15;
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// Keeps a dialog's idle face moving at 15 fps while the window is focused
/// (D12: nothing ticks in the background).
struct Ticker {
    reduced: bool,
    animate: Rc<Cell<bool>>,
    t0: Instant,
    _task: Task<()>,
}

impl Ticker {
    fn new<V: 'static>(reduced: bool, cx: &mut Context<V>) -> Ticker {
        let animate = Rc::new(Cell::new(false));
        let a = animate.clone();
        let task = cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(66)).await;
            if a.get() && this.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
            if this.upgrade().is_none() {
                break;
            }
        });
        Ticker { reduced, animate, t0: Instant::now(), _task: task }
    }

    /// The idle face's frame now; ticking only while the window is active.
    fn idle(&self, window: &Window) -> studio_core::motion::Frame {
        let on = crate::quiet::window_active(window) && !self.reduced;
        self.animate.set(on);
        if on {
            frame(Motion::Idle, self.t0.elapsed().as_millis() as u64)
        } else {
            STILL
        }
    }
}

pub(crate) fn input(window: &mut Window, cx: &mut App, placeholder: &str) -> Entity<TextareaState> {
    let p = placeholder.to_string();
    cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 1).placeholder(p))
}

pub(crate) fn field_box(input: &Entity<TextareaState>, disabled: bool) -> gpui::Div {
    div()
        .px_2()
        .py_1()
        .rounded_md()
        .bg(rgb(SURFACE()))
        .border_1()
        .border_color(rgb(BORDER()))
        .when(disabled, |d| d.opacity(0.6))
        .child(Textarea::new(input).appearance(false).disabled(disabled))
}

fn label(text: &str) -> gpui::Div {
    div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(TEXT())).child(text.to_string())
}

pub(crate) fn help(text: impl Into<SharedString>) -> gpui::Div {
    div().text_size(px(11.5)).text_color(rgb(DIM())).child(text.into())
}

fn error_line(text: &str) -> gpui::Div {
    div().px_2().py_1().rounded_md().bg(rgb(ERROR_BG())).text_size(px(12.)).text_color(rgb(RED())).child(text.to_string())
}

pub(crate) fn primary(id: &str, text: &str, enabled: bool, danger: bool) -> gpui::Stateful<gpui::Div> {
    let c = if !enabled {
        FAINT()
    } else if danger {
        RED()
    } else {
        ACCENT()
    };
    button(id.to_string(), text.to_string(), c)
}

pub(crate) fn modal_shell(id: &'static str, width: f32) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .key_context("Dialog")
        .w(px(width))
        .max_h(px(720.))
        .overflow_y_scroll()
        .p_4()
        .flex()
        .flex_col()
        .gap_3()
        .rounded_lg()
        .bg(rgb(PANEL()))
        .border_1()
        .border_color(rgb(BORDER()))
        .shadow_lg()
        .text_size(px(13.))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

// ── New agent / Agent settings ───────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub enum AgentMode {
    New,
    Settings { id: String },
}

pub enum AgentDialogEvent {
    Created {
        agent: Box<AgentInfo>,
        session: Box<SessionMeta>,
        name: String,
        role: String,
        look: &'static str,
    },
    Saved {
        restart: Vec<String>,
    },
    AskDelete {
        id: String,
    },
    /// AGENT-008 / AGENT-010 from "Move to another host".
    Export {
        id: String,
    },
    Copy {
        id: String,
    },
    /// ACCT-003: open the sign-in dialog for this account.
    SignIn(Box<ClaudeAccount>),
    Close,
}

impl EventEmitter<AgentDialogEvent> for AgentDialog {}

pub struct AgentDialog {
    pub mode: AgentMode,
    client: Client,
    focus: FocusHandle,
    pub name: Entity<TextareaState>,
    pub role: Entity<TextareaState>,
    pub look: &'static str,
    pub folders: Vec<String>,
    pub allow_gh: bool,
    pub account_id: Option<String>,
    pub accounts: Vec<ClaudeAccount>,
    /// Settings: the agent as its host lists it (None while loading / not found).
    pub agent: Option<AgentInfo>,
    pub loading: bool,
    pub busy: bool,
    pub error: Option<String>,
    /// ACCT-002: the "Add account…" name field is open.
    pub adding: bool,
    pub new_account: Entity<TextareaState>,
    /// An account call's error, under the picker.
    pub account_error: Option<String>,
    /// Probe: where its controls were painted (the roster's map).
    pub hits: Option<crate::roster::Hits>,
    /// "Copy to host…" has a target (none until Phase 3).
    pub can_copy: bool,
    menu: Option<OpenMenu>,
    ticker: Ticker,
    _subs: Vec<Subscription>,
}

impl AgentDialog {
    pub fn new(mode: AgentMode, client: Client, reduced: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = input(window, cx, "e.g. Ticket Assistant");
        let role = input(window, cx, "e.g. works through Clachan tickets and opens PRs");
        let new_account = input(window, cx, studio_core::accounts::ADD_PLACEHOLDER);
        let subs = vec![
            cx.observe(&name, |_, _, cx| cx.notify()),
            cx.observe(&role, |_, _, cx| cx.notify()),
            cx.observe(&new_account, |_, _, cx| cx.notify()),
        ];
        let focus = cx.focus_handle();
        if mode == AgentMode::New {
            name.update(cx, |s, cx| s.focus(window, cx));
        } else {
            window.focus(&focus, cx);
        }
        let mut d = AgentDialog {
            loading: matches!(mode, AgentMode::Settings { .. }),
            mode,
            client,
            focus,
            name,
            role,
            look: random_look(rand_u64()),
            folders: Vec::new(),
            allow_gh: false,
            account_id: None,
            accounts: Vec::new(),
            agent: None,
            busy: false,
            error: None,
            adding: false,
            new_account,
            account_error: None,
            hits: None,
            can_copy: false,
            menu: None,
            ticker: Ticker::new(reduced, cx),
            _subs: subs,
        };
        d.load(cx);
        d
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let c = self.client.clone();
        let id = match &self.mode {
            AgentMode::Settings { id } => Some(id.clone()),
            AgentMode::New => None,
        };
        cx.spawn(async move |this, cx| {
            let (accounts, agent) = cx
                .background_executor()
                .spawn(async move {
                    // Older engines have no accounts: an empty list (ACCT-001).
                    let accounts = c.list_accounts().unwrap_or_default();
                    let agent = id.map(|id| c.list_agents().map(|l| l.into_iter().find(|a| a.id == id)).map_err(|e| e.message));
                    (accounts, agent)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.accounts = accounts;
                match agent {
                    Some(Ok(Some(a))) => {
                        this.folders = a.allowed_folders.clone();
                        this.allow_gh = a.allow_gh;
                        this.account_id = a.account_id.clone();
                        this.agent = Some(a);
                    }
                    Some(Ok(None)) => this.error = Some(logic::NOT_FOUND.into()),
                    Some(Err(e)) => this.error = Some(logic::ipc_error(&e)),
                    None => {}
                }
                this.loading = false;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn edit(&self) -> AgentEdit {
        AgentEdit { folders: self.folders.clone(), allow_gh: self.allow_gh, account_id: self.account_id.clone() }
    }

    pub fn changed(&self) -> bool {
        logic::settings_changed(self.agent.as_ref(), &self.edit())
    }

    fn form(&self, cx: &App) -> logic::NewAgentForm {
        logic::NewAgentForm {
            name: self.name.read(cx).value().to_string(),
            role: self.role.read(cx).value().to_string(),
            host: String::new(),
            folders: self.folders.clone(),
            allow_gh: self.allow_gh,
            account_id: self.account_id.clone(),
            look: self.look.to_string(),
            busy: self.busy,
        }
    }

    pub fn can_submit(&self, cx: &App) -> bool {
        match self.mode {
            AgentMode::New => logic::new_agent(&self.form(cx)).can_create,
            AgentMode::Settings { .. } => self.changed() && !self.busy,
        }
    }

    /// AGENT-002: add a folder (trimmed, deduplicated).
    pub fn add_folder(&mut self, path: &str, cx: &mut Context<Self>) {
        self.folders = logic::add_folder(&self.folders, path);
        cx.notify();
    }

    fn pick_folder(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Allow".into()) });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(p) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |this, cx| this.add_folder(&p.to_string_lossy(), cx));
        })
        .detach();
    }

    pub fn shuffle(&mut self, cx: &mut Context<Self>) {
        let mut next = random_look(rand_u64());
        while next == self.look {
            next = random_look(rand_u64());
        }
        self.look = next;
        cx.notify();
    }

    pub fn set_gh(&mut self, on: bool, cx: &mut Context<Self>) {
        self.allow_gh = on;
        cx.notify();
    }

    /// ACCT-001: pick an option of the account select ("" = own login);
    /// "Add account…" opens the name field (ACCT-002).
    pub fn choose_account(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        if value == ADD_ACCOUNT {
            self.adding = true;
            self.new_account.update(cx, |s, cx| s.focus(window, cx));
        } else {
            self.account_id = (!value.is_empty()).then(|| value.to_string());
        }
        cx.notify();
    }

    /// ACCT-002: Escape / Cancel closes the name field.
    pub fn close_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.adding = false;
        self.new_account.update(cx, |s, cx| s.set_value("", window, cx));
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn add_field_focused(&self, window: &Window, cx: &App) -> bool {
        self.adding && gpui::Focusable::focus_handle(self.new_account.read(cx), cx).is_focused(window)
    }

    /// ACCT-002: Enter / "Add and sign in" — create the account on the host,
    /// reload the list, select it and open its sign-in dialog.
    pub fn create_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let add = studio_core::accounts::add_account(&self.new_account.read(cx).value());
        if !add.can_add {
            return;
        }
        self.account_error = None;
        let c = self.client.clone();
        let _ = window;
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_executor()
                .spawn(async move {
                    let made = c.create_account(&add.name)?;
                    Ok::<_, engine_client::EngineError>((made, c.list_accounts().unwrap_or_default()))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match r {
                    Ok((made, list)) => {
                        this.accounts = list;
                        this.account_id = Some(made.id.clone());
                        this.adding = false;
                        cx.emit(AgentDialogEvent::SignIn(Box::new(made)));
                    }
                    Err(e) => this.account_error = Some(studio_core::accounts::account_error(&e.message)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Probe: the open account menu.
    #[cfg(feature = "screenshot")]
    pub fn menu_entity(&self) -> Option<Entity<ui::menu::ContextMenu>> {
        self.menu.as_ref().map(|m| m.menu.clone())
    }

    /// Keys back to the dialog (the sign-in dialog above it closed).
    pub fn focus_dialog(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
    }

    /// After the sign-in dialog's Done: the list again (now with the email).
    pub fn reload_accounts(&mut self, cx: &mut Context<Self>) {
        let c = self.client.clone();
        cx.spawn(async move |this, cx| {
            let list = cx.background_executor().spawn(async move { c.list_accounts().unwrap_or_default() }).await;
            let _ = this.update(cx, |this, cx| {
                this.accounts = list;
                cx.notify();
            });
        })
        .detach();
    }

    /// ACCT-001's "Sign in" / "Sign in again" under a selected account.
    pub fn sign_in(&mut self, cx: &mut Context<Self>) {
        let Some(a) = self.account_id.as_ref().and_then(|id| self.accounts.iter().find(|a| &a.id == id)).cloned() else { return };
        if !self.busy {
            cx.emit(AgentDialogEvent::SignIn(Box::new(a)));
        }
    }

    pub fn picker(&self) -> AccountPicker {
        logic::account_picker(&self.accounts, self.account_id.as_deref(), None)
    }

    fn open_accounts(&mut self, at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.picker();
        let current = self.account_id.clone().unwrap_or_default();
        let items = p.options.iter().map(|o| MenuItem::action(o.value.clone(), o.label.clone()).checked(o.value == current)).collect();
        self.menu = Some(OpenMenu::new(items, at, "accounts", window, cx, |this: &mut Self, _, ev, window, cx| {
            this.menu = None;
            if let MenuEvent::Chose(v) = ev {
                this.choose_account(v, window, cx);
            }
            cx.notify();
        }));
        cx.notify();
    }

    pub fn submit(&mut self, cx: &mut Context<Self>) {
        if !self.can_submit(cx) {
            return;
        }
        self.busy = true;
        self.error = None;
        let c = self.client.clone();
        match self.mode.clone() {
            AgentMode::New => {
                let n = logic::new_agent(&self.form(cx));
                let edit = self.edit();
                let look = self.look;
                cx.spawn(async move |this, cx| {
                    let (name, role) = (n.request.name.clone(), n.request.role.clone().unwrap_or_default());
                    let r = cx.background_executor().spawn(async move { c.create_agent_with(&name, &role, &edit) }).await;
                    let _ = this.update(cx, |this, cx| match r {
                        Ok(made) => cx.emit(AgentDialogEvent::Created {
                            agent: Box::new(made.agent),
                            session: Box::new(made.session),
                            name: n.character.name,
                            role: n.character.role,
                            look,
                        }),
                        Err(e) => {
                            this.busy = false;
                            this.error = Some(logic::ipc_error(&e.message));
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            AgentMode::Settings { id } => {
                let edit = self.edit();
                cx.spawn(async move |this, cx| {
                    let r = cx.background_executor().spawn(async move { c.update_agent(&id, &edit) }).await;
                    let _ = this.update(cx, |this, cx| match r {
                        Ok(up) => cx.emit(AgentDialogEvent::Saved { restart: up.restart }),
                        Err(e) => {
                            this.busy = false;
                            this.error = Some(logic::ipc_error(&e.message));
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
        }
        cx.notify();
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if !self.busy {
            cx.emit(AgentDialogEvent::Close);
        }
    }

    /// Probe: the texts on screen.
    pub fn texts(&self) -> logic::SettingsTexts {
        let host = None;
        logic::settings_texts(self.agent.as_ref(), host, self.changed())
    }

    pub fn render_menu(&self) -> Option<AnyElement> {
        self.menu.as_ref().map(|m| m.render())
    }

    fn folders_editor(&self, cx: &mut Context<Self>) -> gpui::Div {
        let disabled = self.busy;
        let mut d = div().flex().flex_col().gap_1();
        if self.folders.is_empty() {
            d = d.child(div().text_size(px(12.)).text_color(rgb(FAINT())).child(logic::NO_FOLDERS));
        }
        for (i, f) in self.folders.iter().enumerate() {
            let f2 = f.clone();
            d = d.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py(px(3.))
                    .rounded_md()
                    .bg(rgb(BG()))
                    .child(div().flex_1().min_w_0().truncate().font_family(ui::markdown_view::MONO).text_size(px(12.)).child(f.clone()))
                    .child(div().id(("folder-remove", i)).cursor_pointer().child(icon("x", px(13.), rgb(DIM()))).on_click(cx.listener(
                        move |this, _, _, cx| {
                            if !this.busy {
                                this.folders.retain(|x| *x != f2);
                                cx.notify();
                            }
                        },
                    ))),
            );
        }
        d.child(
            div()
                .id("folder-add")
                .flex()
                .items_center()
                .gap_1()
                .w(px(130.))
                .px_2()
                .py(px(3.))
                .rounded_md()
                .border_1()
                .border_color(rgb(BORDER()))
                .text_size(px(12.))
                .cursor_pointer()
                .when(disabled, |d| d.opacity(0.5))
                .hover(|d| d.bg(rgb(SURFACE())))
                .child(icon("folder-plus", px(14.), rgb(DIM())))
                .child("Add folder…")
                .on_click(cx.listener(|this, _, _, cx| {
                    if !this.busy {
                        this.pick_folder(cx)
                    }
                })),
        )
    }

    fn gh_toggle(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let on = self.allow_gh;
        div()
            .id("gh-toggle")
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
                    .child(logic::GH_LABEL)
                    .child(div().text_size(px(11.5)).text_color(rgb(DIM())).child(logic::GH_HELP)),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.busy {
                    this.set_gh(!on, cx)
                }
            }))
    }

    fn account_select(&self, cx: &mut Context<Self>) -> gpui::Div {
        let p = self.picker();
        let current = self.account_id.clone().unwrap_or_default();
        let shown = p.options.iter().find(|o| o.value == current).map(|o| o.label.clone()).unwrap_or_default();
        let mut d = div().flex().flex_col().gap_1().child(
            div()
                .id("account-select")
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py(px(4.))
                .rounded_md()
                .bg(rgb(SURFACE()))
                .border_1()
                .border_color(rgb(BORDER()))
                .cursor_pointer()
                .child(div().flex_1().truncate().child(shown))
                .child(icon("chevron-down", px(12.), rgb(DIM())))
                .children(crate::roster::hit_el(self.hits.as_ref(), "account-select".into()))
                .on_click(cx.listener(|this, ev: &gpui::ClickEvent, window, cx| {
                    if !this.busy {
                        let p = ev.position();
                        this.open_accounts(gpui::point(p.x - px(40.), p.y + px(12.)), window, cx)
                    }
                })),
        );
        if self.adding {
            let can = studio_core::accounts::add_account(&self.new_account.read(cx).value()).can_add;
            d = d.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().child(field_box(&self.new_account, false)))
                    .child(
                        primary("account-add", "Add and sign in", can, false)
                            .children(crate::roster::hit_el(self.hits.as_ref(), "account-add".into()))
                            .on_click(cx.listener(|this, _, window, cx| this.create_account(window, cx))),
                    )
                    .child(
                        button("account-add-cancel", "Cancel", DIM())
                            .children(crate::roster::hit_el(self.hits.as_ref(), "account-add-cancel".into()))
                            .on_click(cx.listener(|this, _, window, cx| this.close_add(window, cx))),
                    ),
            );
        }
        if let Some(s) = p.status {
            let busy = self.busy;
            d = d.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().text_size(px(11.5)).text_color(rgb(if s.warn { ORANGE() } else { DIM() })).child(s.text))
                    .child(
                        button("account-sign-in", s.button, if busy { FAINT() } else { TEXT() })
                            .children(crate::roster::hit_el(self.hits.as_ref(), "account-sign-in".into()))
                            .on_click(cx.listener(|this, _, _, cx| this.sign_in(cx))),
                    ),
            );
        }
        if let Some(e) = &self.account_error {
            d = d.child(error_line(e));
        }
        d
    }
}

impl Render for AgentDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let new = self.mode == AgentMode::New;
        let busy = self.busy;
        let can = self.can_submit(cx);
        let changed = self.changed();
        let mut body = modal_shell("agent-dialog", 520.)
            .track_focus(&self.focus)
            .capture_action(cx.listener(|this, _: &Enter, window, cx| {
                cx.stop_propagation();
                if this.add_field_focused(window, cx) {
                    this.create_account(window, cx);
                } else if this.mode == AgentMode::New {
                    this.submit(cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                cx.stop_propagation();
                if this.add_field_focused(window, cx) {
                    this.close_add(window, cx);
                } else {
                    this.cancel(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &crate::chrome::DialogCancel, _, cx| this.cancel(cx)));
        if new {
            let f = self.ticker.idle(window);
            body = body
                .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child("New agent"))
                .child(help(logic::NEW_AGENT_DETAIL))
                .child(
                    div()
                        .flex()
                        .gap_4()
                        .child(div().flex().flex_col().items_center().gap_2().child(ui::avatar::avatar(self.look, 72., f, false)).child(
                            button("agent-shuffle", "Shuffle", DIM()).on_click(cx.listener(|this, _, _, cx| {
                                if !this.busy {
                                    this.shuffle(cx)
                                }
                            })),
                        ))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(label("Name"))
                                .child(field_box(&self.name, busy))
                                .child(label("What it's for (optional)"))
                                .child(field_box(&self.role, busy))
                                .child(label("Lives on"))
                                // SSH hosts are Phase 3: only this computer for now.
                                .child(
                                    div()
                                        .px_2()
                                        .py(px(4.))
                                        .rounded_md()
                                        .bg(rgb(SURFACE()))
                                        .border_1()
                                        .border_color(rgb(BORDER()))
                                        .text_color(rgb(DIM()))
                                        .child("This computer"),
                                ),
                        ),
                );
        } else {
            let t = self.texts();
            body = body.child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child(t.title.clone()));
            if let Some(d) = t.detail.clone() {
                body = body.child(help(d));
            }
            if self.loading {
                body = body.child(help("Loading…"));
            }
        }
        let show_fields = new || self.agent.is_some();
        if show_fields {
            body = body
                .child(label("Allowed folders"))
                .child(help(if new { format!("{} You can change them later.", logic::FOLDERS_HELP) } else { logic::FOLDERS_HELP.into() }))
                .child(self.folders_editor(cx));
            if new {
                body = body.child(self.gh_toggle(cx)).child(label("Claude account")).child(self.account_select(cx));
            } else {
                let t = self.texts();
                body = body
                    .child(label("Claude account"))
                    .child(self.account_select(cx))
                    .child(label("Tools"))
                    .child(self.gh_toggle(cx))
                    .children(t.permissions_note.map(help))
                    .when(changed, |d| d.child(help(logic::RESTART_NOTE)));
            }
        }
        if let Some(e) = &self.error {
            body = body.child(error_line(e));
        }
        let submit_label = if new {
            logic::new_agent(&self.form(cx)).button
        } else if busy {
            "Saving…".to_string()
        } else {
            "Save".to_string()
        };
        body = body.child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    button("agent-cancel", "Cancel", if busy { FAINT() } else { DIM() })
                        .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                )
                .child(primary("agent-submit", &submit_label, can, false).on_click(cx.listener(|this, _, _, cx| this.submit(cx)))),
        );
        if let (AgentMode::Settings { id }, Some(_)) = (&self.mode, &self.agent) {
            // AGENT-008 / AGENT-010: "Move to another host".
            let (id_e, id_c, can_copy) = (id.clone(), id.clone(), self.can_copy);
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .mt_1()
                    .pt_3()
                    .border_t_1()
                    .border_color(rgb(BORDER()))
                    .child(div().flex_1().flex().flex_col().child(label("Move to another host")).child(help(if can_copy {
                        "Save it to a file, or copy it straight to another connected host."
                    } else {
                        "Save it to a file. Copying straight to another host comes with Phase 3 (SSH)."
                    })))
                    .child(
                        button("agent-export", "Export…", if busy { FAINT() } else { TEXT() })
                            .children(crate::roster::hit_el(self.hits.as_ref(), "agent-export".into()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.busy {
                                    cx.emit(AgentDialogEvent::Export { id: id_e.clone() })
                                }
                            })),
                    )
                    .child(
                        button("agent-copy", "Copy to host…", if busy || !can_copy { FAINT() } else { TEXT() })
                            .when(!can_copy, |d| d.tooltip(crate::roster::tip(studio_core::transfer::REMOTE_LATER.into())))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.busy && this.can_copy {
                                    cx.emit(AgentDialogEvent::Copy { id: id_c.clone() })
                                }
                            })),
                    ),
            );
            let id = id.clone();
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .mt_1()
                    .pt_3()
                    .border_t_1()
                    .border_color(rgb(ERROR_BORDER()))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(label("Delete agent"))
                            .child(help("Stops its sessions and moves its home to the trash. Nothing is erased.")),
                    )
                    .child(primary("agent-delete", "Delete agent…", !busy, true).on_click(cx.listener(move |this, _, _, cx| {
                        if !this.busy {
                            cx.emit(AgentDialogEvent::AskDelete { id: id.clone() })
                        }
                    }))),
            );
        }
        div().child(body).children(self.render_menu())
    }
}

// ── Delete agent ─────────────────────────────────────────────────────────────

pub enum DeleteAgentEvent {
    /// Deleted on its host (or already gone and the user chose "Remove from team").
    Removed {
        id: String,
    },
    Close,
}

impl EventEmitter<DeleteAgentEvent> for DeleteAgentDialog {}

pub struct DeleteAgentDialog {
    pub id: String,
    client: Client,
    focus: FocusHandle,
    pub agent: Option<AgentInfo>,
    /// Its host answered without it.
    pub missing: bool,
    pub loading: bool,
    pub busy: bool,
    pub error: Option<String>,
}

impl DeleteAgentDialog {
    pub fn new(id: String, client: Client, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let c = client.clone();
        let id2 = id.clone();
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { c.list_agents().map(|l| l.into_iter().find(|a| a.id == id2)) }).await;
            let _ = this.update(cx, |this, cx| {
                match r {
                    Ok(Some(a)) => this.agent = Some(a),
                    Ok(None) => {
                        this.missing = true;
                        this.error = Some(logic::NOT_FOUND.into());
                    }
                    Err(e) => this.error = Some(logic::ipc_error(&e.message)),
                }
                this.loading = false;
                cx.notify();
            });
        })
        .detach();
        DeleteAgentDialog { id, client, focus, agent: None, missing: false, loading: true, busy: false, error: None }
    }

    pub fn texts(&self) -> logic::DeleteTexts {
        logic::delete_texts(self.agent.as_ref(), None, self.missing)
    }

    pub fn confirm(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self.missing {
            cx.emit(DeleteAgentEvent::Removed { id: self.id.clone() });
            return;
        }
        if self.agent.is_none() {
            return;
        }
        self.busy = true;
        self.error = None;
        let (c, id) = (self.client.clone(), self.id.clone());
        cx.spawn(async move |this, cx| {
            let id2 = id.clone();
            let r = cx.background_executor().spawn(async move { c.delete_agent(&id2) }).await;
            let _ = this.update(cx, |this, cx| match r {
                // false = already gone: it leaves the team either way.
                Ok(_) => cx.emit(DeleteAgentEvent::Removed { id }),
                Err(e) => {
                    this.busy = false;
                    this.error = Some(logic::ipc_error(&e.message));
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if !self.busy {
            cx.emit(DeleteAgentEvent::Close);
        }
    }
}

impl Render for DeleteAgentDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.texts();
        let busy = self.busy;
        let ready = self.missing || (self.agent.is_some() && !busy);
        let mut body = modal_shell("delete-agent-dialog", 440.)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &crate::chrome::DialogCancel, _, cx| this.cancel(cx)))
            .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child(t.title.clone()));
        for l in &t.lines {
            body = body.child(div().text_size(px(12.5)).text_color(rgb(QUOTE())).child(l.clone()));
        }
        if let Some(m) = &t.missing {
            body = body.child(div().text_size(px(12.5)).child(m.clone()));
        } else if let Some(e) = &self.error {
            body = body.child(error_line(e));
        }
        let confirm = if busy { "Deleting…".to_string() } else { t.confirm.clone() };
        body.child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(button("delete-cancel", "Cancel", DIM()).on_click(cx.listener(|this, _, _, cx| this.cancel(cx))))
                .child(primary("delete-confirm", &confirm, ready, true).on_click(cx.listener(|this, _, _, cx| this.confirm(cx)))),
        )
    }
}

// ── Characters ───────────────────────────────────────────────────────────────

pub enum CharactersEvent {
    Changed(CharacterStore),
    Close,
}

impl EventEmitter<CharactersEvent> for CharactersDialog {}

const NAME_MAX: usize = 24;
const ROLE_MAX: usize = 32;

pub struct CharactersDialog {
    pub store: CharacterStore,
    pub selected: String,
    focus: FocusHandle,
    pub name: Entity<TextareaState>,
    pub role: Entity<TextareaState>,
    /// Set while the fields are filled from the selection (their change events are ours).
    syncing: bool,
    /// Where the characters came from (the Electron import), if anywhere.
    pub source: Option<String>,
    ticker: Ticker,
    _subs: Vec<Subscription>,
}

impl CharactersDialog {
    pub fn new(
        store: CharacterStore,
        initial: Option<String>,
        source: Option<String>,
        reduced: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = input(window, cx, "e.g. Mia");
        let role = input(window, cx, "e.g. Release assistant");
        let subs = vec![
            cx.subscribe_in(&name, window, |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::Change) && !this.syncing {
                    this.edit_field(true, window, cx);
                }
            }),
            cx.subscribe_in(&role, window, |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::Change) && !this.syncing {
                    this.edit_field(false, window, cx);
                }
            }),
        ];
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let selected = initial
            .filter(|id| store.get(id).is_some())
            .or_else(|| store.characters.first().map(|c| c.id.clone()))
            .unwrap_or_else(|| studio_core::characters::GENERIC_ID.into());
        let mut d = CharactersDialog {
            store,
            selected: String::new(),
            focus,
            name,
            role,
            syncing: false,
            source,
            ticker: Ticker::new(reduced, cx),
            _subs: subs,
        };
        d.select(selected, window, cx);
        d
    }

    pub fn current(&self) -> Character {
        self.store.get(&self.selected).cloned().unwrap_or_else(Character::generic)
    }

    pub fn select(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = id;
        let c = self.current();
        self.syncing = true;
        self.name.update(cx, |s, cx| s.set_value(c.name.clone(), window, cx));
        self.role.update(cx, |s, cx| s.set_value(c.role.clone(), window, cx));
        self.syncing = false;
        // A freshly created character lands nameless: put the caret in its name.
        if !c.is_generic() && c.name.is_empty() {
            self.name.update(cx, |s, cx| s.focus(window, cx));
        }
        cx.notify();
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(CharactersEvent::Changed(self.store.clone()));
        cx.notify();
    }

    fn edit_field(&mut self, name: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (input, max) = if name { (&self.name, NAME_MAX) } else { (&self.role, ROLE_MAX) };
        let v = input.read(cx).value().to_string();
        let clipped: String = v.chars().take(max).collect();
        if clipped != v {
            self.syncing = true;
            input.update(cx, |s, cx| s.set_value(clipped.clone(), window, cx));
            self.syncing = false;
        }
        let id = self.selected.clone();
        let ok = if name {
            self.store.update_character(&id, Some(&clipped), None, None)
        } else {
            self.store.update_character(&id, None, Some(&clipped), None)
        };
        if ok {
            self.changed(cx);
        }
    }

    /// CHAR-004 "New character": a random face, selected, caret in its name.
    pub fn new_character(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let c = Character {
            id: studio_core::characters::new_character_id(crate::workspace::now_ms_u64(), rand_u64()),
            look: random_look(rand_u64()).into(),
            ..Default::default()
        };
        let id = self.store.add_character(c);
        self.changed(cx);
        self.select(id, window, cx);
    }

    pub fn set_look(&mut self, look: &str, cx: &mut Context<Self>) {
        let id = self.selected.clone();
        if self.store.update_character(&id, None, None, Some(look)) {
            self.changed(cx);
        }
    }

    pub fn randomize(&mut self, cx: &mut Context<Self>) {
        let cur = self.current().look;
        let mut next = random_look(rand_u64());
        while next == cur {
            next = random_look(rand_u64());
        }
        self.set_look(next, cx);
    }

    pub fn duplicate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = studio_core::characters::new_character_id(crate::workspace::now_ms_u64(), rand_u64());
        if let Some(id) = self.store.duplicate(&self.selected.clone(), id) {
            self.changed(cx);
            self.select(id, window, cx);
        }
    }

    pub fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.selected.clone();
        self.store.remove_character(&id);
        self.changed(cx);
        self.select(studio_core::characters::GENERIC_ID.into(), window, cx);
    }

    pub fn view(&self) -> logic::CharactersDialog {
        logic::characters_dialog(&self.store, &self.selected)
    }
}

impl Render for CharactersDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let v = self.view();
        let cur = self.current();
        let generic = cur.is_generic();
        let f = self.ticker.idle(window);
        let row = |r: &logic::CharacterRow, c: &Character, cx: &mut Context<Self>| {
            let id = r.id.clone();
            let selected = r.id == v.selected;
            div()
                .id(SharedString::from(format!("char-row-{}", r.id)))
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py(px(4.))
                .rounded_md()
                .cursor_pointer()
                .when(selected, |d| d.bg(rgb(SURFACE())))
                .hover(|d| d.bg(rgb(HOVER())))
                .child(ui::avatar::still(c.animal(), 30.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(r.label.clone()))
                        .child(div().truncate().text_size(px(11.)).text_color(rgb(DIM())).child(r.sub.clone())),
                )
                .when(r.count > 0, |d| {
                    d.child(
                        div()
                            .px(px(6.))
                            .rounded(px(8.))
                            .bg(rgb(BG()))
                            .text_size(px(10.5))
                            .text_color(rgb(DIM()))
                            .child(r.count.to_string()),
                    )
                })
                .on_click(cx.listener(move |this, _, window, cx| this.select(id.clone(), window, cx)))
        };
        let mut list = div().id("char-list").w(px(220.)).flex_none().flex().flex_col().gap_1().max_h(px(440.)).overflow_y_scroll();
        let generic_c = Character::generic();
        list = list.child(row(&v.rows[0], &generic_c, cx));
        list = list.child(div().mt_2().px_2().text_size(px(11.)).text_color(rgb(FAINT())).child("Your characters"));
        if self.store.characters.is_empty() {
            list = list.child(div().px_2().text_size(px(12.)).text_color(rgb(DIM())).child("None yet."));
        }
        for (r, c) in v.rows.iter().skip(1).zip(self.store.characters.clone()) {
            list = list.child(row(r, &c, cx));
        }
        list = list.child(div().mt_2().child(
            button("char-new", "+ New character", DIM()).on_click(cx.listener(|this, _, window, cx| this.new_character(window, cx))),
        ));
        let mut editor = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().flex().justify_center().py_2().child(ui::avatar::avatar(cur.animal(), 160., f, false)));
        if generic {
            editor = editor.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(12.5))
                    .text_color(rgb(DIM()))
                    .child(icon("lock", px(13.), rgb(DIM())))
                    .child("Shown for every session that has no character assigned."),
            );
        } else {
            let mut faces = div().id("char-faces").flex().flex_wrap().gap_1().max_h(px(150.)).overflow_y_scroll();
            for a in ANIMALS {
                let on = cur.look == a;
                faces = faces.child(
                    div()
                        .id(SharedString::from(format!("face-{a}")))
                        .p(px(2.))
                        .rounded_md()
                        .cursor_pointer()
                        .border_1()
                        .border_color(rgb(if on { ACCENT() } else { PANEL() }))
                        .hover(|d| d.bg(rgb(SURFACE())))
                        .tooltip(move |_, cx| cx.new(|_| crate::chrome::Tip(studio_core::characters::animal_label(a).into())).into())
                        .child(ui::avatar::still(a, 30.))
                        .on_click(cx.listener(move |this, _, _, cx| this.set_look(a, cx))),
                );
            }
            editor = editor
                .child(label("Name"))
                .child(field_box(&self.name, false))
                .child(label("Role"))
                .child(field_box(&self.role, false))
                .child(label("Face"))
                .child(faces)
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(button("char-randomize", "Randomize", DIM()).on_click(cx.listener(|this, _, _, cx| this.randomize(cx))))
                        .child(
                            button("char-duplicate", "Duplicate", DIM())
                                .on_click(cx.listener(|this, _, window, cx| this.duplicate(window, cx))),
                        )
                        .child(div().flex_1())
                        .child(button("char-delete", "Delete", RED()).on_click(cx.listener(|this, _, window, cx| this.delete(window, cx)))),
                )
                .children(v.assigned.clone().map(help));
        }
        modal_shell("characters-dialog", 720.)
            .track_focus(&self.focus)
            .capture_action(cx.listener(|_, _: &Escape, _, cx| {
                cx.stop_propagation();
                cx.emit(CharactersEvent::Close);
            }))
            .capture_action(cx.listener(|_, _: &Enter, _, cx| cx.stop_propagation()))
            .on_action(cx.listener(|_, _: &crate::chrome::DialogCancel, _, cx| cx.emit(CharactersEvent::Close)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .child(icon("users", px(15.), rgb(TEXT())))
                    .child("Characters"),
            )
            .child(help(
                "Give sessions a face. Create a character here, then assign it from a session's right-click menu (Character). Characters are stored on this machine.",
            ))
            .children(self.source.clone().map(|s| div().text_size(px(11.)).text_color(rgb(FAINT())).child(s)))
            .child(div().flex().gap_4().child(list).child(editor))
            .child(
                div().flex().justify_end().child(
                    button("char-done", "Done", ACCENT()).on_click(cx.listener(|_, _, _, cx| cx.emit(CharactersEvent::Close))),
                ),
            )
    }
}
