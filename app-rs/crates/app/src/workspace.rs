//! The window: sessions list (left), chat thread + composer (right).
//! Engine calls are blocking (engine_client is std-only), so they run on
//! GPUI's background executor; engine events arrive on the client's reader
//! thread and are forwarded through an unbounded channel to a foreground task.
//! Each event goes through the incremental thread model; only the resulting
//! `Delta` is handed to the thread view.

use crate::composer::{Composer, ComposerEvent};
use crate::load_trace::LoadTrace;
use crate::thread_view::{FileIndex, ThreadEvent, ThreadView};
use crate::Startup;
use engine_client::api::{Conversation, SkillRef, SnapshotTiming};
use engine_client::hub::{self, Connector, EngineStatus};
use engine_client::sandbox::Sandbox;
use engine_client::{Client, SessionMeta, SessionThread, Snapshot, Subscription};
use futures::channel::mpsc::{unbounded, UnboundedSender};
use futures::StreamExt;
use gpui::{div, prelude::*, px, rgb, Context, Entity, Hsla, SharedString, Window};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;
use studio_core::bookmarks::{Bookmark, BookmarkStore};
use studio_core::new_session::ProjectRef;
use studio_core::overlay::LoadingOverlay;
use studio_core::thread::{Delta, ThreadItem};
use ui::theme::*;

pub enum Msg {
    Sessions(Vec<SessionMeta>),
    /// A live session event, and when it reached the socket (load timing).
    /// A live event of an attached session, with the attach generation it came from.
    Event(String, Value, Instant, u64),
    /// A snapshot, with the attach generation that asked for it.
    Snapshot(String, Option<Box<Snapshot>>, SnapshotTiming, u64),
    Files(String, FileIndex),
    /// MEDIA-003: an agent session's extra image folders.
    AgentRoots(String, Vec<String>),
    Error(String),
    /// The connection this generation of the client dropped (CHAT-005).
    Disconnected(u64),
    /// Reconnect attempt n started.
    Attempt(u32),
    Reconnected(Client),
    /// Gave up after the last attempt.
    Lost,
    /// The engine guard refused to reconnect: another engine build runs now
    /// (PLAN §2.8). The banner text.
    Refused(String),
    Select(String),
    Skills(String, Vec<SkillRef>),
    Conversations(String, Vec<Conversation>),
    /// SESS-001: `listProjects` for the New Session picker.
    Projects(Vec<ProjectRef>),
    /// A session action (restart / regenerate title) finished.
    ActionDone(String),
    /// SESS-009: the adapter restarted; re-attach.
    Restarted(String),
    /// UI-002
    Toast(crate::chrome::ToastKind, String, Option<String>),
    /// A new session was created: open it (SESS-001).
    Created(String),
    /// `listAgents` (the roster's Team section).
    Agents(Vec<engine_client::api::AgentInfo>),
    /// AGENT-006: an agent's front chat (and the saved character to assign).
    AgentOpened(String, Option<String>),
    /// P2-M2: look at the Electron app's data again now (the demo seed wrote it).
    ElectronCheck,
    /// P2-M5: a `getUsage` answer for a usageKey (ACCT-004…007).
    Usage(String, Result<Box<engine_client::api::UsageDetail>, String>),
    /// P3-M1: SSH hosts (status, ssh's questions, connect results).
    Hosts(crate::hosts::HostsMsg),
}

pub struct Workspace {
    pub(crate) client: Client,
    /// Bumped on every new client; a stale `Disconnected` is ignored.
    client_gen: u64,
    connector: Connector,
    /// CHAT-005: the local host's transport health.
    pub(crate) engine_status: EngineStatus,
    /// Why the last reconnect was refused (with `EngineStatus::Lost`).
    pub(crate) engine_refused: Option<String>,
    reconnect_attempt: u32,
    /// Set on quit: an in-flight reconnect loop stops.
    quitting: Arc<AtomicBool>,
    pub(crate) engine_id: String,
    _sandbox: Option<Sandbox>,
    pub(crate) tx: UnboundedSender<Msg>,
    _sessions_sub: Subscription,
    /// The union of every host's sessions (P3-M2 Hub): the local engine's, then
    /// each SSH host's with `host` set.
    pub(crate) sessions: Vec<SessionMeta>,
    /// The local engine's own list.
    pub(crate) local_sessions: Vec<SessionMeta>,
    pub(crate) selected: Option<String>,
    pub(crate) session_sub: Option<Subscription>,
    pub(crate) thread: SessionThread,
    thread_view: Entity<ThreadView>,
    composer: Entity<Composer>,
    /// UI-001: the latest app-level error (× dismisses it).
    pub(crate) status: Option<String>,
    /// CHAT-004
    pub(crate) overlay: LoadingOverlay,
    overlay_gen: u64,
    /// A /resume was sent: the next `acp_reset` shows the overlay.
    resume_pending: bool,
    pub(crate) chrome: crate::chrome::Chrome,
    /// CHAT-020, persisted as `agent-studio.bookmarks.json`.
    bookmarks: BookmarkStore,
    bookmarks_path: Option<std::path::PathBuf>,
    /// The last link-menu action (probe).
    pub(crate) last_link_action: Option<(String, String)>,
    select_first: bool,
    /// AGENT_STUDIO_SESSION=<name>: open the session with this name once it is listed (screenshots).
    select_name: Option<String>,
    pub(crate) named: bool,
    /// P2-M1: needs-you, characters, view prefs, motion.
    pub(crate) roster: crate::roster::Roster,
    /// P2-M4: the sessions board, pins, unread, captures / tags read in.
    pub(crate) board: crate::board::Board,
    /// P2-M7: session links, ticket patterns and captures, git info.
    pub(crate) links: crate::links::LinksCtl,
    _activation: gpui::Subscription,
    /// P2-M2: the Electron data import.
    pub(crate) import: crate::import::ImportCtl,
    /// P2-M3 (STUDIO-001): this app answers the controller's relayed tool calls.
    _studio_sub: Subscription,
    #[cfg_attr(not(feature = "screenshot"), allow(dead_code))]
    pub(crate) relay_log: crate::tasks::RelayLog,
    /// P2-M5: subscription usage per login, its warnings and the popover.
    pub(crate) usage: crate::usage::UsageCtl,
    /// P2-M6: the colour theme (THEME-001…003).
    pub(crate) theme: crate::theme_ctl::ThemeCtl,
    _appearance: gpui::Subscription,
    /// P2-M6: OS notifications and the dock badge (NOTIF-001…005).
    pub(crate) notify: crate::notifications::NotifyCtl,
    /// D19: sessions whose login is gone (the card in their chat).
    pub(crate) signed_out: std::collections::HashMap<String, crate::signed_out::SignedOut>,
    pub(crate) engine_dir: Option<std::path::PathBuf>,
    /// Bumped on every attach (stale snapshots / events are dropped).
    attach_gen: u64,
    /// P3-M1: SSH hosts (connections, saved hosts, dialogs).
    pub(crate) hosts: crate::hosts::HostsCtl,
}

/// Where the app keeps small state files until the prefs store (PLAN §2.4):
/// `~/Library/Application Support/agent-studio-rs` on macOS, else
/// `$XDG_CONFIG_HOME/agent-studio-rs` (default `~/.config`).
pub fn app_data_dir() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from)?;
    if cfg!(target_os = "macos") {
        return Some(home.join("Library/Application Support/agent-studio-rs"));
    }
    let base = std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from).unwrap_or_else(|| home.join(".config"));
    Some(base.join("agent-studio-rs"))
}

/// Follow a client: session-list pushes, and `Disconnected(gen)` when it drops.
fn watch_client(client: &Client, tx: &UnboundedSender<Msg>, gen: u64) -> Subscription {
    let t = tx.clone();
    let sub = client.on_did_change_sessions(move |l| {
        let _ = t.unbounded_send(Msg::Sessions(l));
    });
    let t = tx.clone();
    client.on_close(move || {
        let _ = t.unbounded_send(Msg::Disconnected(gen));
    });
    sub
}

/// Most messages handled in one UI update (a replay burst is split into
/// updates of this many events, each one row rebuild and one frame).
const MAX_BATCH: usize = 2000;

pub fn now_ms_u64() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub(crate) fn bg_spawn(cx: &mut Context<Workspace>, f: impl FnOnce() + Send + 'static) {
    cx.background_executor().spawn(async move { f() }).detach();
}

/// Project files under `root` (relative paths), for file links. Skips VCS and
/// build folders; capped so a huge tree can't stall the UI.
pub fn walk_files(root: &Path, cap: usize) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let name = e.file_name();
            let name = name.to_string_lossy();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                if !matches!(name.as_ref(), ".git" | "node_modules" | "target" | "dist" | ".next" | "build") {
                    stack.push(e.path());
                }
            } else if ft.is_file() {
                if let Ok(rel) = e.path().strip_prefix(root) {
                    out.insert(rel.to_string_lossy().replace('\\', "/"));
                    if out.len() >= cap {
                        return out;
                    }
                }
            }
        }
    }
    out
}

