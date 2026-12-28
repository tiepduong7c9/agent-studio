//! ACCT-003: "Sign in: <account>" — Claude's own login (the engine's
//! `accountLoginCommand`) typed into a shell in a small terminal pane
//! (`host::pty` + `studio_core::terminal`, PLAN D11), and the code field that
//! types a pasted sign-in code into it (the CLI reads it with echo off).
//! "Start again" reruns the login in a fresh terminal; "Done" closes and the
//! account list reloads. Keys inside stay inside (the dialog below never sees
//! them). Nothing the terminal shows is logged.

use crate::workspace::button;
use engine_client::api::ClaudeAccount;
use engine_client::Client;
use futures::channel::mpsc::unbounded;
use futures::StreamExt;
use gpui::{
    div, prelude::*, px, rgb, ClipboardItem, Context, Entity, EventEmitter, FocusHandle, FontWeight, KeyDownEvent, MouseButton,
    ScrollHandle, SharedString, Subscription, Window,
};
use gpui_component::input::{Enter, Escape, InputEvent, Textarea, TextareaState};
use host::pty::{shell_of, Pty, PtySpec};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use studio_core::accounts::{self as logic, login_code_state};
use studio_core::terminal::{key_bytes, paste_bytes, Screen};
use ui::theme::*;

pub const COLS: u16 = 80;
pub const ROWS: u16 = 14;
const LINE_H: f32 = 16.;

pub enum LoginEvent {
    Done,
}

impl EventEmitter<LoginEvent> for LoginDialog {}

pub struct LoginDialog {
    pub account: ClaudeAccount,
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
    pub term_focus: FocusHandle,
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// The last link a click opened (probe).
    pub opened: Option<String>,
    /// Probe: where its controls were painted (the roster's map).
    pub hits: Option<crate::roster::Hits>,
    _subs: Vec<Subscription>,
}

impl LoginDialog {
    pub fn new(
        client: Client,
        account: ClaudeAccount,
        env: Option<BTreeMap<String, String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let code = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 1).placeholder(logic::login_dialog(None, "").placeholder));
        let subs = vec![cx.subscribe(&code, |this, _, ev: &InputEvent, cx| {
            // Typing again clears "Sent." (Electron: setSent(false) on change).
            if matches!(ev, InputEvent::Change) {
                this.sent = false;
            }
            cx.notify();
        })];
        let term_focus = cx.focus_handle();
        let focus = cx.focus_handle();
        window.focus(&term_focus, cx);
        let id = account.id.clone();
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
        LoginDialog {
            account,
            env,
            command: None,
            error: None,
            screen: Arc::new(Mutex::new(Screen::new(COLS as usize, ROWS as usize))),
            pty: None,
            run: 0,
            exited: None,
            code,
            sent: false,
            term_focus,
            focus,
            scroll: ScrollHandle::new(),
            opened: None,
            hits: None,
            _subs: subs,
        }
    }

    /// Run the login in a fresh shell: the command typed, then Enter (as
    /// Electron's TerminalView `initialInput`).
    fn start(&mut self, cx: &mut Context<Self>) {
        let Some(command) = self.command.clone() else { return };
        self.run += 1;
        let run = self.run;
        self.screen = Arc::new(Mutex::new(Screen::new(COLS as usize, ROWS as usize)));
        self.exited = None;
        let cwd = std::path::PathBuf::from(&self.account.config_dir);
        let cwd = if cwd.is_dir() { cwd } else { std::env::var_os("HOME").map(Into::into).unwrap_or_else(|| "/".into()) };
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
            Ok(pty) => {
                self.pty = Some(Arc::new(pty));
            }
            Err(e) => {
                self.error = Some(format!("Couldn't start a terminal: {e}"));
                return;
            }
        }
        // The command is typed once the shell has drawn its prompt (typed ahead,
        // the terminal would echo it twice), or after 2 s if it draws nothing.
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
                // Coalesce a burst of output into one redraw.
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
        self.code.update(cx, |s, cx| s.set_value("", window, cx));
        self.sent = false;
        self.start(cx);
        window.focus(&self.term_focus, cx);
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

    /// "Send code" / Enter in the field: the cleaned code + CR into the terminal.
    pub fn send_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let st = self.code_state(cx);
        let (Some(input), true, Some(pty)) = (st.input, st.can_send, self.pty.clone()) else { return };
        let _ = pty.write(input.as_bytes());
        self.code.update(cx, |s, cx| s.set_value("", window, cx));
        // After the observer's reset from clearing the field.
        self.sent = true;
        cx.notify();
    }

    pub fn done(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.pty.take() {
            p.kill();
        }
        cx.emit(LoginEvent::Done);
    }

    /// Bytes typed into the terminal pane (probe and keys).
    pub fn type_bytes(&self, bytes: &[u8]) {
        if let Some(p) = &self.pty {
            let _ = p.write(bytes);
        }
    }

    pub fn terminal_text(&self) -> String {
        self.screen.lock().map(|s| s.text()).unwrap_or_default()
    }

    fn on_key(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let m = k.modifiers;
        if m.platform && k.key == "v" {
            if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                let bracketed = self.screen.lock().map(|s| s.bracketed_paste).unwrap_or(false);
                self.type_bytes(&paste_bytes(&text, bracketed));
            }
            cx.stop_propagation();
            return;
        }
        if m.platform && k.key == "c" {
            let text = self.terminal_text();
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            cx.stop_propagation();
            return;
        }
        if let Some(b) = key_bytes(&k.key, k.key_char.as_deref(), m.control, m.alt, m.platform) {
            self.type_bytes(&b);
            cx.stop_propagation();
        }
    }

    fn terminal(&self, window: &Window, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let focused = self.term_focus.is_focused(window);
        let (rows, cursor) = match self.screen.lock() {
            Ok(s) => {
                let rows: Vec<(String, Option<String>)> =
                    s.lines().iter().enumerate().map(|(i, r)| (r.cells.iter().collect::<String>(), s.link_at_row(i))).collect();
                (rows, s.cursor())
            }
            Err(_) => (Vec::new(), (0, 0)),
        };
        let mut pane = div()
            .id("login-terminal")
            .key_context("Terminal")
            .track_focus(&self.term_focus)
            .on_key_down(cx.listener(Self::on_key))
            // Bound keys reach the terminal as bytes, not the window's actions.
            .on_action(cx.listener(|this, _: &crate::chrome::DialogCancel, _, cx| {
                this.type_bytes(b"\x1b");
                cx.stop_propagation();
            }))
            .on_action(cx.listener(|this, _: &crate::chrome::DialogConfirm, _, cx| {
                this.type_bytes(b"\r");
                cx.stop_propagation();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.term_focus, cx);
                    cx.notify();
                }),
            )
            .h(px(ROWS as f32 * LINE_H + 12.))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px_2()
            .py(px(6.))
            .rounded_md()
            .bg(rgb(TERMINAL_BG()))
            .border_1()
            .border_color(rgb(if focused { ACCENT() } else { BORDER() }))
            .font_family(ui::markdown_view::MONO)
            .text_size(px(12.))
            .line_height(px(LINE_H))
            .text_color(rgb(TEXT()))
            .children(crate::roster::hit_el(self.hits.as_ref(), "login-terminal".into()));
        for (i, (text, link)) in rows.into_iter().enumerate() {
            let mut row = div().id(("term-row", i)).h(px(LINE_H)).flex().whitespace_nowrap().overflow_hidden();
            if focused && i == cursor.0 {
                let chars: Vec<char> = text.chars().collect();
                let before: String = chars.iter().take(cursor.1).collect();
                let pad = cursor.1.saturating_sub(chars.len());
                let at = chars.get(cursor.1).map_or(" ".to_string(), |c| c.to_string());
                let after: String = chars.iter().skip(cursor.1 + 1).collect();
                row = row
                    .child(format!("{before}{}", " ".repeat(pad)))
                    .child(div().bg(rgb(TEXT())).text_color(rgb(BG())).child(at))
                    .child(after);
            } else {
                row = row.child(if text.is_empty() { " ".to_string() } else { text });
            }
            if let Some(url) = link {
                row = row.cursor_pointer().text_color(rgb(ACCENT())).on_click(cx.listener(move |this, _, _, cx| {
                    this.opened = Some(url.clone());
                    cx.open_url(&url);
                }));
            }
            pane = pane.child(row);
        }
        pane
    }
}

