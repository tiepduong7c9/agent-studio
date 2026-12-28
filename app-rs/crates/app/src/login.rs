//! ACCT-003 / PLAN D19: "Sign in: <account>" without a visible terminal.
//! Claude's own login (the engine's `accountLoginCommand`, or for this
//! machine's own login the same command without CLAUDE_CONFIG_DIR) still runs
//! in a shell in a hidden PTY (`host::pty` + `studio_core::terminal`); the
//! dialog shows only what it needs from it (`studio_core::signin`): an
//! "Open sign-in page" button for the link the login prints, the code field
//! with Send code (the CLI reads the code with echo off), one status line,
//! Start again / Done, and the raw output behind a collapsed "Details" for
//! troubleshooting. Nothing the login prints, and no code, is ever logged.

use crate::workspace::button;
use engine_client::api::ClaudeAccount;
use engine_client::Client;
use futures::channel::mpsc::unbounded;
use futures::StreamExt;
use gpui::{
    div, prelude::*, px, rgb, Context, Entity, EventEmitter, FocusHandle, FontWeight, MouseButton, ScrollHandle, SharedString,
    Subscription, Window,
};
use gpui_component::input::{Enter, Escape, InputEvent, Textarea, TextareaState};
use host::pty::{shell_of, Pty, PtySpec};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use studio_core::accounts::{self as logic, login_code_state, CODE_SENT};
use studio_core::signin::{sign_in_view, Phase, SignInState, SignInView};
use studio_core::terminal::Screen;
use ui::theme::*;

pub const COLS: u16 = 80;
pub const ROWS: u16 = 14;

/// The dialog's explanation (no terminal to point at any more).
pub const DETAIL: &str =
    "Sign in with the Claude account this should use: open the sign-in page, sign in, and paste the code it shows here.";

/// Whose login the dialog runs.
#[derive(Clone, Debug)]
pub enum LoginTarget {
    /// An added account (the engine builds the command).
    Account(ClaudeAccount),
    /// This machine's own login, with the command to run.
    Own { command: String },
}

impl LoginTarget {
    pub fn name(&self) -> &str {
        match self {
            LoginTarget::Account(a) => &a.name,
            LoginTarget::Own { .. } => "Your Claude login",
        }
    }

    #[cfg_attr(not(feature = "screenshot"), allow(dead_code))]
    pub fn account_id(&self) -> Option<&str> {
        match self {
            LoginTarget::Account(a) => Some(&a.id),
            LoginTarget::Own { .. } => None,
        }
    }
}

pub enum LoginEvent {
    /// Done: the dialog closed (`signed_in`: the login said so).
    Done { signed_in: bool },
}

impl EventEmitter<LoginEvent> for LoginDialog {}

pub struct LoginDialog {
    pub target: LoginTarget,
    /// The PTY's environment (the sandbox's; None = this process's).
    env: Option<BTreeMap<String, String>>,
    pub command: Option<String>,
    pub error: Option<String>,
    pub screen: Arc<Mutex<Screen>>,
    pty: Option<Arc<Pty>>,
    /// Bumped by "Start again": output of an older run is dropped.
    pub run: u64,
    /// The shell exited (its code).
    pub exited: Option<Option<u32>>,
    pub code: Entity<TextareaState>,
    pub sent: bool,
    /// The raw output is shown ("Details" opened).
    pub details: bool,
    /// Open links in the browser (off in the sandbox: they are only recorded).
    open_links: bool,
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// The last sign-in page asked for (probe).
    pub opened: Option<String>,
    /// Probe: where its controls were painted (the roster's map).
    pub hits: Option<crate::roster::Hits>,
    _subs: Vec<Subscription>,
}

