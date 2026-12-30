//! P3-M1 (SSH-001…003, SSH-006 part; PLAN D25, D27): SSH hosts in the app.
//!
//! - **Connect host…** (gear menu; the Remote Hosts dialog comes in P3-M2):
//!   Electron's fields — Host (a name, an address or a `~/.ssh/config` alias),
//!   Port, Username, Password, Private key — plus the saved hosts to pick from.
//!   ssh resolves the fields (`ssh -G`), connects (`host::ssh`, one
//!   ControlMaster per host), then runs one command (`$HOME`, `uname -sm`) and
//!   reads its output: P3-M1 ends there (the engine on the host is P3-M2).
//! - **ssh's questions** (askpass → `host::ssh_auth::Broker` → here): a
//!   password, a key passphrase, an unknown host key with its fingerprint (D27;
//!   a changed key is refused by ssh and shown as an error). One dialog at a
//!   time; others wait in order.
//! - **Status**: an item per host in the status bar (connecting / connected /
//!   lost) with Reconnect / Disconnect.
//! - **Saved hosts** (`remote-hosts.json`, Electron's shape + `alias`): saved
//!   after a successful connect; Electron's own list imported once and from the
//!   gear's Re-import (D27), read-only, its encrypted passwords ignored.
//!
//! The sandbox never touches the real `~/.ssh` (its own `-F` config, known_hosts
//! and no agent) or the Keychain (memory only).

use crate::agents::{help, modal_shell, primary};
use crate::workspace::{button, Msg, Workspace};
use futures::channel::mpsc::UnboundedSender;
use gpui::{div, prelude::*, px, rgb, AnyElement, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, Subscription, Window};
use gpui_component::input::{Enter, Escape, IndentInline, Input, InputEvent, InputState, OutdentInline};
use host::askpass;
use host::secrets::{MemoryStore, SecretStore};
use host::ssh::{ExecOpts, HostEvent, Ssh, SshSetup};
use host::ssh_auth::{Broker, UiAnswer, UiRequest};
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;
use studio_core::ssh::{self as logic, FormTarget, HostInfo, HostState, Prompt, SavedHost, SshError};
use ui::assets::icon;
use ui::menu::{MenuEvent, MenuItem, OpenMenu};
use ui::theme::*;

pub const HOSTS_FILE: &str = "remote-hosts.json";
/// When Electron's hosts were last imported (D27: once, then on Re-import).
const IMPORT_MARK: &str = "remote-hosts-import.json";

/// Messages from the SSH threads to the UI.
pub enum HostsMsg {
    Event(String, HostEvent),
    Ask(UiRequest, Sender<UiAnswer>),
    Done { req: u64, result: Result<Connected, SshError> },
}

