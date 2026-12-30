//! P3-M2 (SSH-003 engine part, SSH-004…SSH-009, NAV-004): the multi-host Hub.
//!
//! The local engine stays `Workspace::client` (always there); each SSH host
//! gets a [`RemoteConn`] in `HostsCtl::remotes`, keyed by its id (`user@host`,
//! `user@host:port` off port 22), with its own engine client (over the tunnel,
//! `host::remote`), status, session list and reconnect thread. The window's
//! session list is the union, each remote session carrying its host in
//! `SessionMeta::host`; every session-scoped call goes to the owning host
//! (`Workspace::client_for`).
//!
//! Reconnect (SSH-007), one thread per host at a time ("keeper"):
//! - the engine link drops (tunnel, daemon or the SSH master itself): Electron's
//!   backoff, 10 tries (0.5, 1, 2, 4, 8 s… + jitter); each try re-makes the SSH
//!   master if it died (not Electron's tries on a dead transport, bug 3), then
//!   provisions (a cached install is one version check), runs the remote guard
//!   and connect-info, and forwards the socket again;
//! - the tries ran out → "lost", retried in the background after 15 s, 30 s,
//!   60 s, then every 120 s (Electron's renderer schedule) until connected,
//!   disconnected or forgotten;
//! - nobody is waiting for these attempts, so they never ask anything (saved
//!   secrets only, `Broker::begin_quiet`); a host that needs a password or a
//!   new host key shows "error" until the user clicks Reconnect;
//! - another engine build on the host (the remote guard) is "error" at once.
//!
//! Saved hosts reconnect on launch (SSH-006) the same quiet way; the ones the
//! user disconnected (`autoConnect: false`) stay listed but off.

use crate::agents::{help, modal_shell, primary};
use crate::hosts::HostsMsg;
use crate::workspace::{bg_spawn, button, Msg, Workspace};
use engine_client::sandbox::RemoteKit;
use engine_client::{Client, SessionMeta, Subscription};
use futures::channel::mpsc::UnboundedSender;
use gpui::{div, prelude::*, px, rgb, AnyElement, Context, FontWeight, Window};
use host::remote::{connect_host, RemoteError, RemoteSetup};
use host::ssh::Ssh;
use host::ssh_auth::Broker;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use studio_core::remote::{self as logic, RemoteState, Step};
use studio_core::session::{reconnect_delay_ms, MAX_RECONNECT_ATTEMPTS};
use studio_core::ssh::{HostInfo, SavedHost, Target};
use ui::assets::icon;
use ui::theme::*;

/// The engine client's context name on a host (Electron: `agent-studio-ssh-<host>`).
fn ctx_for(id: &str) -> String {
    format!("agent-studio-gpui-ssh-{id}")
}

/// Which engine build goes onto hosts.
#[derive(Clone)]
pub enum RemoteSource {
    /// The `engine.tgz` beside the local engine — the installed Electron app's
    /// (`Contents/Resources/engine/dist-pack/engine.tgz`), so both apps install
    /// and run the same build on a host.
    Installed { tarball: PathBuf },
    /// `--sandbox`: this sandbox's engine (fake adapter), into a temp remote
    /// home per host — never a host's real home.
    Sandbox(RemoteKit),
}

pub struct RemoteCfg {
    pub source: RemoteSource,
    pub engine_id: String,
    /// `--allow-engine-restart`: the remote guard is skipped too.
    pub allow_restart: bool,
    /// Sandbox: each host's temp remote home.
    homes: Mutex<HashMap<String, PathBuf>>,
}

impl RemoteCfg {
    pub fn new(source: RemoteSource, engine_id: String, allow_restart: bool) -> Arc<RemoteCfg> {
        Arc::new(RemoteCfg { source, engine_id, allow_restart, homes: Mutex::new(HashMap::new()) })
    }

    /// The provisioning setup for host `id`.
    pub fn setup_for(&self, id: &str) -> Result<Arc<RemoteSetup>, String> {
        match &self.source {
            RemoteSource::Installed { tarball } => {
                if !tarball.is_file() {
                    return Err(format!(
                        "This Agent Studio install has no engine package ({}), so the engine can't be installed on a host.",
                        tarball.display()
                    ));
                }
                let mut s = RemoteSetup::new(tarball.clone(), self.engine_id.clone(), &ctx_for(id));
                s.allow_restart = self.allow_restart;
                Ok(Arc::new(s))
            }
            RemoteSource::Sandbox(kit) => {
                let tarball = kit.remote_tarball().map_err(|e| e.to_string())?;
                let home = {
                    let mut m = self.homes.lock().map_err(|_| "lock".to_string())?;
                    match m.get(id) {
                        Some(h) => h.clone(),
                        None => {
                            let h = kit.make_remote_home(&format!("rh-{}", m.len())).map_err(|e| e.to_string())?;
                            m.insert(id.to_string(), h.clone());
                            h
                        }
                    }
                };
                let mut s = RemoteSetup::new(tarball, self.engine_id.clone(), &ctx_for(id));
                s.remote_env = kit.remote_env(&home);
                s.expect_home = Some(home.display().to_string());
                s.allow_restart = self.allow_restart;
                Ok(Arc::new(s))
            }
        }
    }