impl Render for LoginDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = logic::login_dialog(None, &self.account.name);
        let st = self.code_state(cx);
        let started = self.started();
        let has_cmd = self.command.is_some();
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
            .children(crate::roster::hit_el(self.hits.as_ref(), "login-code".into()));
        div()
            .id("login-dialog")
            .track_focus(&self.focus)
            .key_context("LoginDialog")
            .w(px(660.))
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
            // terminal or field (the dialog below is not an ancestor).
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_action(|_: &crate::TogglePalette, _, cx| cx.stop_propagation())
            .on_action(|_: &crate::ToggleSwitcher, _, cx| cx.stop_propagation())
            .on_action(|_: &crate::ToggleBoard, _, cx| cx.stop_propagation())
            .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child(t.title))
            .child(div().text_size(px(12.)).text_color(rgb(DIM())).child(t.detail))
            .children(
                self.error
                    .clone()
                    .map(|e| div().px_2().py_1().rounded_md().bg(rgb(ERROR_BG())).text_size(px(12.)).text_color(rgb(RED())).child(e)),
            )
            .child(self.terminal(window, cx))
            .child(
                div().flex().items_center().gap_2().child(code_box).child(
                    button("login-send", "Send code", if st.can_send { ACCENT() } else { FAINT() })
                        .children(crate::roster::hit_el(self.hits.as_ref(), "login-send".into()))
                        .on_click(cx.listener(|this, _, window, cx| this.send_code(window, cx))),
                ),
            )
            .children(st.hint.map(|h| div().text_size(px(11.5)).text_color(rgb(DIM())).child(SharedString::from(h))))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        button("login-restart", "Start again", if has_cmd { DIM() } else { FAINT() })
                            .children(crate::roster::hit_el(self.hits.as_ref(), "login-restart".into()))
                            .on_click(cx.listener(|this, _, window, cx| this.restart(window, cx))),
                    )
                    .child(
                        button("login-done", "Done", ACCENT())
                            .children(crate::roster::hit_el(self.hits.as_ref(), "login-done".into()))
                            .on_click(cx.listener(|this, _, _, cx| this.done(cx))),
                    ),
            )
    }
}

impl Drop for LoginDialog {
    fn drop(&mut self) {
        if let Some(p) = self.pty.take() {
            p.kill();
        }
    }
}