pub struct Connected {
    pub saved: SavedHost,
    pub info: Option<HostInfo>,
    /// Saving the password failed.
    pub note: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Status {
    pub state: HostState,
    pub label: String,
    pub info: Option<HostInfo>,
    pub error: Option<SshError>,
}

pub struct HostsCtl {
    pub ssh: Arc<Ssh>,
    pub broker: Arc<Broker>,
    _server: Option<askpass::Server>,
    /// Why SSH can't work at all (no askpass socket).
    pub setup_error: Option<String>,
    pub saved: Vec<SavedHost>,
    path: Option<PathBuf>,
    pub status: BTreeMap<String, Status>,
    pub connect: Option<(Entity<ConnectDialog>, Subscription)>,
    pub ask: Option<(Entity<AskDialog>, Subscription)>,
    queue: VecDeque<(UiRequest, Sender<UiAnswer>)>,
    next_req: u64,
    /// The connect the dialog waits for.
    pub pending: Option<u64>,
    pub home: String,
    /// Probe: the last message a host action showed.
    pub last_note: Option<String>,
}

/// The sandbox's own ssh config: no agent, its own known_hosts, never the
/// user's `~/.ssh/config`.
fn sandbox_config(root: &Path) -> Option<PathBuf> {
    let p = root.join("ssh_config");
    let text = format!(
        "Host *\n  IdentityAgent none\n  UserKnownHostsFile {}\n  GlobalKnownHostsFile /dev/null\n",
        root.join("known_hosts").display()
    );
    std::fs::write(&p, text).ok().map(|_| p)
}

impl HostsCtl {
    pub fn new(data_dir: Option<&Path>, sandbox_root: Option<&Path>, tx: UnboundedSender<Msg>) -> HostsCtl {
        let control_dir = match data_dir {
            Some(d) => host::ssh::control_dir_for(d),
            None => PathBuf::from(format!("/tmp/agent-studio-rs-{}", std::process::id())),
        };
        let mut setup = SshSetup::new(control_dir.clone());
        // AGENT_STUDIO_SSH_CONFIG: another `-F` file (development).
        setup.config_file =
            std::env::var_os("AGENT_STUDIO_SSH_CONFIG").map(PathBuf::from).or_else(|| sandbox_root.and_then(sandbox_config));
        if sandbox_root.is_some() {
            setup.env_remove.push("SSH_AUTH_SOCK".into());
        }
        let ssh = Arc::new(Ssh::new(setup.clone()));
        let store: Option<Arc<dyn SecretStore>> =
            if sandbox_root.is_some() { Some(Arc::new(MemoryStore::default())) } else { host::secrets::platform_store() };
        let t = tx.clone();
        let broker = Arc::new(Broker::new(
            store,
            Arc::new(move |r: UiRequest| {
                let (stx, srx) = std::sync::mpsc::channel();
                if t.unbounded_send(Msg::Hosts(HostsMsg::Ask(r, stx))).is_err() {
                    return UiAnswer::Cancel;
                }
                srx.recv().unwrap_or(UiAnswer::Cancel)
            }),
        ));
        // Runs on the SSH threads: a connect attempt's questions end with it
        // (secrets to remember are saved once it succeeded — also for the
        // reconnects nobody started from a dialog).
        let (t, b) = (tx.clone(), broker.clone());
        ssh.set_listener(Arc::new(move |id: &str, ev: &HostEvent| {
            let done = match ev {
                HostEvent::Connected => Some(true),
                HostEvent::Lost(_) | HostEvent::Closed => Some(false),
                HostEvent::Connecting => None,
            };
            if let Some(Some(note)) = done.map(|ok| b.finish(id, ok)) {
                let text = format!("The password wasn't saved: {note}");
                let _ = t.unbounded_send(Msg::Toast(crate::chrome::ToastKind::Warn, text, None));
            }
            let _ = t.unbounded_send(Msg::Hosts(HostsMsg::Event(id.to_string(), ev.clone())));
        }));
        let mut setup_error = None;
        let server = match std::env::current_exe() {
            Ok(exe) => match askpass::Server::start(&control_dir, host::ssh_auth::handler(ssh.clone(), broker.clone())) {
                Ok(s) => {
                    setup.env = s.env(&exe);
                    Some(s)
                }
                Err(e) => {
                    setup_error = Some(format!("SSH prompts can't be shown: {e}"));
                    None
                }
            },
            Err(e) => {
                setup_error = Some(format!("SSH prompts can't be shown: {e}"));
                None
            }
        };
        ssh.set_setup(setup);
        let path = data_dir.map(|d| d.join(HOSTS_FILE));
        let saved = path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| logic::parse_saved_hosts(&t)).unwrap_or_default();
        let home = match sandbox_root {
            Some(r) => r.to_string_lossy().into_owned(),
            None => std::env::var("HOME").unwrap_or_default(),
        };
        // Masters a crashed run left behind.
        let s2 = ssh.clone();
        std::thread::spawn(move || s2.cleanup_stale());
        HostsCtl {
            ssh,
            broker,
            _server: server,
            setup_error,
            saved,
            path,
            status: BTreeMap::new(),
            connect: None,
            ask: None,
            queue: VecDeque::new(),
            next_req: 0,
            pending: None,
            home,
            last_note: None,
        }
    }

    fn save(&self) {
        if let Some(p) = &self.path {
            crate::roster::write_atomic(p, &logic::saved_hosts_json(&self.saved));
        }
    }

    fn label_of(&self, id: &str) -> String {
        self.saved.iter().find(|h| h.id() == id).map(|h| h.label()).unwrap_or_else(|| id.to_string())
    }

    /// D27: Electron's saved hosts merged in (once at the first start, or
    /// `force` from the gear's Re-import). Returns how many were added, None
    /// when there was nothing to read.
    pub fn import_electron(&mut self, electron: &Path, data_dir: &Path, force: bool) -> Option<usize> {
        let mark = data_dir.join(IMPORT_MARK);
        if !force && mark.exists() {
            return None;
        }
        // Read-only: the file's text is copied into memory, nothing is written there.
        let text = std::fs::read_to_string(electron.join(HOSTS_FILE)).ok();
        let hosts = text.as_deref().map(logic::parse_saved_hosts).unwrap_or_default();
        let added = logic::import_hosts(&mut self.saved, &hosts);
        if added > 0 {
            self.save();
        }
        let stamp = serde_json::json!({ "importedAt": crate::workspace::now_ms_u64(), "found": hosts.len(), "added": added });
        crate::roster::write_atomic(&mark, &stamp.to_string());
        text.is_some().then_some(added)
    }
}