impl Workspace {
    pub fn new(s: Startup, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (tx, mut rx) = unbounded::<Msg>();
        let client = s.client;
        let sessions_sub = watch_client(&client, &tx, 0);
        let relay_log = crate::tasks::RelayLog::default();
        let studio_sub = crate::tasks::start_relay(&client, relay_log.clone());
        // P2-M2 (PLAN D10): import the Electron app's data before the stores load.
        let data_dir = match &s.sandbox {
            Some(sb) => Some(sb.root.clone()),
            None => app_data_dir(),
        };
        let sandbox_root = s.sandbox.as_ref().map(|sb| sb.root.clone());
        let import = crate::import::ImportCtl::startup(
            data_dir.clone(),
            crate::import::electron_dir(s.sandbox.as_ref().map(|sb| sb.root.as_path())),
        );
        {
            let (c, t) = (client.clone(), tx.clone());
            let demo = s.demo;
            let cwd = s.sandbox.as_ref().map(|sb| sb.root.join("proj"));
            let electron = import.electron.clone();
            bg_spawn(cx, move || {
                if demo {
                    if let Some(cwd) = cwd {
                        if let Some(sid) = seed_demo(&c, &cwd) {
                            let _ = t.unbounded_send(Msg::Select(sid));
                        }
                        // The Electron app's data for the team (written after the
                        // agents exist, so the import has their ids).
                        if let Some(dir) = electron {
                            if seed_electron_export(&c, &dir) {
                                let _ = t.unbounded_send(Msg::ElectronCheck);
                            }
                        }
                        if real_shape_demo() {
                            seed_real_shape(&c, &cwd);
                        }
                    }
                }
                match c.list_sessions() {
                    Ok(l) => t.unbounded_send(Msg::Sessions(l)),
                    Err(e) => t.unbounded_send(Msg::Error(e.message)),
                }
                .ok();
            });
        }

        cx.spawn_in(window, async move |this, cx| {
            while let Some(msg) = rx.next().await {
                // Take whatever else is queued too: a resumed session replays its
                // whole conversation as thousands of events, and one update per
                // event (each with its own row rebuild, effect flush and frame)
                // left the UI seconds behind. Bounded so one update stays short.
                let mut batch = vec![msg];
                while batch.len() < MAX_BATCH {
                    match rx.try_recv() {
                        Ok(m) => batch.push(m),
                        Err(_) => break,
                    }
                }
                if this.update_in(cx, |this, window, cx| this.handle_batch(batch, window, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        let recent_path = match &s.sandbox {
            Some(sb) => Some(sb.root.join("recent-commands.json")),
            None => app_data_dir().map(|d| d.join("recent-commands.json")),
        };
        let composer = cx.new(|cx| Composer::new(recent_path, window, cx));
        cx.subscribe(&composer, |this, _, ev: &ComposerEvent, cx| this.composer_event(ev, cx)).detach();

        let thread_view = cx.new(ThreadView::new);
        cx.subscribe_in(&thread_view, window, |this, _, ev: &ThreadEvent, window, cx| match ev {
            ThreadEvent::Answer { request_id, option } => this.answer(request_id.clone(), option.clone(), cx),
            ThreadEvent::Elicit { request_id, response } => this.answer_form(request_id.clone(), response.clone(), cx),
            // The editor comes in Phase 4; until then a file link only logs (route stub).
            ThreadEvent::OpenFile(f) => eprintln!("[open-file] {} ({})", f.rel, f.abs),
            ThreadEvent::OpenImage(p) => eprintln!("[open-file] {p}"),
            ThreadEvent::Mention(text) => this.composer.update(cx, |c, cx| c.mention(text, window, cx)),
            ThreadEvent::AddBookmark(b) => this.add_bookmark(b.clone(), cx),
            ThreadEvent::RemoveBookmark(id) => this.remove_bookmark(id, cx),
            ThreadEvent::LinkAction(id, url) => {
                if std::env::var_os("AGENT_STUDIO_DEBUG").is_some() {
                    eprintln!("[thread] link menu {id}: {url}");
                }
                this.last_link_action = Some((id.clone(), url.clone()));
            }
            // NAV-017: "Open task" on a task-update card.
            ThreadEvent::OpenSession(sid) => this.select(sid.clone(), window, cx),
        })
        .detach();

        // A sandbox (and its daemon) is removed when the app quits.
        cx.on_app_quit(|this, _| {
            this.quitting.store(true, Ordering::SeqCst);
            // P3-M1: every SSH master ends with the app.
            this.hosts_shutdown();
            drop(this._sandbox.take());
            async {}
        })
        .detach();

        let bookmarks_path = match &s.sandbox {
            Some(sb) => Some(sb.root.join("agent-studio.bookmarks.json")),
            None => app_data_dir().map(|d| d.join("agent-studio.bookmarks.json")),
        };
        // THEME-002: the stored theme (after the import) before the first frame.
        let theme = crate::theme_ctl::ThemeCtl::load(data_dir.as_deref(), crate::theme_ctl::is_dark(window.appearance()));
        theme.apply(cx);
        let appearance = cx.observe_window_appearance(window, |this, window, cx| this.theme_on_appearance(window.appearance(), cx));
        let notify = crate::notifications::NotifyCtl::new(s.sandbox.is_some());
        crate::notifications::register_click_handler(cx.entity().downgrade(), window.window_handle(), cx);
        let board = crate::board::Board::default();
        let links = crate::links::LinksCtl::load(data_dir.as_deref(), s.sandbox.is_some());
        let remote_cfg = crate::remote_hosts::RemoteCfg::new(s.remote.clone(), s.engine_id.clone(), s.allow_restart);
        let hosts = crate::hosts::HostsCtl::new(data_dir.as_deref(), sandbox_root.as_deref(), remote_cfg, tx.clone());
        let mut roster = crate::roster::Roster::new(data_dir);
        roster.focused = crate::quiet::window_active(window);
        #[cfg(feature = "screenshot")]
        thread_view.update(cx, |tv, _| tv.set_hits(roster.hits.clone()));
        let activation =
            cx.observe_window_activation(window, |this, window, cx| this.roster_on_focus(crate::quiet::window_active(window), cx));
        let bookmarks =
            bookmarks_path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).map(|s| BookmarkStore::from_json(&s)).unwrap_or_default();

        let mut ws = Workspace {
            client,
            client_gen: 0,
            connector: s.connector,
            engine_status: EngineStatus::Connected,
            engine_refused: None,
            reconnect_attempt: 0,
            quitting: Arc::new(AtomicBool::new(false)),
            engine_id: s.engine_id,
            _sandbox: s.sandbox,
            tx,
            _sessions_sub: sessions_sub,
            sessions: Vec::new(),
            local_sessions: Vec::new(),
            selected: None,
            session_sub: None,
            thread: SessionThread::new(),
            thread_view,
            composer,
            status: None,
            overlay: LoadingOverlay::default(),
            overlay_gen: 0,
            resume_pending: false,
            chrome: crate::chrome::Chrome::default(),
            bookmarks,
            bookmarks_path,
            last_link_action: None,
            select_first: s.select_first,
            select_name: std::env::var("AGENT_STUDIO_SESSION").ok(),
            named: std::env::var_os("AGENT_STUDIO_SESSION").is_some(),
            roster,
            board,
            links,
            _activation: activation,
            import,
            _studio_sub: studio_sub,
            relay_log,
            usage: Default::default(),
            theme,
            _appearance: appearance,
            notify,
            signed_out: Default::default(),
            engine_dir: s.engine_dir,
            attach_gen: 0,
            hosts,
        };
        // D27: Electron's saved hosts, once.
        ws.hosts_import(false, cx);
        // SSH-006: saved hosts reconnect on launch.
        ws.remote_launch(cx);
        ws.start_import_poll(cx);
        crate::notifications::self_test(cx);
        ws
    }

    /// PREF-004: may state of sessions missing from this list be dropped? A
    /// list in hand means the engine reported (Electron's `sessionsLoaded`);
    /// P3-M2: every saved SSH host (not disconnected on purpose) must be
    /// connected too, else its sessions are merely missing from the union
    /// (pins on remote hosts are kept by `prune_sessions` anyway); the Rust
    /// app also wants its local connection up, so a list from a half-dead
    /// transport never prunes.
    pub(crate) fn may_prune(&self) -> bool {
        let (remote_hosts, status) = self.remote_gate();
        let gate = studio_core::notify::PruneGate {
            sessions_loaded: true,
            saved_hosts_resolved: true,
            remote_hosts: &remote_hosts,
            engine_status: &status,
        };
        studio_core::notify::may_prune(&gate) && self.engine_status == EngineStatus::Connected
    }

    /// Update the open's load trace, if one is running; redraw the thread when
    /// that completed the load (its paint pass then logs the result).
    fn with_trace(&self, cx: &mut Context<Self>, f: impl FnOnce(&mut LoadTrace)) {
        let trace = self.thread_view.read(cx).trace();
        let done = {
            let mut tr = trace.borrow_mut();
            let Some(t) = tr.as_mut() else { return };
            let before = t.loaded();
            f(t);
            !before && t.loaded()
        };
        if done {
            self.thread_view.update(cx, |_, cx| cx.notify());
        }
    }

    fn push_delta(&mut self, d: Delta, cx: &mut Context<Self>) {
        // CHAT-004 after /resume: the reset that starts the replay covers the thread.
        if self.resume_pending && d.removed.start == 0 && self.thread.thread_items().is_empty() {
            self.resume_pending = false;
            self.show_overlay(cx);
        }
        self.overlay.observe(self.thread.thread_items().len(), now_ms_u64());
        let working = self.thread.claude_status.as_deref() == Some("working");
        let items = self.thread.thread_items();
        self.thread_view.update(cx, |tv, cx| {
            tv.apply(items, &d, cx);
            tv.set_working(working, cx);
        });
        // Prompt history (COMP-006) only changes when user items do; streaming
        // replaces the assistant tail, so skip the walk then.
        let touches_user = d.removed.start == 0 || items[d.inserted_range()].iter().any(|i| matches!(i, ThreadItem::User { .. }));
        if touches_user {
            let hist = studio_core::composer::prompt_history(items);
            self.composer.update(cx, |c, _| c.set_history(hist));
        }
        self.sync_composer(cx);
        // D19: an expired login ends this turn → the card.
        self.signed_out_check(cx);
        // P2-M7: links and captures (LINK-004, TAG-006).
        self.links_sync(cx);
    }

    /// Working/waiting, context meter, advertised commands, conversation id.
    fn sync_composer(&mut self, cx: &mut Context<Self>) {
        let t = &self.thread;
        let status = t.claude_status.as_deref();
        let (working, waiting) = (status == Some("working"), status == Some("waiting"));
        let pct = t.usage.and_then(|u| u.percent());
        let (commands, conv) = (t.commands.clone(), t.acp_session_id.clone());
        let toolbar = t.pickers.toolbar();
        self.composer.update(cx, |c, cx| {
            c.set_state(working, waiting, pct, &commands, conv, cx);
            c.set_toolbar(toolbar, cx);
        });
    }

    // ── CHAT-003/005: reconnect and resync ───────────────────────────────────

    /// The transport dropped: retry with Electron's backoff on a background thread.
    fn start_reconnect(&mut self, cx: &mut Context<Self>) {
        if self.engine_status == EngineStatus::Reconnecting {
            return;
        }
        self.engine_status = EngineStatus::Reconnecting;
        self.engine_refused = None;
        self.reconnect_attempt = 0;
        let (connect, t, quitting) = (self.connector.clone(), self.tx.clone(), self.quitting.clone());
        std::thread::Builder::new()
            .name("engine-reconnect".into())
            .spawn(move || {
                let t2 = t.clone();
                let q = quitting.clone();
                // The connector runs the engine guard before every connect-info: a
                // reconnect never restarts the daemon of another build (PLAN §2.8).
                let got = hub::reconnect_guarded(
                    &*connect,
                    |d| {
                        // Sleep in slices so quitting stops the loop promptly.
                        let end = std::time::Instant::now() + d;
                        while std::time::Instant::now() < end {
                            if q.load(Ordering::SeqCst) {
                                return false;
                            }
                            std::thread::sleep(std::time::Duration::from_millis(50));
                        }
                        true
                    },
                    hub::jitter_ms,
                    |n| {
                        let _ = t2.unbounded_send(Msg::Attempt(n));
                    },
                );
                let _ = t.unbounded_send(match got {
                    hub::Reconnect::Connected(c) => Msg::Reconnected(c),
                    _ if quitting.load(Ordering::SeqCst) => return,
                    hub::Reconnect::Refused(hub::GuardError::Conflict(c)) => Msg::Refused(studio_core::engine_guard::conflict_banner(&c)),
                    hub::Reconnect::Refused(e) => Msg::Refused(format!("Connection lost — {e}.")),
                    hub::Reconnect::GaveUp => Msg::Lost,
                });
            })
            .ok();
        cx.notify();
    }

    /// A fresh connection: re-wire the session list, re-list, and resync the
    /// open session (ENGINE-PROTOCOL §1.5).
    fn reconnected(&mut self, client: Client, cx: &mut Context<Self>) {
        self.client_gen += 1;
        self._sessions_sub = watch_client(&client, &self.tx, self.client_gen);
        self._studio_sub = crate::tasks::start_relay(&client, self.relay_log.clone());
        self.client = client;
        self.engine_status = EngineStatus::Connected;
        let (c, t) = (self.client.clone(), self.tx.clone());
        bg_spawn(cx, move || {
            if let Ok(l) = c.list_sessions() {
                let _ = t.unbounded_send(Msg::Sessions(l));
            }
        });
        if let Some(sid) = self.selected.clone() {
            self.resync(sid, cx);
        }
    }

    /// Re-subscribe and re-snapshot the open session; the snapshot re-seats
    /// the thread (CHAT-003), buffered live events are deduped by seq.
    pub(crate) fn resync(&mut self, sid: String, cx: &mut Context<Self>) {
        if self.selected.as_deref() != Some(sid.as_str()) {
            return;
        }
        self.thread.begin_resync();
        self.attach(sid, cx);
    }

    /// The attach protocol: subscribe, then snapshot (the thread buffers live events until it lands).
    fn attach(&mut self, sid: String, cx: &mut Context<Self>) {
        self.session_sub = None;
        // Each attach has its own generation: a snapshot or events of an earlier
        // attach of the same session (A → B → A while an 11 MB snapshot is in
        // flight) arriving late must not roll the thread back (stress flake:
        // a stale "working" status outlived the turn).
        self.attach_gen += 1;
        let gen = self.attach_gen;
        let t = self.tx.clone();
        let s2 = sid.clone();
        let Some(client) = self.client_or_status(&sid) else { return };
        self.session_sub = Some(client.on_session_event(&sid, move |ev| {
            let _ = t.unbounded_send(Msg::Event(s2.clone(), ev, Instant::now(), gen));
        }));
        let (c, t) = (client, self.tx.clone());
        bg_spawn(cx, move || {
            let (r, timing) = c.snapshot_timed(&sid);
            let m = match r {
                Ok(s) => Msg::Snapshot(sid, s.map(Box::new), timing, gen),
                Err(e) => Msg::Error(e.message),
            };
            let _ = t.unbounded_send(m);
        });
    }

    // ── CHAT-004: loading overlay ────────────────────────────────────────────

    fn show_overlay(&mut self, cx: &mut Context<Self>) {
        let n = self.thread.thread_items().len();
        self.overlay.show(now_ms_u64(), n);
        self.overlay_gen += 1;
        let gen = self.overlay_gen;
        cx.spawn(async move |this, cx| loop {
            let wait = this.update(cx, |this, _| (this.overlay_gen == gen).then(|| this.overlay.next_check_in(now_ms_u64())).flatten());
            let Ok(Some(ms)) = wait else { break };
            cx.background_executor().timer(std::time::Duration::from_millis(ms)).await;
            let shown = this.update(cx, |this, cx| {
                let shown = this.overlay.tick(now_ms_u64());
                if !shown {
                    cx.notify();
                }
                shown
            });
            if !matches!(shown, Ok(true)) {
                break;
            }
        })
        .detach();
        cx.notify();
    }

    // ── CHAT-020: bookmarks ──────────────────────────────────────────────────

    fn push_bookmarks(&mut self, cx: &mut Context<Self>) {
        let list = self.selected.as_deref().map(|s| self.bookmarks.get(s).to_vec()).unwrap_or_default();
        let items = self.thread.thread_items();
        self.thread_view.update(cx, |tv, cx| tv.set_bookmarks(list, items, cx));
    }

    /// After an Electron import rewrote the bookmarks file.
    pub(crate) fn reload_bookmarks(&mut self, text: Option<String>, cx: &mut Context<Self>) {
        if let Some(t) = text {
            self.bookmarks = BookmarkStore::from_json(&t);
            self.push_bookmarks(cx);
        }
    }

    /// After an Electron import rewrote the recent commands.
    pub(crate) fn set_recent_commands(&mut self, r: studio_core::composer::RecentCommands, cx: &mut Context<Self>) {
        self.composer.update(cx, |c, _| c.set_recent(r));
    }

    fn save_bookmarks(&self) {
        if let Some(p) = &self.bookmarks_path {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            // Atomic: temp file + rename (PLAN §2.4).
            let tmp = p.with_extension("json.tmp");
            if std::fs::write(&tmp, self.bookmarks.to_json()).is_ok() {
                let _ = std::fs::rename(&tmp, p);
            }
        }
    }

    fn add_bookmark(&mut self, b: Bookmark, cx: &mut Context<Self>) {
        let Some(sid) = self.selected.clone() else { return };
        let order: HashMap<String, usize> = self.thread.thread_items().iter().enumerate().map(|(i, it)| (it.id().to_string(), i)).collect();
        self.bookmarks.add(&sid, b, &order);
        self.save_bookmarks();
        self.push_bookmarks(cx);
    }

    fn remove_bookmark(&mut self, item_id: &str, cx: &mut Context<Self>) {
        let Some(sid) = self.selected.clone() else { return };
        self.bookmarks.remove(&sid, item_id);
        self.save_bookmarks();
        self.push_bookmarks(cx);
    }

    // ── session actions (SESS-006…011) ───────────────────────────────────────

    pub(crate) fn rename_session(&mut self, sid: String, name: String, cx: &mut Context<Self>) {
        let Some(c) = self.client_or_status(&sid) else { return };
        let t = self.tx.clone();
        bg_spawn(cx, move || {
            if let Err(e) = c.rename(&sid, &name) {
                let _ = t.unbounded_send(Msg::Error(e.message));
            }
        });
    }

    pub(crate) fn regenerate_title(&mut self, sid: String, cx: &mut Context<Self>) {
        if self.chrome.busy.contains_key(&sid) {
            return;
        }
        self.chrome.busy.insert(sid.clone(), "generating title");
        let Some(c) = self.client_or_status(&sid) else { return };
        let t = self.tx.clone();
        bg_spawn(cx, move || {
            match c.regenerate_title(&sid) {
                Err(e) => {
                    let _ = t.unbounded_send(Msg::Error(e.message));
                }
                // Electron stays silent here; a toast says why nothing changed.
                Ok(None) => {
                    let _ = t.unbounded_send(Msg::Toast(
                        crate::chrome::ToastKind::Warn,
                        "Couldn't generate a title".into(),
                        Some("The engine returned no title: no Claude credentials on this host, an empty conversation, or the request failed.".into()),
                    ));
                }
                Ok(Some(_)) => {}
            }
            let _ = t.unbounded_send(Msg::ActionDone(sid));
        });
        cx.notify();
    }

    pub(crate) fn restart_session(&mut self, sid: String, cx: &mut Context<Self>) {
        if self.chrome.busy.contains_key(&sid) {
            return;
        }
        self.chrome.busy.insert(sid.clone(), "restarting");
        let Some(c) = self.client_or_status(&sid) else { return };
        let t = self.tx.clone();
        bg_spawn(cx, move || {
            match c.restart(&sid) {
                Ok(_) => {
                    let _ = t.unbounded_send(Msg::Restarted(sid.clone()));
                }
                Err(e) => {
                    let _ = t.unbounded_send(Msg::Error(e.message));
                }
            }
            let _ = t.unbounded_send(Msg::ActionDone(sid));
        });
        cx.notify();
    }

    /// SESS-011 (after the confirm dialog).
    pub(crate) fn delete_session(&mut self, sid: String, cx: &mut Context<Self>) {
        let Some(c) = self.client_or_status(&sid) else { return };
        let t = self.tx.clone();
        bg_spawn(cx, move || {
            if let Err(e) = c.kill(&sid) {
                let _ = t.unbounded_send(Msg::Error(e.message));
            }
        });
    }

    /// SESS-001/002: create a session in `cwd` and open it.
    pub(crate) fn create_session_at(&mut self, cwd: String, cx: &mut Context<Self>) {
        let (c, t) = (self.client.clone(), self.tx.clone());
        bg_spawn(cx, move || match c.create_session(&cwd, None) {
            Ok(m) => {
                let _ = t.unbounded_send(Msg::Created(m.id));
            }
            Err(e) => {
                let _ = t.unbounded_send(Msg::Error(e.message));
            }
        });
    }

    /// The New Session picker needs the host's projects.
    pub(crate) fn load_projects(&mut self, cx: &mut Context<Self>) {
        let (c, t) = (self.client.clone(), self.tx.clone());
        bg_spawn(cx, move || {
            let _ = t.unbounded_send(Msg::Projects(c.list_projects().unwrap_or_default()));
        });
    }

    pub(crate) fn selected_meta_pub(&self) -> Option<&SessionMeta> {
        self.selected_meta()
    }

    fn composer_event(&mut self, ev: &ComposerEvent, cx: &mut Context<Self>) {
        let Some(sid) = self.selected.clone() else { return };
        let Some(c) = self.client_or_status(&sid) else { return };
        let t = self.tx.clone();
        match ev {
            ComposerEvent::Prompt(blocks) => {
                // COMP-008: sending clears the "follow up" flag.
                self.clear_unread_on_send(&sid, cx);
                self.thread_view.update(cx, |tv, cx| tv.stick_to_bottom(cx));
                let blocks = blocks.clone();
                bg_spawn(cx, move || {
                    if let Err(e) = c.prompt(&sid, blocks) {
                        let _ = t.unbounded_send(Msg::Error(e.message));
                    }
                });
            }
            ComposerEvent::Cancel => self.stop(cx),
            ComposerEvent::NewConversation => bg_spawn(cx, move || {
                if let Err(e) = c.new_conversation(&sid) {
                    let _ = t.unbounded_send(Msg::Error(e.message));
                }
            }),
            ComposerEvent::SetMode(id) => {
                // MODEL-001: optimistic label, then tell the engine.
                self.thread.pickers.set_mode_local(id);
                self.sync_composer(cx);
                let id = id.clone();
                bg_spawn(cx, move || {
                    if let Err(e) = c.set_mode(&sid, &id) {
                        let _ = t.unbounded_send(Msg::Error(e.message));
                    }
                });
            }
            ComposerEvent::SetModel(id) => {
                // MODEL-002: the label changes when the engine confirms (acp_model).
                self.thread.pickers.set_model_local(id);
                let id = id.clone();
                bg_spawn(cx, move || {
                    if let Err(e) = c.set_model(&sid, &id) {
                        let _ = t.unbounded_send(Msg::Error(e.message));
                    }
                });
            }
            ComposerEvent::SetEffort(id) => {
                self.thread.pickers.set_effort_local(id);
                let id = id.clone();
                bg_spawn(cx, move || {
                    if let Err(e) = c.set_effort(&sid, &id) {
                        let _ = t.unbounded_send(Msg::Error(e.message));
                    }
                });
            }
            ComposerEvent::Resume(id) => {
                self.resume_pending = true;
                self.thread_view.update(cx, |tv, cx| tv.stick_to_bottom(cx));
                let id = id.clone();
                bg_spawn(cx, move || {
                    if let Err(e) = c.resume_conversation(&sid, &id) {
                        let _ = t.unbounded_send(Msg::Error(e.message));
                    }
                });
            }
            ComposerEvent::LoadSkills => {
                let cwd = self.selected_meta().map(|m| m.cwd.clone()).unwrap_or_default();
                bg_spawn(cx, move || {
                    let all = c.list_skills(Some(&cwd)).unwrap_or_default();
                    let mine = studio_core::composer::skills_for_project(&all, &cwd);
                    let _ = t.unbounded_send(Msg::Skills(sid, mine));
                });
            }
            ComposerEvent::LoadConversations => bg_spawn(cx, move || {
                let list = c.list_conversations(&sid).unwrap_or_default();
                let _ = t.unbounded_send(Msg::Conversations(sid, list));
            }),
        }
    }

    /// Messages taken from the channel together: runs of events of one session
    /// are applied as one batch, the rest one by one, in order.
    fn handle_batch(&mut self, batch: Vec<Msg>, window: &mut Window, cx: &mut Context<Self>) {
        let mut run: Option<(String, Vec<(Value, Instant)>)> = None;
        for msg in batch {
            match msg {
                // From an earlier attach: dropped.
                Msg::Event(_, _, _, gen) if gen != self.attach_gen => {}
                Msg::Event(sid, ev, rx, _) if run.as_ref().is_none_or(|(s, _)| *s == sid) => {
                    run.get_or_insert_with(|| (sid, Vec::new())).1.push((ev, rx));
                }
                other => {
                    if let Some((sid, evs)) = run.take() {
                        self.apply_events(&sid, evs, cx);
                    }
                    match other {
                        Msg::Event(sid, ev, rx, _) => run = Some((sid, vec![(ev, rx)])),
                        m => self.handle(m, window, cx),
                    }
                }
            }
        }
        if let Some((sid, evs)) = run {
            self.apply_events(&sid, evs, cx);
        }
    }

    /// Live events of `sid` (ignored unless it is open): each goes through the
    /// thread model, the deltas are composed, and the view rebuilds the changed
    /// rows once. An `acp_reset` is applied on its own (the `/resume` overlay
    /// keys on the reset reaching the view).
    fn apply_events(&mut self, sid: &str, evs: Vec<(Value, Instant)>, cx: &mut Context<Self>) {
        if std::env::var_os("AGENT_STUDIO_DEBUG").is_some() {
            let types: Vec<&str> = evs.iter().map(|(e, _)| e.get("type").and_then(Value::as_str).unwrap_or("?")).collect();
            eprintln!("[ui] {} event(s) {sid}: {}", types.len(), types.join(" "));
        }
        if self.selected.as_deref() != Some(sid) {
            return;
        }
        let t0 = Instant::now();
        let mut delta: Option<Delta> = None;
        let mut model = std::time::Duration::ZERO;
        let mut stamps = Vec::with_capacity(evs.len());
        let mut replay_end = false;
        for (ev, rx) in evs {
            let ty = ev.get("type").and_then(Value::as_str).unwrap_or("").to_string();
            let thread_event = ty.starts_with("acp_")
                && !matches!(ty.as_str(), "acp_status" | "acp_mode" | "acp_model" | "acp_effort" | "acp_usage" | "acp_commands");
            // The engine emits mode/model once the adapter's loadSession resolved,
            // i.e. after the whole replay; a failed resume ends with an error.
            replay_end |= matches!(ty.as_str(), "acp_mode" | "acp_model" | "acp_error");
            stamps.push((rx, thread_event));
            if ty == "acp_reset" {
                if let Some(d) = delta.take() {
                    self.push_delta(d, cx);
                }
            }
            let tm = Instant::now();
            let d = self.thread.apply_event(ev);
            model += tm.elapsed();
            if let Some(d) = d {
                if ty == "acp_reset" {
                    self.push_delta(d, cx);
                } else {
                    delta = Some(delta.map_or(d.clone(), |acc| acc.then(&d)));
                }
            }
        }
        match delta {
            Some(d) => self.push_delta(d, cx),
            None => {
                let working = self.thread.claude_status.as_deref() == Some("working");
                self.thread_view.update(cx, |tv, cx| tv.set_working(working, cx));
                self.sync_composer(cx);
                // D19: the status change that ends a failed turn (no new items).
                self.signed_out_check(cx);
                // TAG-006: a turn that ends without new items is captured too.
                self.links_sync(cx);
            }
        }
        let bytes = self.client_for(sid).map_or(0, |c| c.bytes_received());
        self.with_trace(cx, |t| {
            for (rx, thread_event) in stamps {
                t.event(rx, thread_event);
            }
            t.model += model;
            t.handled += t0.elapsed();
            t.bytes_now = bytes;
            if replay_end && t.replay && t.snapshot_done {
                t.replay_done = true;
            }
        });
    }

    fn handle(&mut self, msg: Msg, window: &mut Window, cx: &mut Context<Self>) {
        if std::env::var_os("AGENT_STUDIO_DEBUG").is_some() {
            match &msg {
                Msg::Snapshot(s, snap, _, _) => eprintln!("[ui] snapshot {s}: {:?} events", snap.as_ref().map(|x| x.events.len())),
                Msg::Error(e) => eprintln!("[ui] error: {e}"),
                Msg::Attempt(n) => eprintln!("[ui] reconnect attempt {n}"),
                Msg::Disconnected(g) => eprintln!("[ui] disconnected (client {g})"),
                _ => {}
            }
        }
        match msg {
            // Kept in the engine's order (ROSTER-003: rows don't jump).
            Msg::Sessions(list) => {
                self.local_sessions = list;
                self.sessions_changed(window, cx);
            }
            Msg::Event(sid, ev, rx, gen) => {
                if gen == self.attach_gen {
                    self.apply_events(&sid, vec![(ev, rx)], cx)
                }
            }
            Msg::Snapshot(sid, snap, timing, gen) => {
                if self.selected.as_deref() == Some(sid.as_str()) && gen == self.attach_gen {
                    match snap {
                        Some(s) => {
                            let t0 = Instant::now();
                            let loading = s.loading.unwrap_or(false);
                            let events = s.events.len();
                            let d = self.thread.apply_snapshot(*s);
                            let model = t0.elapsed();
                            self.push_delta(d, cx);
                            let bytes = self.client_for(&sid).map_or(0, |c| c.bytes_received());
                            self.with_trace(cx, |t| {
                                t.snapshot(timing, events, loading);
                                t.model += model;
                                t.handled += t0.elapsed();
                                t.bytes_now = bytes;
                            });
                            // CHAT-004: a resumed / reconnected conversation is replaying.
                            if loading {
                                self.show_overlay(cx);
                            }
                            self.push_bookmarks(cx);
                        }
                        None => self.status = Some("Session not found".into()),
                    }
                    self.thread_view.update(cx, |tv, cx| tv.stick_to_bottom(cx));
                }
            }
            Msg::Disconnected(gen) if gen == self.client_gen => {
                self.session_sub = None;
                self.start_reconnect(cx);
            }
            Msg::Disconnected(_) => {}
            Msg::Attempt(n) => self.reconnect_attempt = n,
            Msg::Reconnected(c) => self.reconnected(c, cx),
            Msg::Lost => self.engine_status = EngineStatus::Lost,
            Msg::Refused(why) => {
                eprintln!("[engine] reconnect refused: {why}");
                self.engine_status = EngineStatus::Lost;
                self.engine_refused = Some(why);
            }
            Msg::Projects(p) => {
                if let Some(pal) = self.chrome.palette.clone() {
                    pal.update(cx, |pal, cx| pal.set_projects(p, cx));
                }
            }
            Msg::ActionDone(sid) => {
                self.chrome.busy.remove(&sid);
            }
            Msg::Restarted(sid) => self.resync(sid, cx),
            Msg::Toast(kind, text, details) => self.chrome.toast(kind, text, details, cx),
            Msg::Created(sid) => {
                self.named = true;
                self.select(sid, window, cx);
            }
            Msg::Files(sid, index) => {
                if self.selected.as_deref() == Some(sid.as_str()) {
                    self.thread_view.update(cx, |tv, cx| tv.set_files(index, cx));
                }
            }
            Msg::AgentRoots(sid, roots) => {
                if self.selected.as_deref() == Some(sid.as_str()) {
                    self.thread_view.update(cx, |tv, cx| tv.set_extra_roots(roots, cx));
                }
            }
            Msg::Error(e) => self.status = Some(e),
            Msg::Agents(list) => self.roster_set_agents(list),
            Msg::AgentOpened(sid, character) => self.agent_opened(sid, character, window, cx),
            Msg::ElectronCheck => self.electron_check(false, cx),
            Msg::Usage(key, r) => self.usage_result(key, r, cx),
            Msg::Hosts(m) => self.hosts_msg(m, window, cx),
            // The demo's default session, unless one was asked for by name.
            Msg::Select(sid) if !self.named => self.select(sid, window, cx),
            Msg::Select(_) => {}
            Msg::Skills(sid, list) => {
                if self.selected.as_deref() == Some(sid.as_str()) {
                    self.composer.update(cx, |c, cx| c.set_skills(list, cx));
                }
            }
            Msg::Conversations(sid, list) => {
                if self.selected.as_deref() == Some(sid.as_str()) {
                    self.composer.update(cx, |c, cx| c.set_conversations(list, cx));
                }
            }
        }
        cx.notify();
    }

    /// A host's session list changed (the local engine's, or an SSH host's —
    /// P3-M2): the union is rebuilt, kept in each engine's order (ROSTER-003:
    /// rows don't jump), and everything that follows the list is updated.
    pub(crate) fn sessions_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.rebuild_sessions();
        let live: HashSet<String> = self.sessions.iter().map(|m| m.id.clone()).collect();
        // SESS-013 / PREF-004: drafts and bookmarks behind the prune gate.
        if self.may_prune() {
            self.composer.update(cx, |c, _| c.prune_drafts(&live));
            let before = self.bookmarks.clone();
            self.bookmarks.prune(&live);
            if before != self.bookmarks {
                self.save_bookmarks();
            }
            self.links_prune(&live, cx);
        }
        // The open session was deleted (or its host disconnected): close its chat (SESS-011, SSH-009).
        if self.selected.as_ref().is_some_and(|s| !live.contains(s)) {
            self.selected = None;
            self.session_sub = None;
            self.thread = SessionThread::new();
            self.composer.update(cx, |c, cx| c.set_session(None, window, cx));
        }
        self.roster_on_sessions(cx);
        self.push_task_sessions(cx);
        self.usage_sync_targets(cx);
        self.transfer_sessions_changed(cx);
        if self.select_first && self.selected.is_none() {
            let newest = self.sessions.iter().max_by(|a, b| {
                let ka = a.last_attached_at.as_deref().unwrap_or(&a.created_at);
                let kb = b.last_attached_at.as_deref().unwrap_or(&b.created_at);
                ka.cmp(kb)
            });
            if let Some(first) = newest.map(|m| m.id.clone()) {
                self.select_first = false;
                self.select(first, window, cx);
            }
        }
        if let Some(name) = self.select_name.clone() {
            if let Some(sid) = self.sessions.iter().find(|m| m.name == name).map(|m| m.id.clone()) {
                self.select_name = None;
                self.select(sid, window, cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn select(&mut self, sid: String, window: &mut Window, cx: &mut Context<Self>) {
        // Opening a session closes the board and the switcher (SESS-004, NAV-009).
        self.chrome.switcher = None;
        self.close_board(window, cx);
        if self.selected.as_deref() == Some(sid.as_str()) {
            return;
        }
        let old = self.selected.clone();
        // COMP-005: keep the old session's draft, show this one's; focus the box.
        self.composer.update(cx, |c, cx| c.set_session(Some(sid.clone()), window, cx));
        // Attach protocol: subscribe, then snapshot; the thread buffers live events until it lands.
        self.session_sub = None;
        self.thread = SessionThread::new();
        let cwd = self.sessions.iter().find(|m| m.id == sid).map(|m| m.cwd.clone());
        let bytes = self.client_for(&sid).map_or(0, |c| c.bytes_received());
        self.thread_view.update(cx, |tv, cx| {
            tv.clear(cx);
            tv.start_trace(&sid, bytes, cx);
            tv.set_cwd(cwd.clone(), cx);
        });
        self.selected = Some(sid.clone());
        self.overlay.hide();
        self.resume_pending = false;
        self.chrome.renaming = None;
        self.attach(sid.clone(), cx);
        self.push_bookmarks(cx);
        self.push_task_sessions(cx);
        self.roster_on_view(old.as_deref(), cx);
        self.usage_on_select(cx);
        // P2-M7: the previous session's links go; the repo link is fetched.
        self.links_sync(cx);
        // MEDIA-003: an agent's session also shows images from the agent's home
        // and allowed folders (those not under the session folder).
        if let Some(agent) = self.sessions.iter().find(|m| m.id == sid && m.host.is_none()).and_then(|m| m.agent_id.clone()) {
            let (c, t, s4, root) = (self.client.clone(), self.tx.clone(), sid.clone(), cwd.clone());
            bg_spawn(cx, move || {
                let Some(a) = c.list_agents().ok().and_then(|l| l.into_iter().find(|a| a.id == agent)) else { return };
                let roots = studio_core::media::agent_roots(&a.home, &a.allowed_folders, root.as_deref());
                let _ = t.unbounded_send(Msg::AgentRoots(s4, roots));
            });
        }
        // Project file index for file links (local sessions; SSH comes in Phase 3).
        if let Some(cwd) = cwd.filter(|c| Path::new(c).is_dir()) {
            let t = self.tx.clone();
            bg_spawn(cx, move || {
                let files = walk_files(Path::new(&cwd), 20_000);
                let _ = t.unbounded_send(Msg::Files(sid, FileIndex::new(cwd, files)));
            });
        }
        cx.notify();
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.selected.clone() else { return };
        let Some(c) = self.client_or_status(&sid) else { return };
        bg_spawn(cx, move || {
            let _ = c.cancel(&sid);
        });
    }

    /// PERM-005: stamp the form answered locally (the engine sends no live
    /// "resolved" event), then send the response.
    fn answer_form(&mut self, request_id: String, response: Value, cx: &mut Context<Self>) {
        let Some(sid) = self.selected.clone() else { return };
        let d = self.thread.resolve_elicitation(&request_id, &response);
        self.push_delta(d, cx);
        cx.notify();
        let Some(c) = self.client_or_status(&sid) else { return };
        let t = self.tx.clone();
        bg_spawn(cx, move || {
            if let Err(e) = c.elicitation_response(&sid, &request_id, response) {
                let _ = t.unbounded_send(Msg::Error(e.message));
            }
        });
    }

    fn answer(&mut self, request_id: String, option: Option<String>, cx: &mut Context<Self>) {
        let Some(sid) = self.selected.clone() else { return };
        let d = self.thread.resolve_permission(&request_id, option.as_deref());
        self.push_delta(d, cx);
        cx.notify();
        let Some(c) = self.client_or_status(&sid) else { return };
        bg_spawn(cx, move || {
            let _ = c.permission_response(&sid, &request_id, option.as_deref());
        });
    }

    /// SESS-001: "+ New" opens the New Session picker.
    pub(crate) fn new_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_palette(window, cx);
    }

    /// Screenshot helper: select from the last markdown reply's last blocks
    /// into the following message.
    #[cfg(feature = "screenshot")]
    pub fn demo_select(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.thread_view.update(cx, |tv, cx| tv.select_across_last_reply(cx));
    }

    /// Screenshot helper (M3): expand every tool card that has a body.
    #[cfg(feature = "screenshot")]
    pub fn demo_expand(&mut self, cx: &mut Context<Self>) {
        self.thread_view.update(cx, |tv, cx| tv.expand_all_tools(cx));
    }

    /// Screenshot helper (M4): scroll up `scroll` px from the end and/or open
    /// the gallery at image `lightbox`.
    #[cfg(feature = "screenshot")]
    pub fn demo_media(&mut self, scroll: Option<f32>, lightbox: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.thread_view.update(cx, |tv, cx| tv.demo_media(scroll, lightbox, window, cx));
    }

    #[cfg(feature = "screenshot")]
    pub fn probe_thread_view(&self) -> Entity<ThreadView> {
        self.thread_view.clone()
    }

    pub(crate) fn thread_view_entity(&self) -> Entity<ThreadView> {
        self.thread_view.clone()
    }

    #[cfg(feature = "screenshot")]
    pub fn probe_items(&self) -> Vec<ThreadItem> {
        self.thread.thread_items().to_vec()
    }

    /// Probe: the open session's folder.
    #[cfg(feature = "screenshot")]
    pub fn probe_cwd(&self) -> Option<String> {
        self.selected_meta().map(|m| m.cwd.clone())
    }

    /// Probe: open the session called `name`; false if there is none.
    #[cfg(feature = "screenshot")]
    pub fn probe_select_name(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(sid) = self.sessions.iter().find(|m| m.name == name).map(|m| m.id.clone()) else { return false };
        // The demo's late "open the M1 session" must not switch away.
        self.named = true;
        self.select(sid, window, cx);
        true
    }

    /// Probe: stop the sandbox daemon and remove its folder now (the probe
    /// exits the process without the normal quit path).
    #[cfg(feature = "screenshot")]
    pub fn probe_shutdown(&mut self) {
        self.hosts_shutdown();
        drop(self._sandbox.take());
    }

    /// Probe: send `text` to the open session as a prompt.
    #[cfg(feature = "screenshot")]
    pub fn probe_prompt(&mut self, text: &str, cx: &mut Context<Self>) {
        self.composer_event(&ComposerEvent::Prompt(json!([{ "type": "text", "text": text }])), cx);
    }

    #[cfg(feature = "screenshot")]
    pub fn probe_composer(&self) -> Entity<Composer> {
        self.composer.clone()
    }

    /// Probe: the selected session's user prompts and item count.
    #[cfg(feature = "screenshot")]
    pub fn probe_thread(&self) -> (Vec<String>, usize) {
        let items = self.thread.thread_items();
        let users = items
            .iter()
            .filter_map(|i| match i {
                ThreadItem::User { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect();
        (users, items.len())
    }

    #[cfg(feature = "screenshot")]
    pub fn probe_sessions(&self) -> (Option<String>, Vec<String>) {
        (self.selected.clone(), self.sessions.iter().map(|m| m.id.clone()).collect())
    }

    #[cfg(feature = "screenshot")]
    pub fn probe_select(&mut self, sid: String, window: &mut Window, cx: &mut Context<Self>) {
        self.select(sid, window, cx);
    }

    #[cfg(feature = "screenshot")]
    pub fn probe_status(&self) -> Option<String> {
        self.thread.claude_status.clone()
    }

    /// Probe: images on the last user prompt, the conversation id, and the
    /// session's past conversation ids (blocking engine call).
    #[cfg(feature = "screenshot")]
    pub fn probe_extra(&self) -> (usize, Option<String>, Vec<String>) {
        let images = self
            .thread
            .thread_items()
            .iter()
            .rev()
            .find_map(|i| match i {
                ThreadItem::User { images, .. } => Some(images.as_ref().map_or(0, |v| v.len())),
                _ => None,
            })
            .unwrap_or(0);
        let convs = self
            .selected
            .as_deref()
            .and_then(|sid| self.client_for(sid)?.list_conversations(sid).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|c| c.session_id)
            .collect();
        (images, self.thread.acp_session_id.clone(), convs)
    }

    /// Probe: select a line of the last reply and press Mention.
    #[cfg(feature = "screenshot")]
    pub fn probe_mention(&mut self, cx: &mut Context<Self>) {
        self.thread_view.update(cx, |tv, cx| {
            tv.select_in_last_reply(cx);
            tv.mention_selection(cx);
        });
    }

    /// Screenshot helper (M2): Mention a selection inside the last reply, type
    /// two more lines and an "@" mention, and paste an image.
    #[cfg(feature = "screenshot")]
    pub fn demo_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.thread_view.update(cx, |tv, cx| {
            tv.select_in_last_reply(cx);
            tv.mention_selection(cx);
        });
        // The Mention event is delivered after this update; type once it landed.
        // "@" asks the engine for the skills (seeded by seed_demo).
        let composer = self.composer.clone();
        window.defer(cx, move |window, cx| {
            composer.update(cx, |c, cx| {
                c.demo_type("Is this still open?\nAnd could you use ", window, cx);
                c.demo_type("@", window, cx);
                c.demo_attach(gpui::Image::from_bytes(gpui::ImageFormat::Png, demo_png(48, 32)), cx);
            });
        });
    }

    fn selected_meta(&self) -> Option<&SessionMeta> {
        self.sessions.iter().find(|m| Some(&m.id) == self.selected.as_ref())
    }
}

pub fn button(id: impl Into<SharedString>, label: impl Into<SharedString>, color: u32) -> gpui::Stateful<gpui::Div> {
    let c: Hsla = rgb(color).into();
    div()
        .id(gpui::ElementId::Name(id.into()))
        .px_2()
        .py(px(2.))
        .rounded_md()
        .border_1()
        .border_color(c)
        .text_color(c)
        .text_size(px(12.))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(SURFACE())))
        .child(label.into())
}

/// The seeded demo reply (the fake adapter echoes the prompt as "Echo: …").
pub const DEMO_MARKDOWN: &str = "a reply with **bold**, *italic*, ~~struck~~ and `inline code`.

## Markdown in the thread

The entry point is src/main.rs:3 and the docs are in `README.md`; see https://example.com for more.

1. Parse the events
   - nested bullet
   - another one with `code`
2. Render the blocks

- [x] incremental thread model
- [ ] multi-line composer (M2)

| Crate | Purpose | Tests |
|:--|:--|--:|
| core | thread + markdown model | 25 |
| ui | selectable text | — |

```rust
fn main() {
    println!(\"hello from a code block\");
}
```

> Raw HTML like <b>this</b> stays text.";

/// M3 demo: highlighted code in a few languages, a table and nested GFM.
pub const DEMO_CODE: &str = "here are the pieces, **highlighted**:

```rust
/// Parses `key = value`.
pub fn parse_line(line: &str) -> Option<(&str, &str)> {
    let (k, v) = line.split_once('=')?; // split once
    Some((k.trim(), v.trim()))
}
```

```ts
export async function load(path: string): Promise<Config> {
  const text = await fs.readFile(path, 'utf8')
  return { ...DEFAULTS, ...JSON.parse(text), loadedAt: Date.now() }
}
```

```python
def fib(n: int) -> int:
    \"\"\"Naive Fibonacci.\"\"\"
    return n if n < 2 else fib(n - 1) + fib(n - 2)
```

```bash
cargo test --workspace && echo \"ok: $(date)\" # run everything
```

| Language | Highlighter | Status |
|:--|:--:|--:|
| Rust | syntect | ✅ |
| TypeScript | JavaScript grammar | ~~missing~~ partial |
| Mermaid | — (Phase 5) | source only |

> 1. quoted list
>    - [x] nested task
>    - [ ] with `code` and a [link](https://example.com)";

/// A gradient PNG (stored, uncompressed): the demo's pasted images, image tests.
pub fn demo_png(w: u32, h: u32) -> Vec<u8> {
    fn crc32(data: &[u8]) -> u32 {
        let mut c = 0xffff_ffffu32;
        for &b in data {
            c ^= u32::from(b);
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }
    fn chunk(out: &mut Vec<u8>, ty: &[u8], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let mut body = ty.to_vec();
        body.extend_from_slice(data);
        out.extend(&body);
        out.extend(crc32(&body).to_be_bytes());
    }
    let mut raw = Vec::new();
    for y in 0..h {
        raw.push(0); // filter: none
        for x in 0..w {
            raw.extend([(80 + x * 3) as u8, (120 + y * 3) as u8, 0xf0]);
        }
    }
    // zlib: header, stored blocks of at most 64 KiB, adler32.
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(0xffff).collect();
    for (i, blk) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        z.extend((blk.len() as u16).to_le_bytes());
        z.extend((!(blk.len() as u16)).to_le_bytes());
        z.extend(*blk);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    z.extend(((b << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut ihdr = Vec::new();
    ihdr.extend(w.to_be_bytes());
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([8, 2, 0, 0, 0]); // 8-bit RGB
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// Skills for the @-autosuggest demo: two personal, one in the project.
fn seed_skills(home: &Path, cwd: &Path) {
    for (dir, name, desc) in [
        (home.join(".claude/skills/pdf"), "pdf", "Read and write PDF files"),
        (home.join(".claude/skills/release-notes"), "release-notes", "Draft release notes from merged PRs"),
        (cwd.join(".claude/skills/deploy"), "deploy", "Deploy the demo app to staging"),
    ] {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("SKILL.md"), format!("---\nname: {name}\ndescription: {desc}\n---\nDo it.\n"));
    }
}

fn seed_demo(c: &Client, cwd: &Path) -> Option<String> {
    if let Some(home) = cwd.parent().map(|r| r.join("h")) {
        seed_skills(&home, cwd);
    }
    let _ = std::fs::create_dir_all(cwd.join("src"));
    let _ = std::fs::write(cwd.join("src/main.rs"), "// demo\n\nfn main() {}\n");
    let _ = std::fs::write(cwd.join("README.md"), "# demo\n");
    let cwd = cwd.to_str().unwrap_or("~");
    let wait_ready = |sid: &str| {
        for _ in 0..100 {
            if c.snapshot(sid).ok().flatten().is_some_and(|s| s.acp_session_id.is_some()) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    };
    let idle = |sid: &str| {
        std::thread::sleep(std::time::Duration::from_millis(300));
        for _ in 0..100 {
            if c.snapshot(sid).ok().flatten().is_some_and(|s| s.claude_status.as_deref() != Some("working")) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    };
    for name in ["refactor-parser", "fix-login-bug"] {
        if let Ok(m) = c.create_session(cwd, Some(name)) {
            wait_ready(&m.id);
            let _ = c.prompt_text(&m.id, "hello there");
            idle(&m.id);
        }
    }
    // M3: one session per card type (the fake adapter's demo prompts).
    for (name, prompts) in [
        ("M3 code & tables", &["Show me some code", DEMO_CODE][..]),
        ("M3 tool cards", &["Fix CRLF handling in the parser", "demo-tools"][..]),
        ("M3 plan approval", &["Plan the highlighting work first", "demo-plan"][..]),
        ("M3 question form", &["Ask me what you need to know", "form"][..]),
    ] {
        if let Ok(m) = c.create_session(cwd, Some(name)) {
            wait_ready(&m.id);
            for p in prompts {
                let _ = c.prompt(&m.id, json!([{ "type": "text", "text": p }]));
                idle(&m.id);
            }
        }
    }
    // M4: a pasted image in a bubble, a tool screenshot, markdown images that
    // load and one placeholder per reason (the fake adapter's "demo-images").
    if let Ok(m) = c.create_session(cwd, Some("M4 images")) {
        wait_ready(&m.id);
        let png = studio_core::composer::base64_encode(&demo_png(160, 100));
        let _ = c.prompt(
            &m.id,
            json!([{ "type": "image", "mimeType": "image/png", "data": png }, { "type": "text", "text": "What's in this picture?" }]),
        );
        idle(&m.id);
        let _ = c.prompt_text(&m.id, "demo-images");
        idle(&m.id);
    }
    seed_team(c, cwd);
    if let Ok(m) = c.create_session(cwd, Some("M1 thread demo")) {
        wait_ready(&m.id);
        let _ = c.prompt_text(&m.id, "Can you summarise what changed?");
        idle(&m.id);
        let _ = c.prompt(&m.id, json!([{ "type": "text", "text": DEMO_MARKDOWN }]));
        idle(&m.id);
        // CHAT-016: an error row.
        let _ = c.prompt_text(&m.id, "error");
        idle(&m.id);
        // CHAT-015: an interrupted turn.
        let _ = c.prompt_text(&m.id, "slow");
        std::thread::sleep(std::time::Duration::from_millis(300));
        let _ = c.cancel(&m.id);
        idle(&m.id);
        return Some(m.id);
    }
    None
}

/// P2-M1 demo: a team for the roster and the strip — agent "Mia" whose front
/// chat waits for a permission, with a running task and a finished one; agent
/// "Bo Builder" with no front chat (not running); a plain running session.
pub const TEAM_AGENT: &str = "Mia";
pub const TEAM_IDLE_AGENT: &str = "Bo Builder";
pub const TEAM_RUNNING_TASK: &str = "Mia · Port the roster #42";
pub const TEAM_DONE_TASK: &str = "Mia · Release notes";
pub const TEAM_PLAIN_RUNNING: &str = "watch CI – tiếng Việt";

fn seed_team(c: &Client, cwd: &str) {
    let ready = |sid: &str| {
        for _ in 0..100 {
            if c.snapshot(sid).ok().flatten().is_some_and(|s| s.acp_session_id.is_some() && s.claude_status.as_deref() != Some("working")) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    };
    if let Ok(mia) = c.create_agent(TEAM_AGENT, "Release") {
        ready(&mia.session.id);
        let home = mia.agent.home.clone();
        if let Ok(t) = c.create_agent_session(&home, TEAM_DONE_TASK, &mia.agent.id, Some("t-notes")) {
            ready(&t.id);
            let _ = c.prompt_text(&t.id, "Draft the notes");
        }
        if let Ok(t) = c.create_agent_session(&home, TEAM_RUNNING_TASK, &mia.agent.id, Some("t-roster")) {
            ready(&t.id);
            let _ = c.prompt_text(&t.id, "slow");
        }
        let _ = c.prompt_text(&mia.session.id, "permission");
    }
    if let Ok(bo) = c.create_agent(TEAM_IDLE_AGENT, "Builds things") {
        ready(&bo.session.id);
        let _ = c.kill(&bo.session.id);
    }
    if let Ok(m) = c.create_session(cwd, Some(TEAM_PLAIN_RUNNING)) {
        ready(&m.id);
        let _ = c.prompt_text(&m.id, "slow");
    }
}

/// P2-M2 demo: the character the seeded Electron export gives the plain running session.
pub const ELECTRON_CHARACTER: &str = "Scout";
/// …and the face it gives Mia (her interim face would be another).
pub const ELECTRON_MIA_LOOK: &str = "panda";

/// P2-M2 demo: what an Electron app with this team would have exported
/// (`<sandbox>/electron-userdata/electron-export.json`, docs/rewrite/ELECTRON-DATA.md):
/// Mia's character (her face, linked to her agent), "Scout" on the plain
/// running session, a pin and a tag. Never written outside the sandbox.
fn seed_electron_export(c: &Client, dir: &Path) -> bool {
    let Ok(agents) = c.list_agents() else { return false };
    let Some(mia) = agents.iter().find(|a| a.name == TEAM_AGENT) else { return false };
    let sessions = c.list_sessions().unwrap_or_default();
    let plain = sessions.iter().find(|m| m.name == TEAM_PLAIN_RUNNING).map(|m| m.id.clone()).unwrap_or_default();
    let mut assignments = serde_json::Map::new();
    if let Some(front) = &mia.front_sid {
        assignments.insert(front.clone(), json!("electron-mia"));
    }
    assignments.insert(plain.clone(), json!("electron-scout"));
    let characters = json!({ "state": { "characters": [
        { "id": "electron-mia", "name": TEAM_AGENT, "role": "Release", "look": ELECTRON_MIA_LOOK, "agent": { "id": mia.id, "host": null } },
        { "id": "electron-scout", "name": ELECTRON_CHARACTER, "role": "Watches CI", "look": "fox" },
    ], "assignments": assignments }, "version": 3 });
    let prefs = json!({ "state": { "pinnedSessions": { plain.clone(): true }, "sessionTag": { plain: "bug" } }, "version": 2 });
    let export = json!({
        "format": studio_core::electron_data::EXPORT_FORMAT,
        "version": 1,
        "exportedAt": "2026-12-28T00:00:00.000Z",
        "appVersion": "0.6.6",
        "localStorage": {
            "studio.colorTheme": "dark-modern",
            "agent-studio.view-prefs": prefs.to_string(),
            "agent-studio.tags": json!({ "state": { "tags": [{ "id": "bug", "name": "Bug", "color": "red" }] }, "version": 1 }).to_string(),
            "agent-studio.characters": characters.to_string(),
            "agent-studio.captures": null,
            // No recent commands: the composer probe checks the "/" list order.
            "agent-studio.recent-commands": null,
            "agent-studio.bookmarks": null,
        },
    });
    let _ = std::fs::create_dir_all(dir);
    std::fs::write(dir.join(studio_core::electron_data::EXPORT_FILE), serde_json::to_string_pretty(&export).unwrap_or_default()).is_ok()
}

/// The name of the real-shape demo's big session (stress probe).
pub const REAL_SHAPE_SESSION: &str = "Real-shape thread – tiếng Việt ⌘";
/// Rounds in the big session: each is 5–6 rows (thought, read, command, diff,
/// reply; an image every 10th), so ~1,100 rows with long outputs.
pub const REAL_SHAPE_ROUNDS: usize = 200;

/// The real-shape demo seed: on with `AGENT_STUDIO_DEMO=real` and in every
/// window probe (`AGENT_STUDIO_PROBE`), so probes run against data shaped
/// like a real engine's rather than the small demo alone.
pub fn real_shape_demo() -> bool {
    std::env::var("AGENT_STUDIO_DEMO").as_deref() == Ok("real") || std::env::var_os("AGENT_STUDIO_PROBE").is_some_and(|v| !v.is_empty())
}

/// Seeded after the small demo (which stays selected): many sessions with
/// long non-ASCII names, and one big thread from the fake adapter's
/// "demo-big" turn — long tool outputs, diffs, images, code and tables.
/// The real-shape seed's small sessions: `"<name> #<i>"` for i in 0..REAL_SHAPE_COUNT.
const REAL_SHAPE_NAMES: [&str; 6] = [
    "Sửa lỗi đăng nhập",
    "Refactor parser – CRLF ⌘",
    "日本語のセッション",
    "Release notes ✅ 🚀",
    "A very long session name that keeps going well past the width of the sessions list",
    "café / naïve / Zürich",
];
pub const REAL_SHAPE_COUNT: usize = 24;

/// One of the real-shape seed's small sessions (probes wait for their turns).
#[cfg_attr(not(feature = "screenshot"), allow(dead_code))]
pub fn is_real_shape_name(name: &str) -> bool {
    name.rsplit_once(" #")
        .is_some_and(|(base, n)| REAL_SHAPE_NAMES.contains(&base) && n.parse::<usize>().is_ok_and(|n| n < REAL_SHAPE_COUNT))
}

fn seed_real_shape(c: &Client, cwd: &Path) {
    let cwd = cwd.to_str().unwrap_or("~");
    const NAMES: [&str; 6] = REAL_SHAPE_NAMES;
    let mut ids = Vec::new();
    for i in 0..REAL_SHAPE_COUNT {
        if let Ok(m) = c.create_session(cwd, Some(&format!("{} #{i}", NAMES[i % NAMES.len()]))) {
            ids.push(m.id);
        }
    }
    let big = c.create_session(cwd, Some(REAL_SHAPE_SESSION)).ok().map(|m| m.id);
    let ready = |sid: &str| c.snapshot(sid).ok().flatten().is_some_and(|s| s.acp_session_id.is_some());
    for _ in 0..200 {
        if ids.iter().chain(big.iter()).all(|s| ready(s)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    for (i, sid) in ids.iter().enumerate() {
        let _ = c.prompt_text(sid, &format!("{} – xin chào {i}", NAMES[i % NAMES.len()]));
    }
    if let Some(sid) = big {
        let _ = c.prompt_text(&sid, "Fix every module – tiếng Việt, 日本語, ⌘K");
        std::thread::sleep(std::time::Duration::from_millis(300));
        for _ in 0..100 {
            if c.snapshot(&sid).ok().flatten().is_some_and(|s| s.claude_status.as_deref() != Some("working")) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let _ = c.prompt_text(&sid, &format!("demo-big {REAL_SHAPE_ROUNDS}"));
    }
}

/// The resume demo's big session (`AGENT_STUDIO_DEMO=resume`, load probe).
pub const RESUME_SESSION: &str = "Resumed big thread – tiếng Việt ⌘";
/// The resume demo's short session.
pub const SMALL_SESSION: &str = "Short session";

/// `AGENT_STUDIO_DEMO=resume`: the first open of a long session goes through
/// the engine's resume path, as after a daemon restart or the 2-hour idle
/// suspension — the snapshot is empty (`loading`) and the adapter replays the
/// whole conversation as live events.
pub fn resume_demo() -> bool {
    std::env::var("AGENT_STUDIO_DEMO").as_deref() == Ok("resume")
}

/// Rounds of the resume demo's `demo-big` turn (`AGENT_STUDIO_DEMO_ROUNDS`,
/// default 500: ~5,000 events, ~2,600 rows, ~10 MB with 130 KB outputs).
pub fn resume_demo_rounds() -> usize {
    std::env::var("AGENT_STUDIO_DEMO_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(500)
}

/// Seeds [`RESUME_SESSION`] before the app connects: a few short turns and a
/// long `demo-big` turn, waited for. The caller then stops the daemon, which
/// persists the session as suspended.
pub fn seed_resume_demo(c: &Client, cwd: &Path, rounds: usize) -> anyhow::Result<()> {
    // A project the replies' paths point into: every other `src/mod_N.rs`
    // exists (file links), plus ~3,000 other files for the index walk.
    std::fs::create_dir_all(cwd.join("src"))?;
    for r in (1..=rounds).step_by(2) {
        std::fs::write(cwd.join(format!("src/mod_{r}.rs")), format!("pub fn round_{r}() {{}}\n"))?;
    }
    for d in 0..30 {
        let dir = cwd.join(format!("pkg/p{d}/src"));
        std::fs::create_dir_all(&dir)?;
        for f in 0..100 {
            std::fs::write(dir.join(format!("f{f}.ts")), "export {};\n")?;
        }
    }
    std::fs::write(cwd.join("README.md"), "# resume demo\n")?;
    let cwd = cwd.to_str().unwrap_or("~");
    // A second, short session to switch to (load probe: re-open from the snapshot).
    if let Ok(small) = c.create_session(cwd, Some(SMALL_SESSION)) {
        for _ in 0..100 {
            if c.snapshot(&small.id).ok().flatten().is_some_and(|s| s.acp_session_id.is_some()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let _ = c.prompt_text(&small.id, "hello – xin chào");
    }
    let m = c.create_session(cwd, Some(RESUME_SESSION)).map_err(|e| anyhow::anyhow!("{e}"))?;
    let snap = |f: &dyn Fn(&Snapshot) -> bool| c.snapshot(&m.id).ok().flatten().is_some_and(|s| f(&s));
    let wait = |f: &dyn Fn(&Snapshot) -> bool, secs: u64| {
        let until = Instant::now() + std::time::Duration::from_secs(secs);
        while Instant::now() < until && !snap(f) {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    };
    wait(&|s| s.acp_session_id.is_some(), 10);
    // A turn is over at its acp_stop (counted from the live events: polling a
    // 20 MB snapshot would keep the daemon busy).
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let _sub = c.on_session_event(&m.id, move |e| {
        if e.get("type").and_then(Value::as_str) == Some("acp_stop") {
            let _ = tx.send(());
        }
    });
    let mut events = 0;
    for p in ["Fix every module – tiếng Việt, 日本語, ⌘K".to_string(), format!("demo-big {rounds}"), "Thanks – xin cảm ơn".into()]
    {
        let _ = c.prompt_text(&m.id, &p);
        rx.recv_timeout(std::time::Duration::from_secs(900)).map_err(|_| anyhow::anyhow!("resume demo: no end of turn for {p:?}"))?;
        events += 1;
    }
    eprintln!("resume demo: {events} turns done");
    Ok(())
}

impl Workspace {
    /// The sandbox's environment (`--sandbox`: the sign-in terminal runs the
    /// fake `claude` with the sandbox's HOME); None = this process's.
    pub(crate) fn sandbox_env(&self) -> Option<std::collections::BTreeMap<String, String>> {
        self._sandbox.as_ref().map(|s| s.env.clone())
    }

    pub(crate) fn composer_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_some() {
            self.composer.update(cx, |c, cx| c.focus(window, cx));
        }
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.roster_begin_frame();
        self.sync_badge();
        let items_empty = self.thread.thread_items().is_empty();
        let thread = if self.selected.is_none() {
            div().flex_1().into_any_element()
        } else if items_empty && (!self.thread.has_snapshot || self.thread.loading) && !self.overlay.is_shown() {
            div().flex_1().p_5().text_color(rgb(DIM())).child("Loading…").into_any_element()
        } else if items_empty && !self.overlay.is_shown() {
            // CHAT-006
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_1()
                .child("Ask Claude anything in this repo")
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(DIM()))
                        .child("Edits, commands, and explanations. Tool calls and permission requests appear inline."),
                )
                .into_any_element()
        } else {
            div().flex().flex_col().flex_1().min_h_0().child(self.thread_view.clone()).into_any_element()
        };
        let title = self.render_title_bar(window, cx);
        let strip = self.render_strip(window, cx);
        // NAV-001: the board is drawn over the chat and the roster (which keep
        // their state underneath); the roster hides while it's open.
        let board_open = self.board.open;
        let roster = (self.roster.prefs.roster_visible && !board_open).then(|| (self.render_sash(cx), self.render_roster(window, cx)));
        let activity = self.render_activity_bar(cx);
        let board = board_open.then(|| self.render_board(window, cx));
        self.roster_end_frame(cx);
        let dragging = self.sash_dragging();
        let banners = self.render_banners(cx);
        let overlay = self.render_overlay();
        let toasts = self.render_toasts(cx);
        let status_bar = self.render_status_bar(cx);
        let usage_popover = self.render_usage_popover(cx);
        let modal = self.render_modal(cx);
        let menu = self.render_menu();

        let (sash, roster) = roster.unzip();
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(BG()))
            .text_color(rgb(TEXT()))
            .text_size(px(13.5))
            .when(dragging, |d| d.cursor(gpui::CursorStyle::ResizeLeftRight))
            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, window, cx| this.sash_move(ev, window, cx)))
            .on_mouse_up(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| this.sash_up(cx)))
            // NAV-014 (bound in main.rs; work from any focused field).
            .on_action(cx.listener(|this, _: &crate::ToggleBoard, window, cx| this.toggle_board(window, cx)))
            .on_action(cx.listener(|this, _: &crate::TogglePalette, window, cx| this.toggle_palette(window, cx)))
            .on_action(cx.listener(|this, _: &crate::ToggleSwitcher, window, cx| this.toggle_switcher(window, cx)))
            .child(title)
            .children(strip)
            .children(banners)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(activity)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .when(board_open, |d| d.hidden())
                            .child(div().relative().flex().flex_col().flex_1().min_h_0().child(thread).children(overlay))
                            .children(self.render_signed_out(cx))
                            .when(self.selected.is_some(), |d| d.child(self.composer.clone())),
                    )
                    .children(board)
                    .children(sash)
                    .children(roster),
            )
            .child(status_bar)
            .children(toasts)
            .children(usage_popover)
            .children(modal)
            .children(menu)
    }
}

/// M5 probe / screenshot hooks.
#[cfg(feature = "screenshot")]
impl Workspace {
    /// P2-M8: the sandbox folder (exports are written there).
    pub fn probe_sandbox_root(&self) -> Option<std::path::PathBuf> {
        self._sandbox.as_ref().map(|sb| sb.root.clone())
    }

    /// Kill the sandbox daemon hard (SIGKILL), like a crash.
    pub fn probe_kill_daemon(&mut self) -> bool {
        match self._sandbox.as_mut() {
            Some(sb) => {
                sb.kill_daemon();
                true
            }
            None => false,
        }
    }

    pub fn probe_toast(&mut self, text: &str, details: Option<&str>, cx: &mut Context<Self>) {
        self.chrome.toast(crate::chrome::ToastKind::Info, text.into(), details.map(str::to_string), cx);
    }

    pub fn probe_error_dialog(&mut self, message: &str, cx: &mut Context<Self>) {
        self.chrome.dialog = Some(crate::chrome::Dialog::Error { message: message.into() });
        cx.notify();
    }

    /// Screenshot helper (P2-M1).
    pub fn demo_p2(&mut self, mode: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.roster_on_focus(true, cx);
        self.roster.attention.done.retain(|sid, _| self.sessions.iter().any(|m| m.id == *sid && m.name == TEAM_DONE_TASK));
        if let Some(sid) = self.sessions.iter().find(|m| m.name == TEAM_AGENT && m.agent_id.is_some()).map(|m| m.id.clone()) {
            self.named = true;
            self.select(sid, window, cx);
        }
        if mode == "hidden" {
            self.roster.prefs.roster_visible = false;
        }
        cx.notify();
    }

    pub fn probe_prefs_file(&self) -> String {
        self._sandbox.as_ref().and_then(|sb| std::fs::read_to_string(sb.root.join("agent-studio.view-prefs.json")).ok()).unwrap_or_default()
    }

    pub fn probe_characters_file(&self) -> String {
        self._sandbox.as_ref().and_then(|sb| std::fs::read_to_string(sb.root.join("agent-studio.characters.json")).ok()).unwrap_or_default()
    }

    pub fn probe_bookmarks_file(&self) -> String {
        self.bookmarks_path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default()
    }

    pub fn probe_composer_event(&mut self, ev: ComposerEvent, cx: &mut Context<Self>) {
        self.composer_event(&ev, cx);
    }
}