impl LoginDialog {
    pub fn new(
        client: Client,
        target: LoginTarget,
        env: Option<BTreeMap<String, String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let code = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 1).placeholder(logic::login_dialog(None, "").placeholder));
        let subs = vec![cx.subscribe(&code, |this, _, ev: &InputEvent, cx| {
            // Typing again clears "Code sent" (Electron: setSent(false) on change).
            if matches!(ev, InputEvent::Change) {
                this.sent = false;
            }
            cx.notify();
        })];
        let focus = cx.focus_handle();
        code.update(cx, |s, cx| s.focus(window, cx));
        let mut command = None;
        match &target {
            LoginTarget::Own { command: c } => command = Some(c.clone()),
            LoginTarget::Account(a) => {
                let id = a.id.clone();
                cx.spawn(async move |this, cx| {
                    let r = cx.background_executor().spawn(async move { client.account_login_command(&id) }).await;
                    let _ = this.update(cx, |this, cx| {
                        match r {
                            Ok(cmd) => {
                                this.command = Some(cmd);
                                this.start(cx);
                            }
                            Err(e) => this.error = Some(logic::account_error(&e.message)),
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
        let open_links = env.is_none();
        let mut d = LoginDialog {
            target,
            env,
            command,
            error: None,
            screen: Arc::new(Mutex::new(Screen::new(COLS as usize, ROWS as usize))),
            pty: None,
            run: 0,
            exited: None,
            code,
            sent: false,
            details: false,
            open_links,
            focus,
            scroll: ScrollHandle::new(),
            opened: None,
            hits: None,
            _subs: subs,
        };
        if d.command.is_some() {
            d.start(cx);
        }
        d
    }

    /// Run the login in a fresh hidden shell: the command typed, then Enter.
    fn start(&mut self, cx: &mut Context<Self>) {
        let Some(command) = self.command.clone() else { return };
        self.run += 1;
        let run = self.run;
        self.screen = Arc::new(Mutex::new(Screen::new(COLS as usize, ROWS as usize)));
        self.exited = None;
        let home = || std::env::var_os("HOME").map(Into::into).unwrap_or_else(|| std::path::PathBuf::from("/"));
        let cwd = match &self.target {
            LoginTarget::Account(a) => Some(std::path::PathBuf::from(&a.config_dir)).filter(|p| p.is_dir()).unwrap_or_else(home),
            LoginTarget::Own { .. } => self.env.as_ref().and_then(|e| e.get("HOME")).map(Into::into).unwrap_or_else(home),
        };
        let spec = PtySpec { program: shell_of(self.env.as_ref()), args: vec![], cwd, env: self.env.clone(), cols: COLS, rows: ROWS };
        let (tx, mut rx) = unbounded::<Option<Option<u32>>>();
        let screen = self.screen.clone();
        let t2 = tx.clone();
        let spawned = Pty::spawn(
            &spec,
            move |bytes| {
                screen.lock().map(|mut s| s.feed(&bytes)).ok();
                let _ = tx.unbounded_send(None);
            },
            move |code| {
                let _ = t2.unbounded_send(Some(code));
            },
        );
        match spawned {
            Ok(pty) => self.pty = Some(Arc::new(pty)),
            Err(e) => {
                self.error = Some(format!("Couldn't start the sign-in: {e}"));
                return;
            }
        }
        // The command is typed once the shell has drawn its prompt (typed ahead,
        // it would be echoed twice), or after 2 s if it draws nothing.
        let typed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let type_command = move |pty: Option<&Arc<Pty>>, typed: &std::sync::atomic::AtomicBool| {
            if let Some(p) = pty {
                if !typed.swap(true, std::sync::atomic::Ordering::SeqCst) {
                    let _ = p.write(format!("{command}\r").as_bytes());
                }
            }
        };
        let (tc, ty) = (type_command.clone(), typed.clone());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(2000)).await;
            let _ = this.update(cx, |this, _| {
                if this.run == run {
                    tc(this.pty.as_ref(), &ty);
                }
            });
        })
        .detach();
        cx.spawn(async move |this, cx| {
            while let Some(first) = rx.next().await {
                let mut exit = first;
                while let Ok(m) = rx.try_recv() {
                    if m.is_some() {
                        exit = m;
                    }
                }
                let alive = this
                    .update(cx, |this, cx| {
                        if this.run != run {
                            return false;
                        }
                        type_command(this.pty.as_ref(), &typed);
                        if let Some(code) = exit {
                            this.exited = Some(code);
                        }
                        this.scroll.scroll_to_bottom();
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !alive {
                    break;
                }
            }
        })
        .detach();
    }

    /// "Start again": a rejected code ends the login; rerun it.
    pub fn restart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.command.is_none() {
            return;
        }
        if let Some(p) = self.pty.take() {
            p.kill();
        }
        self.code.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        self.sent = false;
        self.error = None;
        self.start(cx);
        cx.notify();
    }

    pub fn started(&self) -> bool {
        self.pty.is_some() && self.exited.is_none()
    }

    pub fn code_text(&self, cx: &gpui::App) -> String {
        self.code.read(cx).value().to_string()
    }

    pub fn code_state(&self, cx: &gpui::App) -> logic::CodeState {
        login_code_state(&self.code_text(cx), self.sent, self.started())
    }

    /// What the dialog shows for the hidden login now.
    pub fn view(&self) -> SignInView {
        let (text, links) = self.screen.lock().map(|s| (s.text(), s.links())).unwrap_or_default();
        let exited = self.exited.map(|c| c.map(i64::from));
        sign_in_view(&SignInState {
            text: &text,
            links: &links,
            started: self.started(),
            exited,
            sent: self.sent,
            error: self.error.as_deref(),
        })
    }

    /// "Send code" / Enter in the field: the cleaned code + CR into the login.
    pub fn send_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let st = self.code_state(cx);
        let (Some(input), true, Some(pty)) = (st.input, st.can_send, self.pty.clone()) else { return };
        let _ = pty.write(input.as_bytes());
        self.code.update(cx, |s, cx| s.set_value("", window, cx));
        // After the observer's reset from clearing the field.
        self.sent = true;
        cx.notify();
    }

    /// "Open sign-in page".
    pub fn open_page(&mut self, cx: &mut Context<Self>) {
        let Some(url) = self.view().url else { return };
        if self.open_links {
            cx.open_url(&url);
        }
        self.opened = Some(url);
        cx.notify();
    }

    pub fn done(&mut self, cx: &mut Context<Self>) {
        let signed_in = self.view().phase == Phase::SignedIn;
        if let Some(p) = self.pty.take() {
            p.kill();
        }
        cx.emit(LoginEvent::Done { signed_in });
    }

    /// The hidden terminal's text ("Details", probe).
    #[cfg_attr(not(feature = "screenshot"), allow(dead_code))]
    pub fn terminal_text(&self) -> String {
        self.screen.lock().map(|s| s.text()).unwrap_or_default()
    }

    fn hit(&self, key: &str) -> Option<gpui::AnyElement> {
        crate::roster::hit_el(self.hits.as_ref(), key.into())
    }

    fn details_pane(&self) -> gpui::Stateful<gpui::Div> {
        let rows: Vec<String> =
            self.screen.lock().map(|s| s.lines().iter().map(|r| r.cells.iter().collect::<String>()).collect()).unwrap_or_default();
        let mut pane = div()
            .id("login-details-text")
            .max_h(px(180.))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px_2()
            .py(px(6.))
            .rounded_md()
            .bg(rgb(TERMINAL_BG()))
            .border_1()
            .border_color(rgb(BORDER()))
            .font_family(ui::markdown_view::MONO)
            .text_size(px(11.5))
            .line_height(px(15.))
            .text_color(rgb(DIM()));
        for (i, r) in rows.into_iter().enumerate() {
            pane = pane.child(div().id(("login-row", i)).whitespace_nowrap().child(if r.is_empty() { " ".to_string() } else { r }));
        }
        pane
    }
}

impl Render for LoginDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = logic::login_dialog(None, self.target.name()).title;
        let st = self.code_state(cx);
        let v = self.view();
        let started = self.started();
        let has_cmd = self.command.is_some();
        let status_color = match v.phase {
            Phase::Failed => RED(),
            Phase::SignedIn => GREEN(),
            _ => DIM(),
        };
        let code_box = div()
            .flex_1()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(rgb(SURFACE()))
            .border_1()
            .border_color(rgb(BORDER()))
            .when(!started, |d| d.opacity(0.6))
            .capture_action(cx.listener(|this, _: &Enter, window, cx| {
                cx.stop_propagation();
                this.send_code(window, cx);
            }))
            .capture_action(cx.listener(|_, _: &Escape, _, cx| cx.stop_propagation()))
            .child(Textarea::new(&self.code).appearance(false).disabled(!started))
            .children(self.hit("login-code"));
        // The no-'#' warning stays; "Sent." is the status line now.
        let hint = st.hint.filter(|h| *h != CODE_SENT);
        let open = div()
            .id("login-open")
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .py(px(8.))
            .rounded_md()
            .text_size(px(13.5))
            .font_weight(FontWeight::SEMIBOLD)
            .when(v.can_open, |d| d.bg(rgb(BUTTON())).text_color(rgb(ON_ACCENT())).cursor_pointer())
            .when(!v.can_open, |d| d.bg(rgb(SURFACE())).text_color(rgb(FAINT())))
            .child(ui::assets::icon("square-arrow-out-up-right", px(14.), rgb(if v.can_open { ON_ACCENT() } else { FAINT() })))
            .child("Open sign-in page")
            .children(self.hit("login-open"))
            .on_click(cx.listener(|this, _, _, cx| this.open_page(cx)));
        let details_toggle = div()
            .id("login-details")
            .flex()
            .items_center()
            .gap_1()
            .cursor_pointer()
            .text_size(px(11.5))
            .text_color(rgb(DIM()))
            .child(ui::assets::icon(if self.details { "chevron-down" } else { "chevron-right" }, px(12.), rgb(DIM())))
            .child("Details")
            .children(self.hit("login-details"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.details = !this.details;
                if this.details {
                    this.scroll.scroll_to_bottom();
                }
                cx.notify();
            }));
        div()
            .id("login-dialog")
            .track_focus(&self.focus)
            .key_context("LoginDialog")
            .w(px(520.))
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
            // Drawn over another dialog: clicks stay here; keys go to the focused
            // field (the dialog below is not an ancestor).
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_action(|_: &crate::TogglePalette, _, cx| cx.stop_propagation())
            .on_action(|_: &crate::ToggleSwitcher, _, cx| cx.stop_propagation())
            .on_action(|_: &crate::ToggleBoard, _, cx| cx.stop_propagation())
            .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child(title))
            .child(div().text_size(px(12.)).text_color(rgb(DIM())).child(DETAIL))
            .child(open)
            .child(
                div().flex().items_center().gap_2().child(code_box).child(
                    button("login-send", "Send code", if st.can_send { ACCENT() } else { FAINT() })
                        .children(self.hit("login-send"))
                        .on_click(cx.listener(|this, _, window, cx| this.send_code(window, cx))),
                ),
            )
            .children(hint.map(|h| div().text_size(px(11.5)).text_color(rgb(DIM())).child(SharedString::from(h))))
            .child(
                div()
                    .id("login-status")
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(12.5))
                    .text_color(rgb(status_color))
                    .when(v.phase == Phase::SignedIn, |d| d.child(ui::assets::icon("circle-check", px(14.), rgb(GREEN()))))
                    .when(v.phase == Phase::Failed, |d| d.child(ui::assets::icon("triangle-alert", px(14.), rgb(RED()))))
                    .when(matches!(v.phase, Phase::Starting | Phase::CodeSent), |d| {
                        d.child(ui::assets::icon("loader-circle", px(14.), rgb(DIM())))
                    })
                    .child(v.line.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(details_toggle)
                    .child(div().flex_1())
                    .child(
                        button("login-restart", "Start again", if has_cmd { DIM() } else { FAINT() })
                            .children(self.hit("login-restart"))
                            .on_click(cx.listener(|this, _, window, cx| this.restart(window, cx))),
                    )
                    .child(
                        button("login-done", "Done", ACCENT())
                            .children(self.hit("login-done"))
                            .on_click(cx.listener(|this, _, _, cx| this.done(cx))),
                    ),
            )
            .when(self.details, |d| d.child(self.details_pane()))
    }
}

impl Drop for LoginDialog {
    fn drop(&mut self) {
        if let Some(p) = self.pty.take() {
            p.kill();
        }
    }
}