// ── the Connect dialog (SSH-001) ─────────────────────────────────────────────

pub enum ConnectEvent {
    Connect { form: FormTarget, password: Option<String> },
    Cancel,
}

impl EventEmitter<ConnectEvent> for ConnectDialog {}

pub struct ConnectDialog {
    pub host: Entity<InputState>,
    pub port: Entity<InputState>,
    pub user: Entity<InputState>,
    pub password: Entity<InputState>,
    pub key: Entity<InputState>,
    pub connecting: bool,
    /// ssh's output under an error is shown.
    pub details: bool,
    pub error: Option<SshError>,
    pub saved: Vec<SavedHost>,
    focus: FocusHandle,
    pub hits: Option<crate::roster::Hits>,
    _subs: Vec<Subscription>,
}

fn field(window: &mut Window, cx: &mut Context<ConnectDialog>, placeholder: &str, masked: bool) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).placeholder(placeholder.to_string()).masked(masked))
}

impl ConnectDialog {
    pub fn new(saved: Vec<SavedHost>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let host = field(window, cx, "server.example.com or an ~/.ssh/config Host", false);
        // Empty = the ssh config's port (22 by default).
        let port = field(window, cx, "22", false);
        let user = field(window, cx, "from your ssh config, or your login name", false);
        let password = field(window, cx, "Leave empty to use key / agent", true);
        let key = field(window, cx, "~/.ssh/id_ed25519 (optional)", false);
        let mut subs = Vec::new();
        for f in [&host, &port, &user, &password, &key] {
            subs.push(cx.subscribe(f, |this, _, ev: &InputEvent, cx| match ev {
                InputEvent::PressEnter { .. } => this.submit(cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }));
        }
        host.update(cx, |s, cx| s.focus(window, cx));
        ConnectDialog {
            host,
            port,
            user,
            password,
            key,
            connecting: false,
            details: false,
            error: None,
            saved,
            focus: cx.focus_handle(),
            hits: None,
            _subs: subs,
        }
    }

    fn fields(&self) -> [&Entity<InputState>; 5] {
        [&self.host, &self.port, &self.user, &self.password, &self.key]
    }

    pub fn text(f: &Entity<InputState>, cx: &gpui::App) -> String {
        f.read(cx).value().to_string()
    }

    pub fn can_connect(&self, cx: &gpui::App) -> bool {
        logic::connect_enabled(&Self::text(&self.host, cx), self.connecting)
    }

    pub fn submit(&mut self, cx: &mut Context<Self>) {
        if !self.can_connect(cx) {
            return;
        }
        let t = |f: &Entity<InputState>| Self::text(f, cx);
        match logic::form_target(&t(&self.host), &t(&self.port), &t(&self.user), &t(&self.key)) {
            Ok(form) => {
                let pw = t(&self.password);
                self.error = None;
                self.connecting = true;
                cx.emit(ConnectEvent::Connect { form, password: (!pw.is_empty()).then_some(pw) });
            }
            Err(e) => self.error = Some(SshError::new(logic::ErrorKind::Other, e)),
        }
        cx.notify();
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if !self.connecting {
            cx.emit(ConnectEvent::Cancel);
        }
    }

    /// Fill the fields from a saved host.
    pub fn pick(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(h) = self.saved.get(i).cloned() else { return };
        let port = h.port.filter(|p| *p != logic::DEFAULT_PORT).map(|p| p.to_string()).unwrap_or_default();
        let vals = [h.destination().to_string(), port, h.username.clone(), String::new(), h.private_key_path.clone().unwrap_or_default()];
        for (f, v) in self.fields().into_iter().zip(vals) {
            f.update(cx, |s, cx| s.set_value(v, window, cx));
        }
        self.error = None;
        cx.notify();
    }

    /// Fill a field by name (probe).
    #[cfg_attr(not(feature = "screenshot"), allow(dead_code))]
    pub fn set(&mut self, name: &str, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        let f = match name {
            "host" => &self.host,
            "port" => &self.port,
            "user" => &self.user,
            "password" => &self.password,
            _ => &self.key,
        };
        f.update(cx, |s, cx| s.set_value(value.to_string(), window, cx));
        cx.notify();
    }

    fn tab(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let fields = self.fields();
        let i = fields.iter().position(|f| f.read(cx).focus_handle(cx).is_focused(window)).unwrap_or(0);
        let n = fields.len();
        let next = if back { (i + n - 1) % n } else { (i + 1) % n };
        let f = fields[next].clone();
        f.update(cx, |s, cx| s.focus(window, cx));
    }

    fn hit(&self, key: &str) -> Option<AnyElement> {
        crate::roster::hit_el(self.hits.as_ref(), key.into())
    }
}

fn input_box(input: &Entity<InputState>, disabled: bool) -> gpui::Div {
    div()
        .px_2()
        .py_1()
        .rounded_md()
        .bg(rgb(SURFACE()))
        .border_1()
        .border_color(rgb(BORDER()))
        .when(disabled, |d| d.opacity(0.6))
        .child(Input::new(input).appearance(false).disabled(disabled))
}

fn row(label: &str, input: AnyElement) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .child(div().w(px(92.)).flex_none().text_size(px(12.5)).text_color(rgb(DIM())).child(label.to_string()))
        .child(div().flex_1().min_w_0().child(input))
}

