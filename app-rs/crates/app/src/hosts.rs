//! P3-M1 (SSH-001…003, SSH-006 part; PLAN D25, D27): SSH hosts in the app.
//!
//! - **Connect host…** (the Remote Hosts dialog, `remote_hosts.rs`, P3-M2):
//!   Electron's fields — Host (a name, an address or a `~/.ssh/config` alias),
//!   Port, Username, Password, Private key — plus the saved hosts to pick from.
//!   ssh resolves the fields (`ssh -G`), connects (`host::ssh`, one
//!   ControlMaster per host), then (P3-M2, SSH-003) installs / starts the
//!   engine there and opens the tunnel (`host::remote`) — provisioning errors
//!   show in the dialog, and a failed first connect is torn down.
//! - **ssh's questions** (askpass → `host::ssh_auth::Broker` → here): a
//!   password, a key passphrase, an unknown host key with its fingerprint (D27;
//!   a changed key is refused by ssh and shown as an error). One dialog at a
//!   time; others wait in order.
//! - **Status**: the hosts' states live in `remote_hosts.rs` (the Hub): the
//!   Remote Hosts dialog and one status bar item.
//! - **Saved hosts** (`remote-hosts.json`, Electron's shape + `alias`): saved
//!   after a successful connect; Electron's own list imported once and from the
//!   gear's Re-import (D27), read-only, its encrypted passwords ignored.
//!
//! The sandbox never touches the real `~/.ssh` (its own `-F` config, known_hosts
//! and no agent) or the Keychain (memory only).

use crate::agents::{help, modal_shell, primary};
use crate::remote_hosts::{RemoteCfg, RemoteConn, RemoteMsg};
use crate::workspace::{button, Msg};
use engine_client::Client;
use futures::channel::mpsc::UnboundedSender;
use gpui::{div, prelude::*, px, rgb, AnyElement, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, Subscription, Window};
use gpui_component::input::{Enter, Escape, IndentInline, Input, InputEvent, InputState, OutdentInline};
use host::askpass;
use host::remote::RemoteError;
use host::secrets::{MemoryStore, SecretStore};
use host::ssh::{HostEvent, Ssh, SshSetup};
use host::ssh_auth::{Broker, UiAnswer, UiRequest};
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use studio_core::remote::Step;
use studio_core::ssh::{self as logic, FormTarget, HostInfo, Prompt, SavedHost, SshError};
use ui::assets::icon;
use ui::theme::*;

pub const HOSTS_FILE: &str = "remote-hosts.json";
/// When Electron's hosts were last imported (D27: once, then on Re-import).
const IMPORT_MARK: &str = "remote-hosts-import.json";

/// Messages from the SSH threads to the UI.
pub enum HostsMsg {
    Event(String, HostEvent),
    Ask(UiRequest, Sender<UiAnswer>),
    /// A manual connect resolved its host (`id`, label): it is connecting.
    Connecting {
        req: u64,
        id: String,
        label: String,
    },
    /// A manual connect's provisioning step.
    Step {
        req: u64,
        id: String,
        step: Step,
    },
    /// A manual connect ended; `host` = (id, label) once it was resolved.
    Done {
        req: u64,
        host: Option<(String, String)>,
        result: Result<Connected, RemoteError>,
    },
    /// P3-M2: the Hub's keepers and engine clients.
    Remote(RemoteMsg),
}

pub struct Connected {
    pub saved: SavedHost,
    pub info: HostInfo,
    /// Saving the password failed.
    pub note: Option<String>,
    /// The host's engine, over the tunnel.
    pub client: Client,
    /// The engine was installed by this connect.
    pub uploaded: bool,
}

pub struct HostsCtl {
    pub ssh: Arc<Ssh>,
    pub broker: Arc<Broker>,
    _server: Option<askpass::Server>,
    /// Why SSH can't work at all (no askpass socket).
    pub setup_error: Option<String>,
    pub saved: Vec<SavedHost>,
    path: Option<PathBuf>,
    /// P3-M2: each SSH host's engine connection (the Hub).
    pub remotes: BTreeMap<String, RemoteConn>,
    /// Which engine build goes onto hosts.
    pub remote: Arc<RemoteCfg>,
    /// The Remote Hosts dialog is open (SSH-008).
    pub dialog: bool,
    /// The Connect dialog edits this saved host (its id).
    pub editing: Option<String>,
    pub connect: Option<(Entity<ConnectDialog>, Subscription)>,
    pub ask: Option<(Entity<AskDialog>, Subscription)>,
    pub(crate) queue: VecDeque<(UiRequest, Sender<UiAnswer>)>,
    pub(crate) next_req: u64,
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
    pub fn new(data_dir: Option<&Path>, sandbox_root: Option<&Path>, remote: Arc<RemoteCfg>, tx: UnboundedSender<Msg>) -> HostsCtl {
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
            remotes: BTreeMap::new(),
            remote,
            dialog: false,
            editing: None,
            connect: None,
            ask: None,
            queue: VecDeque::new(),
            next_req: 0,
            pending: None,
            home,
            last_note: None,
        }
    }

    pub(crate) fn save(&self) {
        if let Some(p) = &self.path {
            crate::roster::write_atomic(p, &logic::saved_hosts_json(&self.saved));
        }
    }

    pub(crate) fn label_of(&self, id: &str) -> String {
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
    /// P3-M2: the engine step while connecting ("Installing Agent Studio on …").
    pub progress: Option<String>,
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
            progress: None,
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

pub(crate) fn input_box(input: &Entity<InputState>, disabled: bool) -> gpui::Div {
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
        if let (true, Some(p)) = (busy, &self.progress) {
            d = d.child(
                div()
                    .id("ssh-progress")
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(12.))
                    .text_color(rgb(ACCENT()))
                    .child(icon("loader-circle", px(12.), rgb(ACCENT())))
                    .child(p.clone()),
            );
        }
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