    /// Sandbox: host `id`'s temp remote home (probes / tests).
    #[cfg_attr(not(feature = "screenshot"), allow(dead_code))]
    pub fn sandbox_home(&self, id: &str) -> Option<PathBuf> {
        self.homes.lock().ok()?.get(id).cloned()
    }
}

/// One SSH host's engine connection.
pub struct RemoteConn {
    pub label: String,
    pub state: RemoteState,
    /// The provisioning step being run ("Installing Agent Studio on …").
    pub step: Option<String>,
    /// The last failure: message, ssh's / the engine's output.
    pub error: Option<(String, Option<String>)>,
    pub info: Option<HostInfo>,
    pub client: Option<Client>,
    /// Bumped on every new client (a stale drop or list is ignored).
    pub gen: u64,
    /// This host's sessions, `host` set.
    pub sessions: Vec<SessionMeta>,
    /// Reconnect try n of 10 (while reconnecting).
    pub attempt: u32,
    /// Background retries so far (while lost).
    pub retries: u32,
    /// The last connect uploaded the engine.
    pub uploaded: bool,
    subs: Vec<Subscription>,
    /// The running keeper's token: set to stop it; messages of an older
    /// keeper (another token) are ignored.
    token: Arc<AtomicBool>,
}

impl RemoteConn {
    fn new(label: String, state: RemoteState) -> RemoteConn {
        RemoteConn {
            label,
            state,
            step: None,
            error: None,
            info: None,
            client: None,
            gen: 0,
            sessions: Vec::new(),
            attempt: 0,
            retries: 0,
            uploaded: false,
            subs: Vec::new(),
            token: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Stops the running keeper (if any) and hands out a fresh token.
    fn new_token(&mut self) -> Arc<AtomicBool> {
        self.token.store(true, Ordering::SeqCst);
        self.token = Arc::new(AtomicBool::new(false));
        self.token.clone()
    }

    fn current(&self, token: &Arc<AtomicBool>) -> bool {
        Arc::ptr_eq(&self.token, token)
    }
}

/// A saved host that isn't connected (yet): listed as off.
pub fn off_conn(label: String) -> RemoteConn {
    RemoteConn::new(label, RemoteState::Off)
}

/// What the keeper threads and engine clients report.
pub enum RemoteMsg {
    Step {
        id: String,
        token: Arc<AtomicBool>,
        step: Step,
    },
    Up {
        id: String,
        token: Arc<AtomicBool>,
        client: Client,
        info: HostInfo,
        uploaded: bool,
    },
    Sessions {
        id: String,
        gen: u64,
        list: Vec<SessionMeta>,
    },
    Dropped {
        id: String,
        gen: u64,
    },
    Attempt {
        id: String,
        token: Arc<AtomicBool>,
        n: u32,
    },
    /// The tries ran out (or the launch connect failed): lost.
    Lost {
        id: String,
        token: Arc<AtomicBool>,
        error: Option<(String, Option<String>)>,
    },
    /// A background retry of a lost host started.
    Retrying {
        id: String,
        token: Arc<AtomicBool>,
        n: u32,
    },
    /// Won't get better by waiting: error (Reconnect tries again).
    Failed {
        id: String,
        token: Arc<AtomicBool>,
        error: (String, Option<String>),
    },
}

fn send(tx: &UnboundedSender<Msg>, m: RemoteMsg) {
    let _ = tx.unbounded_send(Msg::Hosts(HostsMsg::Remote(m)));
}

fn err_pair(e: &RemoteError) -> (String, Option<String>) {
    (e.message(), e.detail())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Start {
    /// Launch: one attempt now, then the background schedule.
    Now,
    /// The link dropped: Electron's 10 tries with backoff, then the background schedule.
    Backoff,
    /// A manual connect failed: only the background schedule.
    Background,
}

struct Keeper {
    id: String,
    label: String,
    target: Target,
    cfg: Arc<RemoteCfg>,
    ssh: Arc<Ssh>,
    broker: Arc<Broker>,
    tx: UnboundedSender<Msg>,
    token: Arc<AtomicBool>,
}

impl Keeper {
    fn stopped(&self) -> bool {
        self.token.load(Ordering::SeqCst)
    }

    /// Sleeps in slices; false once the keeper was stopped.
    fn sleep(&self, d: Duration) -> bool {
        let end = std::time::Instant::now() + d;
        while std::time::Instant::now() < end {
            if self.stopped() {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50).min(end.saturating_duration_since(std::time::Instant::now())));
        }
        !self.stopped()
    }

    fn send(&self, m: RemoteMsg) {
        if !self.stopped() {
            send(&self.tx, m);
        }
    }

    /// One quiet attempt: SSH (a new master if the old one died), then the engine.
    fn attempt(&self, setup: &Arc<RemoteSetup>) -> Result<host::remote::Link, RemoteError> {
        self.broker.begin_quiet(&self.id, &self.label);
        let (tx, id, token) = (self.tx.clone(), self.id.clone(), self.token.clone());
        let on_step = move |step: Step| {
            if !token.load(Ordering::SeqCst) {
                send(&tx, RemoteMsg::Step { id: id.clone(), token: token.clone(), step });
            }
        };
        let r = connect_host(&self.ssh, &self.target, setup, &on_step);
        // Stopped meanwhile (a manual Reconnect began its own, interactive
        // attempt for this host): leave that attempt's questions alone.
        if !self.stopped() {
            self.broker.finish(&self.id, r.is_ok());
        }
        r
    }

    fn up(&self, l: host::remote::Link) {
        if self.stopped() {
            l.client.close();
            return;
        }
        self.send(RemoteMsg::Up {
            id: self.id.clone(),
            token: self.token.clone(),
            client: l.client,
            info: l.prov.info,
            uploaded: l.prov.uploaded,
        });
    }

    fn run(self, start: Start) {
        let setup = match self.cfg.setup_for(&self.id) {
            Ok(s) => s,
            Err(e) => {
                self.send(RemoteMsg::Failed { id: self.id.clone(), token: self.token.clone(), error: (e, None) });
                return;
            }
        };
        let tok = || self.token.clone();
        match start {
            Start::Now => match self.attempt(&setup) {
                Ok(l) => return self.up(l),
                Err(e) if !e.retryable() => {
                    return self.send(RemoteMsg::Failed { id: self.id.clone(), token: tok(), error: err_pair(&e) });
                }
                Err(e) => self.send(RemoteMsg::Lost { id: self.id.clone(), token: tok(), error: Some(err_pair(&e)) }),
            },
            Start::Backoff => {
                let mut last = None;
                for attempt in 0..MAX_RECONNECT_ATTEMPTS {
                    if !self.sleep(Duration::from_millis(reconnect_delay_ms(attempt) + engine_client::hub::jitter_ms())) {
                        return;
                    }
                    self.send(RemoteMsg::Attempt { id: self.id.clone(), token: tok(), n: attempt + 1 });
                    match self.attempt(&setup) {
                        Ok(l) => return self.up(l),
                        Err(e) if !e.retryable() => {
                            return self.send(RemoteMsg::Failed { id: self.id.clone(), token: tok(), error: err_pair(&e) });
                        }
                        Err(e) => last = Some(err_pair(&e)),
                    }
                }
                self.send(RemoteMsg::Lost { id: self.id.clone(), token: tok(), error: last });
            }
            Start::Background => {}
        }
        // Lost hosts: retried in the background until connected or stopped.
        let mut n = 0;
        loop {
            if !self.sleep(Duration::from_secs(logic::lost_retry_delay_s(n))) {
                return;
            }
            self.send(RemoteMsg::Retrying { id: self.id.clone(), token: tok(), n: n + 1 });
            match self.attempt(&setup) {
                Ok(l) => return self.up(l),
                Err(e) if !e.retryable() => {
                    return self.send(RemoteMsg::Failed { id: self.id.clone(), token: tok(), error: err_pair(&e) });
                }
                Err(e) => self.send(RemoteMsg::Lost { id: self.id.clone(), token: tok(), error: Some(err_pair(&e)) }),
            }
            n += 1;
        }
    }
}

impl Workspace {
    // ── the Hub ──────────────────────────────────────────────────────────────

    /// The engine client owning session `sid`: the local one, or its SSH
    /// host's (None while that host is not connected).
    pub(crate) fn client_for(&self, sid: &str) -> Option<Client> {
        match self.sessions.iter().find(|m| m.id == sid).and_then(|m| m.host.as_deref()) {
            None => Some(self.client.clone()),
            Some(h) => self.hosts.remotes.get(h).and_then(|r| r.client.clone()),
        }
    }

    /// `client_for`, or the "not connected" status for a remote session's call.
    pub(crate) fn client_or_status(&mut self, sid: &str) -> Option<Client> {
        let c = self.client_for(sid);
        if c.is_none() {
            let host = self.sessions.iter().find(|m| m.id == sid).and_then(|m| m.host.clone()).unwrap_or_default();
            let label = self.hosts.remotes.get(&host).map(|r| r.label.clone()).unwrap_or(host);
            self.status = Some(format!("Not connected to {label} — wait for it to reconnect, or use Reconnect in Remote Hosts."));
        }
        c
    }

    /// The window's session list: the local engine's, then each host's.
    pub(crate) fn rebuild_sessions(&mut self) {
        let mut all = self.local_sessions.clone();
        for r in self.hosts.remotes.values() {
            all.extend(r.sessions.iter().cloned());
        }
        self.sessions = all;
    }

    /// The host of session `sid` (None = local).
    pub(crate) fn host_of(&self, sid: &str) -> Option<String> {
        self.sessions.iter().find(|m| m.id == sid).and_then(|m| m.host.clone())
    }

    /// PREF-004's transport map (`ssh:<id>` → connected / reconnecting / lost)
    /// and the hosts that must be connected before pruning (saved, not off).
    pub(crate) fn remote_gate(&self) -> (Vec<String>, HashMap<String, String>) {
        let hosts: Vec<String> = self.hosts.saved.iter().filter(|h| h.reconnects_on_launch()).map(SavedHost::id).collect();
        let status = self.hosts.remotes.iter().map(|(id, r)| (logic::host_key(id), logic::gate_status(r.state).to_string())).collect();
        (hosts, status)
    }

    fn keeper(&mut self, id: &str, start: Start) {
        let Some(saved) = self.hosts.saved.iter().find(|h| h.id() == id).cloned() else { return };
        let Some(conn) = self.hosts.remotes.get_mut(id) else { return };
        let token = conn.new_token();
        let k = Keeper {
            id: id.to_string(),
            label: saved.label(),
            target: saved.target(&self.hosts.home),
            cfg: self.hosts.remote.clone(),
            ssh: self.hosts.ssh.clone(),
            broker: self.hosts.broker.clone(),
            tx: self.tx.clone(),
            token,
        };
        let _ = std::thread::Builder::new().name(format!("remote-{id}")).spawn(move || k.run(start));
    }

    /// SSH-006: every saved host (not disconnected on purpose) reconnects,
    /// each on its own, quietly; the ones that fail show as lost / error.
    pub(crate) fn remote_launch(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<(String, String, bool)> = self.hosts.saved.iter().map(|h| (h.id(), h.label(), h.reconnects_on_launch())).collect();
        for (id, label, auto) in ids {
            let conn = self.hosts.remotes.entry(id.clone()).or_insert_with(|| RemoteConn::new(label, RemoteState::Off));
            if !auto {
                conn.state = RemoteState::Off;
                continue;
            }
            conn.state = RemoteState::Connecting;
            eprintln!("[ssh] reconnecting saved host {id}");
            self.keeper(&id, Start::Now);
        }
        cx.notify();
    }

    /// A host's engine is connected (from the Connect dialog, a Reconnect, a
    /// keeper): watch its client, list its sessions, resync an open one.
    pub(crate) fn remote_up(&mut self, id: String, label: String, client: Client, info: HostInfo, uploaded: bool, cx: &mut Context<Self>) {
        let tx = self.tx.clone();
        let conn = self.hosts.remotes.entry(id.clone()).or_insert_with(|| RemoteConn::new(label.clone(), RemoteState::Connecting));
        if let Some(old) = conn.client.take() {
            if !old.is_closed() {
                old.close();
            }
        }
        conn.gen += 1;
        let gen = conn.gen;
        let (t, i) = (tx.clone(), id.clone());
        let sub = client.on_did_change_sessions(move |list| send(&t, RemoteMsg::Sessions { id: i.clone(), gen, list }));
        let (t, i) = (tx.clone(), id.clone());
        client.on_close(move || send(&t, RemoteMsg::Dropped { id: i.clone(), gen }));
        conn.subs = vec![sub];
        conn.client = Some(client.clone());
        conn.label = label;
        conn.state = RemoteState::Connected;
        conn.error = None;
        conn.step = None;
        conn.attempt = 0;
        conn.retries = 0;
        conn.uploaded = uploaded;
        conn.info = Some(info);
        let i = id.clone();
        bg_spawn(cx, move || {
            if let Ok(list) = client.list_sessions() {
                send(&tx, RemoteMsg::Sessions { id: i, gen, list });
            }
        });
        eprintln!("[ssh] engine connected on {id}{}", if uploaded { " (installed)" } else { "" });
        // The open session lives there: re-attach (CHAT-003).
        if let Some(sid) = self.selected.clone().filter(|s| self.host_of(s).as_deref() == Some(id.as_str())) {
            self.resync(sid, cx);
        }
        cx.notify();
    }

    pub(crate) fn remote_msg(&mut self, m: RemoteMsg, window: &mut Window, cx: &mut Context<Self>) {
        match m {
            RemoteMsg::Step { id, token, step } => {
                let label = self.hosts.remotes.get(&id).map(|r| r.label.clone()).unwrap_or_else(|| id.clone());
                if let Some(r) = self.hosts.remotes.get_mut(&id).filter(|r| r.current(&token)) {
                    if matches!(r.state, RemoteState::Connecting | RemoteState::Installing | RemoteState::Starting) {
                        r.state = logic::step_state(&step);
                    }
                    r.step = Some(logic::step_label(&step, &label));
                }
            }
            RemoteMsg::Up { id, token, client, info, uploaded } => {
                let Some(r) = self.hosts.remotes.get(&id) else {
                    client.close();
                    return;
                };
                if !r.current(&token) {
                    client.close();
                    return;
                }
                let label = r.label.clone();
                self.remote_up(id, label, client, info, uploaded, cx);
            }
            RemoteMsg::Sessions { id, gen, list } => {
                let Some(r) = self.hosts.remotes.get_mut(&id).filter(|r| r.gen == gen && r.client.is_some()) else { return };
                r.sessions = list
                    .into_iter()
                    .map(|mut m| {
                        m.host = Some(id.clone());
                        m
                    })
                    .collect();
                self.sessions_changed(window, cx);
            }
            RemoteMsg::Dropped { id, gen } => {
                let Some(r) = self.hosts.remotes.get_mut(&id).filter(|r| r.gen == gen && r.state == RemoteState::Connected) else {
                    return;
                };
                eprintln!("[ssh] engine link to {id} dropped; reconnecting");
                r.client = None;
                r.subs.clear();
                r.state = RemoteState::Reconnecting;
                r.attempt = 0;
                // Its sessions stay listed (as Electron) while it reconnects.
                if self.selected.as_ref().is_some_and(|s| self.host_of(s).as_deref() == Some(id.as_str())) {
                    self.session_sub = None;
                }
                self.keeper(&id, Start::Backoff);
            }
            RemoteMsg::Attempt { id, token, n } => {
                if let Some(r) = self.hosts.remotes.get_mut(&id).filter(|r| r.current(&token)) {
                    r.attempt = n;
                    r.state = RemoteState::Reconnecting;
                }
            }
            RemoteMsg::Lost { id, token, error } => {
                if let Some(r) = self.hosts.remotes.get_mut(&id).filter(|r| r.current(&token)) {
                    if r.state != RemoteState::Lost {
                        eprintln!("[ssh] {id} lost: {}", error.as_ref().map(|e| e.0.as_str()).unwrap_or(""));
                    }
                    r.state = RemoteState::Lost;
                    r.step = None;
                    if error.is_some() {
                        r.error = error;
                    }
                }
            }
            RemoteMsg::Retrying { id, token, n } => {
                if let Some(r) = self.hosts.remotes.get_mut(&id).filter(|r| r.current(&token)) {
                    r.retries = n;
                }
            }
            RemoteMsg::Failed { id, token, error } => {
                if let Some(r) = self.hosts.remotes.get_mut(&id).filter(|r| r.current(&token)) {
                    eprintln!("[ssh] {id}: {}", error.0);
                    r.state = RemoteState::Error;
                    r.step = None;
                    r.error = Some(error);
                }
            }
        }
        cx.notify();
    }

    /// A manual connect (dialog or Reconnect) failed: show it on the host;
    /// a network-type failure keeps being retried in the background.
    pub(crate) fn remote_connect_failed(&mut self, id: &str, label: &str, e: &RemoteError) {
        let known = self.hosts.saved.iter().any(|h| h.id() == id);
        if !known {
            return;
        }
        let conn = self.hosts.remotes.entry(id.to_string()).or_insert_with(|| RemoteConn::new(label.to_string(), RemoteState::Lost));
        conn.step = None;
        conn.error = Some(err_pair(e));
        conn.client = None;
        if e.retryable() {
            conn.state = RemoteState::Lost;
            self.keeper(id, Start::Background);
        } else {
            conn.new_token();
            conn.state = RemoteState::Error;
        }
    }

    /// A manual connect is starting for `id` (stops its keeper).
    pub(crate) fn remote_connecting(&mut self, id: &str, label: &str) {
        let conn = self.hosts.remotes.entry(id.to_string()).or_insert_with(|| RemoteConn::new(label.to_string(), RemoteState::Connecting));
        conn.new_token();
        if conn.state != RemoteState::Connected {
            conn.state = RemoteState::Connecting;
            conn.error = None;
            conn.step = None;
        }
    }

    /// SSH-009 Disconnect: the engine client, the tunnel and the SSH
    /// connection go, the host's sessions leave the list; it stays in Remote
    /// Hosts (off, not reconnected on launch) until forgotten.
    pub(crate) fn remote_disconnect(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(r) = self.hosts.remotes.get_mut(id) {
            r.new_token();
            r.gen += 1;
            if let Some(c) = r.client.take() {
                c.close();
            }
            r.subs.clear();
            r.sessions.clear();
            r.state = RemoteState::Off;
            r.step = None;
            r.error = None;
        }
        if let Some(h) = self.hosts.saved.iter_mut().find(|h| h.id() == id) {
            h.auto_connect = Some(false);
        }
        self.hosts.save();
        let (ssh, i) = (self.hosts.ssh.clone(), id.to_string());
        bg_spawn(cx, move || ssh.disconnect(&i));
        self.hosts.last_note = Some(format!("Disconnected {id}"));
        self.sessions_changed(window, cx);
        cx.notify();
    }

    /// SSH-009 Forget: Disconnect, then the saved host (and its saved password) go.
    pub(crate) fn remote_forget(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.remote_disconnect(id, window, cx);
        self.hosts.remotes.remove(id);
        self.hosts.saved.retain(|h| h.id() != id);
        self.hosts.save();
        if let Some(store) = self.hosts.broker.store() {
            store.delete(&format!("password {id}"));
        }
        self.hosts.last_note = Some(format!("Forgot {id}"));
        cx.notify();
    }

    /// SSH-007 Reconnect (Remote Hosts / the summary): a fresh connect from
    /// the saved host; this one may ask (password, new host key).
    pub(crate) fn remote_reconnect(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(h) = self.hosts.saved.iter_mut().find(|h| h.id() == id) {
            if h.auto_connect == Some(false) {
                h.auto_connect = None;
                self.hosts.save();
            }
        }
        self.hosts_reconnect(id, cx);
    }

    /// Quit: every keeper stops, every engine client and master ends.
    pub(crate) fn remote_shutdown(&mut self) {
        for r in self.hosts.remotes.values_mut() {
            r.new_token();
            if let Some(c) = r.client.take() {
                c.close();
            }
        }
    }

    // ── the Remote Hosts dialog (SSH-008) ────────────────────────────────────

    pub(crate) fn open_remote_hosts(&mut self, cx: &mut Context<Self>) {
        self.chrome.menu = None;
        self.hosts.dialog = true;
        cx.notify();
    }

    pub(crate) fn close_remote_hosts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.hosts.dialog = false;
        self.refocus(window, cx);
        cx.notify();
    }

    /// Rows: the saved hosts in their order, then connected ones not saved.
    pub(crate) fn remote_rows(&self) -> Vec<RemoteRow> {
        let mut rows: Vec<RemoteRow> = self
            .hosts
            .saved
            .iter()
            .map(|h| {
                let id = h.id();
                let r = self.hosts.remotes.get(&id);
                RemoteRow {
                    label: h.label(),
                    state: r.map_or(RemoteState::Off, |r| r.state),
                    step: r.and_then(|r| r.step.clone()),
                    error: r.and_then(|r| r.error.clone()),
                    info: r.and_then(|r| r.info.clone()),
                    attempt: r.map_or(0, |r| r.attempt),
                    sessions: r.map_or(0, |r| r.sessions.len()),
                    id,
                }
            })
            .collect();
        for (id, r) in &self.hosts.remotes {
            if !rows.iter().any(|x| &x.id == id) {
                rows.push(RemoteRow {
                    id: id.clone(),
                    label: r.label.clone(),
                    state: r.state,
                    step: r.step.clone(),
                    error: r.error.clone(),
                    info: r.info.clone(),
                    attempt: r.attempt,
                    sessions: r.sessions.len(),
                });
            }
        }
        rows
    }

    pub(crate) fn render_remote_hosts(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.remote_rows();
        let mut d = modal_shell("remote-hosts", 560.)
            .on_action(cx.listener(|this, _: &crate::chrome::DialogCancel, window, cx| this.close_remote_hosts(window, cx)))
            .on_action(cx.listener(|this, _: &gpui_component::input::Escape, window, cx| this.close_remote_hosts(window, cx)))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icon("server", px(16.), rgb(ACCENT())))
                    .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child("Remote Hosts")),
            );
        if rows.is_empty() {
            d = d.child(div().id("rh-empty").py_3().text_size(px(12.5)).text_color(rgb(DIM())).child(logic::EMPTY_HOSTS));
        }
        for (i, r) in rows.iter().enumerate() {
            d = d.child(self.render_remote_row(i, r, cx));
        }
        d.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .pt_1()
                .child(
                    div()
                        .id("rh-reimport")
                        .text_size(px(11.5))
                        .text_color(rgb(DIM()))
                        .cursor_pointer()
                        .hover(|d| d.text_color(rgb(TEXT())))
                        .child("Re-import from Agent Studio (Electron)")
                        .children(self.roster.hit("rh-reimport".into()))
                        .on_click(cx.listener(|this, _, _, cx| this.hosts_import(true, cx))),
                )
                .child(div().flex_1())
                .child(
                    button("rh-close", "Close", DIM())
                        .children(self.roster.hit("rh-close".into()))
                        .on_click(cx.listener(|this, _, window, cx| this.close_remote_hosts(window, cx))),
                )
                .child(
                    primary("rh-connect", "Connect host…", true, false)
                        .children(self.roster.hit("rh-connect".into()))
                        .on_click(cx.listener(|this, _, window, cx| this.open_connect_dialog(window, cx))),
                ),
        )
        .into_any_element()
    }

    fn render_remote_row(&self, i: usize, r: &RemoteRow, cx: &mut Context<Self>) -> AnyElement {
        let color = state_color(r.state);
        let status = match (r.state, &r.step) {
            (RemoteState::Installing | RemoteState::Starting | RemoteState::Connecting, Some(s)) => s.clone(),
            (RemoteState::Reconnecting, _) if r.attempt > 0 => {
                format!("{} (try {} of {MAX_RECONNECT_ATTEMPTS})", logic::state_label(r.state), r.attempt)
            }
            (s, _) => logic::state_label(s).to_string(),
        };
        let mut sub = Vec::new();
        if r.label != r.id {
            sub.push(r.id.clone());
        }
        if let Some(info) = &r.info {
            sub.push(info.system.clone());
        }
        if r.state == RemoteState::Connected {
            sub.push(format!("{} session{}", r.sessions, if r.sessions == 1 { "" } else { "s" }));
        }
        let live = logic::is_live(r.state);
        let mut actions = div().flex().flex_none().items_center().gap_1();
        let id = r.id.clone();
        if live {
            actions = actions.child(
                button(format!("rh-disconnect-{i}"), "Disconnect", DIM())
                    .children(self.roster.hit(format!("rh-disconnect-{i}")))
                    .on_click(cx.listener(move |this, _, window, cx| this.remote_disconnect(&id, window, cx))),
            );
        } else {
            let (a, b, c) = (r.id.clone(), r.id.clone(), r.id.clone());
            let verb = if r.state == RemoteState::Off { "Connect" } else { "Reconnect" };
            actions = actions
                .child(
                    button(format!("rh-reconnect-{i}"), verb, ACCENT())
                        .children(self.roster.hit(format!("rh-reconnect-{i}")))
                        .on_click(cx.listener(move |this, _, _, cx| this.remote_reconnect(&a, cx))),
                )
                .child(
                    button(format!("rh-edit-{i}"), "Edit", DIM())
                        .children(self.roster.hit(format!("rh-edit-{i}")))
                        .on_click(cx.listener(move |this, _, window, cx| this.edit_saved_host(&b, window, cx))),
                )
                .child(
                    button(format!("rh-forget-{i}"), "Forget", RED())
                        .children(self.roster.hit(format!("rh-forget-{i}")))
                        .on_click(cx.listener(move |this, _, window, cx| this.remote_forget(&c, window, cx))),
                );
        }
        let mut body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(2.))
            .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(13.)).child(r.label.clone()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_size(px(11.5))
                    .child(div().size(px(7.)).flex_none().rounded_full().bg(rgb(color)))
                    .child(div().id(("rh-status", i)).text_color(rgb(color)).child(status)),
            );
        if !sub.is_empty() {
            body = body.child(div().text_size(px(11.)).text_color(rgb(FAINT())).child(sub.join(" · ")));
        }
        if let (Some((msg, _)), false) = (&r.error, r.state == RemoteState::Connected) {
            body = body.child(div().id(("rh-error", i)).text_size(px(11.5)).text_color(rgb(RED())).child(msg.clone()));
            if let Some((_, Some(detail))) = &r.error {
                body = body.child(help(studio_core::ssh::stderr_tail(detail, 3)));
            }
        }
        div()
            .id(("rh-row", i))
            .flex()
            .items_start()
            .gap_3()
            .px_3()
            .py_2()
            .rounded_md()
            .border_1()
            .border_color(rgb(BORDER()))
            .child(div().pt(px(2.)).child(icon("server", px(15.), rgb(DIM()))))
            .child(body)
            .child(actions)
            .children(self.roster.hit(format!("rh-row-{i}")))
            .into_any_element()
    }

    /// The status bar's one SSH item (D31 (6) revisited): how many hosts and
    /// the worst state; a click opens Remote Hosts.
    pub(crate) fn render_hosts_summary(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let rows = self.remote_rows();
        if rows.is_empty() {
            return None;
        }
        let rank = |s: RemoteState| match s {
            RemoteState::Error => 0,
            RemoteState::Lost => 1,
            RemoteState::Reconnecting => 2,
            RemoteState::Connecting | RemoteState::Installing | RemoteState::Starting => 3,
            RemoteState::Connected => 4,
            RemoteState::Off => 5,
        };
        let worst = rows.iter().map(|r| r.state).min_by_key(|s| rank(*s)).unwrap_or(RemoteState::Off);
        let connected = rows.iter().filter(|r| r.state == RemoteState::Connected).count();
        let text = if rows.len() == 1 {
            format!("{} · {}", rows[0].label, logic::state_label(rows[0].state))
        } else {
            format!("{connected}/{} hosts", rows.len())
        };
        let tip: String = rows.iter().map(|r| format!("{} — {}", r.label, logic::state_label(r.state))).collect::<Vec<_>>().join("\n");
        Some(
            div()
                .id("hosts-item")
                .flex()
                .items_center()
                .gap_1()
                .h_full()
                .px_2()
                .cursor_pointer()
                .hover(|d| d.bg(rgb(SURFACE())))
                .child(icon("server", px(12.), rgb(DIM())))
                .child(div().whitespace_nowrap().child(text))
                .child(div().size(px(7.)).rounded_full().bg(rgb(state_color(worst))))
                .tooltip(move |_, cx| cx.new(|_| crate::chrome::Tip(tip.clone().into())).into())
                .children(self.roster.hit("hosts-item".into()))
                .on_click(cx.listener(|this, _, _, cx| this.open_remote_hosts(cx)))
                .into_any_element(),
        )
    }

    /// The CHAT-005 banner for the open session's SSH host.
    pub(crate) fn remote_banner(&self) -> Option<String> {
        let host = self.selected.as_deref().and_then(|s| self.host_of(s))?;
        let r = self.hosts.remotes.get(&host)?;
        match r.state {
            RemoteState::Reconnecting => Some(format!("Connection to {} lost — reconnecting…", r.label)),
            RemoteState::Lost => {
                Some(format!("Connection to {} lost.{}", r.label, r.error.as_ref().map(|e| format!(" {}", e.0)).unwrap_or_default()))
            }
            RemoteState::Error => Some(r.error.as_ref().map(|e| e.0.clone()).unwrap_or_else(|| format!("Can't connect to {}.", r.label))),
            RemoteState::Off => Some(format!("{} is disconnected.", r.label)),
            _ => None,
        }
    }
}

/// One line of the Remote Hosts dialog.
#[derive(Clone, Debug)]
pub struct RemoteRow {
    pub id: String,
    pub label: String,
    pub state: RemoteState,
    pub step: Option<String>,
    pub error: Option<(String, Option<String>)>,
    pub info: Option<HostInfo>,
    pub attempt: u32,
    pub sessions: usize,
}

fn state_color(s: RemoteState) -> u32 {
    match s {
        RemoteState::Connected => GREEN(),
        RemoteState::Connecting | RemoteState::Installing | RemoteState::Starting | RemoteState::Reconnecting => ORANGE(),
        RemoteState::Lost | RemoteState::Error => RED(),
        RemoteState::Off => FAINT(),
    }
}