/// The message; ssh's own lines only when `details` is open.
pub(crate) fn error_box(e: &SshError, details: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id("ssh-error")
        .flex()
        .flex_col()
        .gap_1()
        .px_2()
        .py_1()
        .rounded_md()
        .bg(rgb(ERROR_BG()))
        .text_size(px(12.))
        .text_color(rgb(RED()))
        .child(e.message.clone())
        .when_some(e.detail.clone().filter(|_| details), |d, t| {
            d.child(
                div()
                    .id("ssh-error-detail")
                    .max_h(px(160.))
                    .overflow_y_scroll()
                    .font_family(ui::markdown_view::MONO)
                    .text_size(px(11.))
                    .text_color(rgb(DIM()))
                    .child(t),
            )
        })
}

impl Render for ConnectDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.connecting;
        let can = self.can_connect(cx);
        let mut d = modal_shell("connect-dialog", 500.)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &crate::chrome::DialogCancel, _, cx| this.cancel(cx)))
            .capture_action(cx.listener(|this, _: &Escape, _, cx| {
                cx.stop_propagation();
                this.cancel(cx);
            }))
            .capture_action(cx.listener(|this, _: &Enter, _, cx| {
                cx.stop_propagation();
                this.submit(cx);
            }))
            .capture_action(cx.listener(|this, _: &IndentInline, window, cx| {
                cx.stop_propagation();
                this.tab(false, window, cx);
            }))
            .capture_action(cx.listener(|this, _: &OutdentInline, window, cx| {
                cx.stop_propagation();
                this.tab(true, window, cx);
            }))
            .on_action(|_: &crate::TogglePalette, _, cx| cx.stop_propagation())
            .on_action(|_: &crate::ToggleSwitcher, _, cx| cx.stop_propagation())
            .on_action(|_: &crate::ToggleBoard, _, cx| cx.stop_propagation())
            .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child("Connect to SSH Remote"));
        if !self.saved.is_empty() {
            let mut chips = div().flex().flex_wrap().gap_1();
            for (i, h) in self.saved.iter().enumerate() {
                let id = h.id();
                let tip = if h.alias.is_some() { id.clone() } else { h.destination().to_string() };
                chips = chips.child(
                    div()
                        .id(("saved-host", i))
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py(px(2.))
                        .rounded_md()
                        .border_1()
                        .border_color(rgb(BORDER()))
                        .text_size(px(12.))
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(SURFACE())))
                        .child(icon("server", px(12.), rgb(DIM())))
                        .child(h.label())
                        .tooltip(move |_, cx| cx.new(|_| crate::chrome::Tip(tip.clone().into())).into())
                        .children(self.hit(&format!("saved-host-{i}")))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if !this.connecting {
                                this.pick(i, window, cx)
                            }
                        })),
                );
            }
            d = d.child(div().flex().flex_col().gap_1().child(help("Saved hosts")).child(chips));
        }
        d = d
            .child(row("Host", input_box(&self.host, busy).children(self.hit("ssh-host")).into_any_element()))
            .child(row("Port", input_box(&self.port, busy).into_any_element()))
            .child(row("Username", input_box(&self.user, busy).into_any_element()))
            .child(row("Password", input_box(&self.password, busy).into_any_element()))
            .child(row("Private key", input_box(&self.key, busy).into_any_element()))
            .child(help(
                "Your ~/.ssh/config, ssh-agent and known_hosts are used as in a terminal. A new host's key is shown for you to confirm; a changed key is refused.",
            ));
        if let Some(e) = &self.error {
            d = d.child(error_box(e, self.details));
            if e.detail.is_some() {
                let open = self.details;
                d = d.child(
                    div()
                        .id("ssh-details")
                        .flex()
                        .items_center()
                        .gap_1()
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .text_color(rgb(DIM()))
                        .child(icon(if open { "chevron-down" } else { "chevron-right" }, px(12.), rgb(DIM())))
                        .child("Details (ssh's output)")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.details = !this.details;
                            cx.notify();
                        })),
                );
            }
        }
        d.child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    button("ssh-cancel", "Cancel", if busy { FAINT() } else { DIM() })
                        .children(self.hit("ssh-cancel"))
                        .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                )
                .child(
                    primary("ssh-connect", if busy { "Connecting…" } else { "Connect" }, can, false)
                        .children(self.hit("ssh-connect"))
                        .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
                ),
        )
    }
}

// ── ssh's questions (askpass) ────────────────────────────────────────────────

pub enum AskEvent {
    Answer(UiAnswer),
}

impl EventEmitter<AskEvent> for AskDialog {}

pub struct AskDialog {
    #[cfg_attr(not(feature = "screenshot"), allow(dead_code))]
    pub req: UiRequest,
    pub view: logic::PromptView,
    pub host_key: Option<logic::HostKeyView>,
    pub input: Option<Entity<InputState>>,
    pub remember: bool,
    focus: FocusHandle,
    pub hits: Option<crate::roster::Hits>,
    _subs: Vec<Subscription>,
}

impl AskDialog {
    pub fn new(req: UiRequest, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let view = logic::prompt_view(&req.prompt, &req.label, req.retry, req.can_remember);
        let host_key = match &req.prompt {
            Prompt::HostKey(h) => Some(logic::host_key_view(h, &req.label)),
            _ => None,
        };
        let focus = cx.focus_handle();
        let mut subs = Vec::new();
        let input = view.secret.then(|| {
            let i = cx.new(|cx| InputState::new(window, cx).masked(true));
            subs.push(cx.subscribe(&i, |this, _, ev: &InputEvent, cx| match ev {
                InputEvent::PressEnter { .. } => this.submit(cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }));
            i.update(cx, |s, cx| s.focus(window, cx));
            i
        });
        if input.is_none() {
            focus.focus(window, cx);
        }
        AskDialog { req, remember: view.remember, view, host_key, input, focus, hits: None, _subs: subs }
    }

    pub fn submit(&mut self, cx: &mut Context<Self>) {
        let ans = match &self.input {
            Some(i) => UiAnswer::Text { value: i.read(cx).value().to_string(), remember: self.remember && self.view.remember },
            None => UiAnswer::Yes,
        };
        cx.emit(AskEvent::Answer(ans));
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        cx.emit(AskEvent::Answer(UiAnswer::Cancel));
    }

    fn hit(&self, key: &str) -> Option<AnyElement> {
        crate::roster::hit_el(self.hits.as_ref(), key.into())
    }
}

impl Render for AskDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let v = &self.view;
        let host_key = self.host_key.is_some();
        let mut d = modal_shell("ask-dialog", 470.)
            .track_focus(&self.focus)
            .capture_action(cx.listener(|this, _: &Escape, _, cx| {
                cx.stop_propagation();
                this.cancel(cx);
            }))
            .capture_action(cx.listener(|this, _: &Enter, _, cx| {
                cx.stop_propagation();
                this.submit(cx);
            }))
            .on_action(cx.listener(|this, _: &crate::chrome::DialogCancel, _, cx| this.cancel(cx)))
            .on_action(cx.listener(|this, _: &crate::chrome::DialogConfirm, _, cx| this.submit(cx)))
            .on_action(|_: &crate::TogglePalette, _, cx| cx.stop_propagation())
            .on_action(|_: &crate::ToggleSwitcher, _, cx| cx.stop_propagation())
            .on_action(|_: &crate::ToggleBoard, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icon(
                        if host_key { "shield-question-mark" } else { "lock" },
                        px(16.),
                        rgb(if host_key { ORANGE() } else { ACCENT() }),
                    ))
                    .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child(v.title.clone())),
            );
        match &self.host_key {
            Some(h) => {
                for (i, l) in h.lines.iter().enumerate() {
                    d = d.child(div().id(("hk-line", i)).text_size(px(12.5)).child(l.clone()));
                }
                d = d.child(
                    div()
                        .id("hk-fingerprint")
                        .px_2()
                        .py(px(6.))
                        .rounded_md()
                        .bg(rgb(SURFACE()))
                        .border_1()
                        .border_color(rgb(BORDER()))
                        .font_family(ui::markdown_view::MONO)
                        .text_size(px(12.))
                        .child(h.fingerprint.clone()),
                );
            }
            None => d = d.child(div().text_size(px(12.5)).text_color(rgb(DIM())).child(v.detail.clone())),
        }
        if let Some(r) = &v.retry {
            d = d.child(div().text_size(px(12.)).text_color(rgb(RED())).child(r.clone()));
        }
        if let Some(i) = &self.input {
            d = d.child(input_box(i, false).children(self.hit("ask-input")));
        }
        if v.remember {
            let on = self.remember;
            d = d.child(
                div()
                    .id("ask-remember")
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .text_size(px(12.5))
                    .child(icon(if on { "square-check" } else { "square" }, px(15.), rgb(if on { ACCENT() } else { DIM() })))
                    .child("Remember in Keychain")
                    .children(self.hit("ask-remember"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.remember = !this.remember;
                        cx.notify();
                    })),
            );
        }
        d.child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    button("ask-cancel", "Cancel", DIM())
                        .children(self.hit("ask-cancel"))
                        .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                )
                .child(
                    primary("ask-submit", &v.submit, true, false)
                        .children(self.hit("ask-submit"))
                        .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
                ),
        )
    }
}

// ── the workspace side ───────────────────────────────────────────────────────

impl Workspace {
    /// SSH-001: the gear's "Connect host…".
    pub(crate) fn open_connect_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hosts.connect.is_some() {
            return;
        }
        let saved = self.hosts.saved.clone();
        let d = cx.new(|cx| ConnectDialog::new(saved, window, cx));
        #[cfg(feature = "screenshot")]
        d.update(cx, |d, _| d.hits = Some(self.roster.hits.clone()));
        if let Some(e) = &self.hosts.setup_error {
            let e = SshError::new(logic::ErrorKind::Other, e.clone());
            d.update(cx, |d, _| d.error = Some(e));
        }
        let sub = cx.subscribe_in(&d, window, |this, _, ev: &ConnectEvent, window, cx| match ev {
            ConnectEvent::Cancel => {
                this.hosts.connect = None;
                this.hosts.pending = None;
                this.refocus(window, cx);
                cx.notify();
            }
            ConnectEvent::Connect { form, password } => this.hosts_connect(form.clone(), password.clone(), cx),
        });
        self.hosts.connect = Some((d, sub));
        cx.notify();
    }

    fn hosts_tx(&self) -> UnboundedSender<Msg> {
        self.tx.clone()
    }

    /// Resolve → connect → run one command, in the background.
    pub(crate) fn hosts_connect(&mut self, form: FormTarget, password: Option<String>, cx: &mut Context<Self>) {
        self.hosts.next_req += 1;
        let req = self.hosts.next_req;
        self.hosts.pending = Some(req);
        let (ssh, broker, tx, home) = (self.hosts.ssh.clone(), self.hosts.broker.clone(), self.hosts_tx(), self.hosts.home.clone());
        crate::workspace::bg_spawn(cx, move || {
            let result = (|| {
                let resolved = ssh.resolve(&form)?;
                let saved = logic::saved_from(&form, &resolved);
                connect_saved(&ssh, &broker, &saved, &home, password)
            })();
            let _ = tx.unbounded_send(Msg::Hosts(HostsMsg::Done { req, result }));
        });
    }

    /// A saved host again (the status item's Reconnect).
    pub(crate) fn hosts_reconnect(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(saved) = self.hosts.saved.iter().find(|h| h.id() == id).cloned() else { return };
        self.hosts.next_req += 1;
        let req = self.hosts.next_req;
        let (ssh, broker, tx, home) = (self.hosts.ssh.clone(), self.hosts.broker.clone(), self.hosts_tx(), self.hosts.home.clone());
        crate::workspace::bg_spawn(cx, move || {
            let result = connect_saved(&ssh, &broker, &saved, &home, None);
            let _ = tx.unbounded_send(Msg::Hosts(HostsMsg::Done { req, result }));
        });
    }

    pub(crate) fn hosts_disconnect(&mut self, id: &str, cx: &mut Context<Self>) {
        let (ssh, id) = (self.hosts.ssh.clone(), id.to_string());
        crate::workspace::bg_spawn(cx, move || ssh.disconnect(&id));
    }

    pub(crate) fn hosts_msg(&mut self, m: HostsMsg, window: &mut Window, cx: &mut Context<Self>) {
        match m {
            HostsMsg::Event(id, ev) => {
                let label = self.hosts.label_of(&id);
                match ev {
                    HostEvent::Closed => {
                        self.hosts.status.remove(&id);
                    }
                    ev => {
                        let st = self.hosts.status.entry(id.clone()).or_insert(Status {
                            state: HostState::Connecting,
                            label,
                            info: None,
                            error: None,
                        });
                        match ev {
                            HostEvent::Connecting => st.state = HostState::Connecting,
                            HostEvent::Connected => {
                                st.state = HostState::Connected;
                                st.error = None;
                            }
                            HostEvent::Lost(e) => {
                                // A first connect that failed isn't a host yet.
                                if st.state == HostState::Connecting && st.info.is_none() && self.hosts.pending.is_some() {
                                    self.hosts.status.remove(&id);
                                } else {
                                    st.state = HostState::Lost;
                                    st.error = Some(e);
                                }
                            }
                            HostEvent::Closed => {}
                        }
                    }
                }
            }
            HostsMsg::Ask(req, answer) => {
                self.hosts.queue.push_back((req, answer));
                self.hosts_next_question(window, cx);
            }
            HostsMsg::Done { req, result } => {
                let for_dialog = self.hosts.pending == Some(req);
                if for_dialog {
                    self.hosts.pending = None;
                }
                match result {
                    Ok(c) => {
                        let id = c.saved.id();
                        let label = c.saved.label();
                        logic::upsert_host(&mut self.hosts.saved, c.saved);
                        self.hosts.save();
                        let st = self.hosts.status.entry(id).or_insert(Status {
                            state: HostState::Connected,
                            label: label.clone(),
                            info: None,
                            error: None,
                        });
                        st.state = HostState::Connected;
                        st.label = label.clone();
                        st.error = None;
                        st.info = c.info.clone();
                        let what = c.info.as_ref().map(|i| format!(" ({})", i.system)).unwrap_or_default();
                        let text = format!("Connected to {label}{what}");
                        eprintln!("[ssh] {text}");
                        self.hosts.last_note = Some(text.clone());
                        if for_dialog {
                            self.hosts.connect = None;
                            self.refocus(window, cx);
                        }
                        self.chrome.toast(crate::chrome::ToastKind::Info, text, None, cx);
                        if let Some(n) = c.note {
                            self.chrome.toast(crate::chrome::ToastKind::Warn, format!("The password wasn't saved: {n}"), None, cx);
                        }
                    }
                    Err(e) => {
                        eprintln!("[ssh] connect failed: {}", e.message);
                        self.hosts.last_note = Some(e.message.clone());
                        match (&self.hosts.connect, for_dialog) {
                            (Some((d, _)), true) => d.update(cx, |d, cx| {
                                d.connecting = false;
                                d.error = Some(e);
                                // The fields were disabled: typing (or Escape) goes on in Host.
                                d.host.update(cx, |s, cx| s.focus(window, cx));
                                cx.notify();
                            }),
                            _ => self.chrome.toast(crate::chrome::ToastKind::Warn, e.message.clone(), e.detail.clone(), cx),
                        }
                    }
                }
            }
        }
        cx.notify();
    }

    fn hosts_next_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hosts.ask.is_some() {
            return;
        }
        let Some((req, answer)) = self.hosts.queue.pop_front() else { return };
        let d = cx.new(|cx| AskDialog::new(req, window, cx));
        #[cfg(feature = "screenshot")]
        d.update(cx, |d, _| d.hits = Some(self.roster.hits.clone()));
        let sub = cx.subscribe_in(&d, window, move |this, _, ev: &AskEvent, window, cx| {
            let AskEvent::Answer(a) = ev;
            let _ = answer.send(a.clone());
            this.hosts.ask = None;
            this.hosts_next_question(window, cx);
            if this.hosts.ask.is_none() {
                this.refocus(window, cx);
            }
            cx.notify();
        });
        self.hosts.ask = Some((d, sub));
        cx.notify();
    }

    /// The host dialogs, above every other one (the question above the Connect dialog).
    pub(crate) fn render_hosts_modal(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view: AnyElement = match (&self.hosts.ask, &self.hosts.connect) {
            (Some((d, _)), _) => d.clone().into_any_element(),
            (None, Some((d, _))) => d.clone().into_any_element(),
            _ => return None,
        };
        let asking = self.hosts.ask.is_some();
        Some(
            div()
                .id("hosts-overlay")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::rgba(0x0000_0066))
                .occlude()
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        // A backdrop click closes the Connect dialog (not a question).
                        if !asking {
                            if let Some(d) = this.hosts.connect.as_ref().map(|(d, _)| d.clone()) {
                                d.update(cx, |d, cx| d.cancel(cx));
                            }
                        }
                    }),
                )
                .child(view)
                .into_any_element(),
        )
    }

    /// The status bar's host items.
    pub(crate) fn render_host_items(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        for (i, (id, st)) in self.hosts.status.iter().enumerate() {
            let color = match st.state {
                HostState::Connected => GREEN(),
                HostState::Connecting => ORANGE(),
                HostState::Lost => RED(),
            };
            let tip = match (&st.info, &st.error) {
                (_, Some(e)) if st.state == HostState::Lost => format!("{} — {}", id, e.message),
                (Some(info), _) => format!("{id} — {} · {}", info.system, info.home),
                _ => id.clone(),
            };
            let id2 = id.clone();
            out.push(
                div()
                    .id(("host-item", i))
                    .flex()
                    .items_center()
                    .gap_1()
                    .h_full()
                    .px_2()
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(SURFACE())))
                    .child(icon("server", px(12.), rgb(DIM())))
                    .child(div().whitespace_nowrap().child(st.label.clone()))
                    .child(div().size(px(7.)).rounded_full().bg(rgb(color)))
                    .child(div().text_color(rgb(FAINT())).child(logic::state_label(st.state)))
                    .tooltip(move |_, cx| cx.new(|_| crate::chrome::Tip(tip.clone().into())).into())
                    .children(self.roster.hit(format!("host-item-{i}")))
                    .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
                        let at = ev.position();
                        this.open_ssh_host_menu(id2.clone(), gpui::point(at.x, at.y - px(110.)), window, cx)
                    }))
                    .into_any_element(),
            );
        }
        out
    }

    pub(crate) fn open_ssh_host_menu(&mut self, id: String, at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(st) = self.hosts.status.get(&id).cloned() else { return };
        let mut items = Vec::new();
        let head = match &st.info {
            Some(i) => format!("{} · {}", id, i.system),
            None => id.clone(),
        };
        items.push(MenuItem::action("host-info", head).enabled(false).icon("server"));
        if let (HostState::Lost, Some(e)) = (st.state, &st.error) {
            items.push(MenuItem::action("host-error", e.message.clone()).enabled(false));
        }
        items.push(MenuItem::Separator);
        if st.state == HostState::Lost {
            items.push(MenuItem::action("host-reconnect", "Reconnect").icon("refresh-cw"));
        }
        items.push(MenuItem::action("host-disconnect", "Disconnect").icon("unplug"));
        self.chrome.menu = Some(OpenMenu::new(items, at, format!("host:{id}"), window, cx, move |this: &mut Self, _, ev, _, cx| {
            this.chrome.menu = None;
            if let MenuEvent::Chose(c) = ev {
                match c.as_str() {
                    "host-reconnect" => this.hosts_reconnect(&id, cx),
                    "host-disconnect" => this.hosts_disconnect(&id, cx),
                    _ => {}
                }
            }
            cx.notify();
        }));
        cx.notify();
    }

    /// D27: Electron's saved hosts, from the startup import or the gear's Re-import.
    pub(crate) fn hosts_import(&mut self, force: bool, cx: &mut Context<Self>) {
        let (Some(data), Some(electron)) = (self.import.data_dir.clone(), self.import.electron.clone()) else { return };
        if let Some(n) = self.hosts.import_electron(&electron, &data, force) {
            eprintln!("[import] {n} SSH host(s) from Agent Studio (Electron)");
            if force && n > 0 {
                let text = format!("Imported {n} SSH host{} from Agent Studio (Electron)", if n == 1 { "" } else { "s" });
                self.chrome.toast(crate::chrome::ToastKind::Info, text, None, cx);
            }
        }
    }

    /// Quit: every master ends.
    pub(crate) fn hosts_shutdown(&self) {
        self.hosts.ssh.shutdown();
    }
}

/// Connect a saved host and run the first command.
fn connect_saved(
    ssh: &Arc<Ssh>,
    broker: &Arc<Broker>,
    saved: &SavedHost,
    home: &str,
    password: Option<String>,
) -> Result<Connected, SshError> {
    let target = saved.target(home);
    broker.begin(&target.id, &target.label, password);
    let r = ssh.connect(&target);
    let note = broker.finish(&target.id, r.is_ok());
    let h = r?;
    let out = h.exec_sh(logic::INFO_COMMAND, &ExecOpts::timeout(Duration::from_secs(15)))?;
    Ok(Connected { saved: saved.clone(), info: logic::parse_info(&out.stdout_text()), note })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_config_never_points_at_the_real_ssh_folder() {
        let dir = std::env::temp_dir().join(format!("as-hosts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = sandbox_config(&dir).unwrap();
        let text = std::fs::read_to_string(p).unwrap();
        assert!(text.contains("IdentityAgent none"));
        assert!(text.contains(&dir.join("known_hosts").to_string_lossy().to_string()));
        assert!(!text.contains("~/.ssh"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
