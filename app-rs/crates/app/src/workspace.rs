//! The window: sessions list (left), chat thread + composer (right).
//! Engine calls are blocking (engine_client is std-only), so they run on
//! GPUI's background executor; engine events arrive on the client's reader
//! thread and are forwarded through an unbounded channel to a foreground task.
//! Each event goes through the incremental thread model; only the resulting
//! `Delta` is handed to the thread view.

use crate::composer::{Composer, ComposerEvent};
use crate::thread_view::{FileIndex, ThreadEvent, ThreadView};
use crate::Startup;
use engine_client::api::{Conversation, SkillRef};
use engine_client::sandbox::Sandbox;
use engine_client::{Client, SessionMeta, SessionThread, Snapshot, Subscription};
use futures::channel::mpsc::{unbounded, UnboundedSender};
use futures::StreamExt;
use gpui::{div, prelude::*, px, rgb, ClickEvent, Context, Entity, FontWeight, Hsla, SharedString, Window};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;
use studio_core::thread::{Delta, ThreadItem};
use ui::theme::*;

pub enum Msg {
    Sessions(Vec<SessionMeta>),
    Event(String, Value),
    Snapshot(String, Option<Box<Snapshot>>),
    Files(String, FileIndex),
    /// MEDIA-003: an agent session's extra image folders.
    AgentRoots(String, Vec<String>),
    Error(String),
    Disconnected,
    Select(String),
    Skills(String, Vec<SkillRef>),
    Conversations(String, Vec<Conversation>),
}

pub struct Workspace {
    client: Client,
    engine_id: String,
    _sandbox: Option<Sandbox>,
    tx: UnboundedSender<Msg>,
    _sessions_sub: Subscription,
    sessions: Vec<SessionMeta>,
    selected: Option<String>,
    session_sub: Option<Subscription>,
    thread: SessionThread,
    thread_view: Entity<ThreadView>,
    composer: Entity<Composer>,
    status: Option<String>,
    select_first: bool,
    /// AGENT_STUDIO_SESSION=<name>: open the session with this name once it is listed (screenshots).
    select_name: Option<String>,
    named: bool,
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

fn bg_spawn(cx: &mut Context<Workspace>, f: impl FnOnce() + Send + 'static) {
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

        let t = tx.clone();
        let sessions_sub = client.on_did_change_sessions(move |l| {
            let _ = t.unbounded_send(Msg::Sessions(l));
        });
        let t = tx.clone();
        client.on_close(move || {
            let _ = t.unbounded_send(Msg::Disconnected);
        });
        {
            let (c, t) = (client.clone(), tx.clone());
            let demo = s.demo;
            let cwd = s.sandbox.as_ref().map(|sb| sb.root.join("proj"));
            bg_spawn(cx, move || {
                if demo {
                    if let Some(cwd) = cwd {
                        if let Some(sid) = seed_demo(&c, &cwd) {
                            let _ = t.unbounded_send(Msg::Select(sid));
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
                if this.update_in(cx, |this, window, cx| this.handle(msg, window, cx)).is_err() {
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
        })
        .detach();

        // A sandbox (and its daemon) is removed when the app quits.
        cx.on_app_quit(|this, _| {
            drop(this._sandbox.take());
            async {}
        })
        .detach();

        Workspace {
            client,
            engine_id: s.engine_id,
            _sandbox: s.sandbox,
            tx,
            _sessions_sub: sessions_sub,
            sessions: Vec::new(),
            selected: None,
            session_sub: None,
            thread: SessionThread::new(),
            thread_view,
            composer,
            status: None,
            select_first: s.select_first,
            select_name: std::env::var("AGENT_STUDIO_SESSION").ok(),
            named: std::env::var_os("AGENT_STUDIO_SESSION").is_some(),
        }
    }

    fn push_delta(&mut self, d: Delta, cx: &mut Context<Self>) {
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
    }

    /// Working/waiting, context meter, advertised commands, conversation id.
    fn sync_composer(&mut self, cx: &mut Context<Self>) {
        let t = &self.thread;
        let status = t.claude_status.as_deref();
        let (working, waiting) = (status == Some("working"), status == Some("waiting"));
        let pct = t.usage.and_then(|u| u.percent());
        let (commands, conv) = (t.commands.clone(), t.acp_session_id.clone());
        self.composer.update(cx, |c, cx| c.set_state(working, waiting, pct, &commands, conv, cx));
    }

    fn composer_event(&mut self, ev: &ComposerEvent, cx: &mut Context<Self>) {
        let Some(sid) = self.selected.clone() else { return };
        let (c, t) = (self.client.clone(), self.tx.clone());
        match ev {
            ComposerEvent::Prompt(blocks) => {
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
            ComposerEvent::Resume(id) => {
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

    fn handle(&mut self, msg: Msg, window: &mut Window, cx: &mut Context<Self>) {
        if std::env::var_os("AGENT_STUDIO_DEBUG").is_some() {
            match &msg {
                Msg::Sessions(l) => eprintln!("[ui] sessions: {}", l.len()),
                Msg::Event(s, e) => eprintln!("[ui] event {s}: {}", e["type"]),
                Msg::Snapshot(s, snap) => eprintln!("[ui] snapshot {s}: {:?} events", snap.as_ref().map(|x| x.events.len())),
                Msg::Files(s, f) => eprintln!("[ui] files {s}: {} under {}", f.files.len(), f.root),
                Msg::AgentRoots(s, r) => eprintln!("[ui] agent roots {s}: {r:?}"),
                Msg::Error(e) => eprintln!("[ui] error: {e}"),
                Msg::Disconnected => eprintln!("[ui] disconnected"),
                Msg::Select(s) => eprintln!("[ui] select {s}"),
                Msg::Skills(s, l) => eprintln!("[ui] skills {s}: {}", l.len()),
                Msg::Conversations(s, l) => eprintln!("[ui] conversations {s}: {}", l.len()),
            }
        }
        match msg {
            Msg::Sessions(mut list) => {
                list.sort_by(|a, b| {
                    let ka = a.last_attached_at.as_deref().unwrap_or(&a.created_at);
                    let kb = b.last_attached_at.as_deref().unwrap_or(&b.created_at);
                    kb.cmp(ka)
                });
                self.sessions = list;
                let live: HashSet<String> = self.sessions.iter().map(|m| m.id.clone()).collect();
                self.composer.update(cx, |c, _| c.prune_drafts(&live));
                if self.select_first && self.selected.is_none() {
                    if let Some(first) = self.sessions.first().map(|m| m.id.clone()) {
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
            }
            Msg::Event(sid, ev) => {
                if self.selected.as_deref() == Some(sid.as_str()) {
                    match self.thread.apply_event(ev) {
                        Some(d) => self.push_delta(d, cx),
                        None => {
                            let working = self.thread.claude_status.as_deref() == Some("working");
                            self.thread_view.update(cx, |tv, cx| tv.set_working(working, cx));
                            self.sync_composer(cx);
                        }
                    }
                }
            }
            Msg::Snapshot(sid, snap) => {
                if self.selected.as_deref() == Some(sid.as_str()) {
                    match snap {
                        Some(s) => {
                            let d = self.thread.apply_snapshot(*s);
                            self.push_delta(d, cx);
                        }
                        None => self.status = Some("Session not found".into()),
                    }
                    self.thread_view.update(cx, |tv, cx| tv.stick_to_bottom(cx));
                }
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
            Msg::Disconnected => self.status = Some("Disconnected from the engine (no auto-reconnect yet)".into()),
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

    fn select(&mut self, sid: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.as_deref() == Some(sid.as_str()) {
            return;
        }
        // COMP-005: keep the old session's draft, show this one's; focus the box.
        self.composer.update(cx, |c, cx| c.set_session(Some(sid.clone()), window, cx));
        // Attach protocol: subscribe, then snapshot; the thread buffers live events until it lands.
        self.session_sub = None;
        self.thread = SessionThread::new();
        let cwd = self.sessions.iter().find(|m| m.id == sid).map(|m| m.cwd.clone());
        self.thread_view.update(cx, |tv, cx| {
            tv.clear(cx);
            tv.set_cwd(cwd.clone(), cx);
        });
        let t = self.tx.clone();
        let s2 = sid.clone();
        self.session_sub = Some(self.client.on_session_event(&sid, move |ev| {
            let _ = t.unbounded_send(Msg::Event(s2.clone(), ev));
        }));
        self.selected = Some(sid.clone());
        let (c, t) = (self.client.clone(), self.tx.clone());
        let s3 = sid.clone();
        bg_spawn(cx, move || {
            let m = match c.snapshot(&s3) {
                Ok(s) => Msg::Snapshot(s3, s.map(Box::new)),
                Err(e) => Msg::Error(e.message),
            };
            let _ = t.unbounded_send(m);
        });
        // MEDIA-003: an agent's session also shows images from the agent's home
        // and allowed folders (those not under the session folder).
        if let Some(agent) = self.sessions.iter().find(|m| m.id == sid).and_then(|m| m.agent_id.clone()) {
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
                let _ = t.unbounded_send(Msg::Files(sid, FileIndex { root: cwd, files }));
            });
        }
        cx.notify();
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.selected.clone() else { return };
        let c = self.client.clone();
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
        let (c, t) = (self.client.clone(), self.tx.clone());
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
        let c = self.client.clone();
        bg_spawn(cx, move || {
            let _ = c.permission_response(&sid, &request_id, option.as_deref());
        });
    }

    fn new_session(&mut self, cx: &mut Context<Self>) {
        let cwd = self.selected_meta().map(|m| m.cwd.clone()).unwrap_or_else(|| "~".into());
        let (c, t) = (self.client.clone(), self.tx.clone());
        bg_spawn(cx, move || {
            if let Err(e) = c.create_session(&cwd, None) {
                let _ = t.unbounded_send(Msg::Error(e.message));
            }
        });
        self.select_first = true;
        self.selected = None;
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
            .and_then(|sid| self.client.list_conversations(sid).ok())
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

    // ── rendering ─────────────────────────────────────────────────────────────

    fn render_sessions(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("sessions")
            .flex()
            .flex_col()
            .w(px(260.))
            .h_full()
            .flex_none()
            .bg(rgb(PANEL))
            .border_r_1()
            .border_color(rgb(SURFACE))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .px_3()
                    .py_2()
                    .child(div().text_color(rgb(DIM)).text_size(px(11.)).child("SESSIONS"))
                    .child(button("new", "+ New", ACCENT).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.new_session(cx)))),
            )
            .child(div().id("sessions-scroll").flex_1().overflow_y_scroll().children(self.sessions.iter().map(|m| {
                let sid = m.id.clone();
                let selected = self.selected.as_ref() == Some(&m.id);
                let dot = match (m.status.as_str(), m.claude_status.as_deref()) {
                    (_, Some("waiting")) => ORANGE,
                    (_, Some("working")) => ACCENT,
                    ("running", _) => GREEN,
                    _ => FAINT,
                };
                let folder = m.cwd.rsplit('/').next().unwrap_or(&m.cwd).to_string();
                div()
                    .id(SharedString::from(format!("s-{}", m.id)))
                    .flex()
                    .gap_2()
                    .items_center()
                    .px_3()
                    .py_2()
                    .cursor_pointer()
                    .when(selected, |d| d.bg(rgb(SURFACE)))
                    .hover(|d| d.bg(rgb(0x262637)))
                    .child(div().size(px(8.)).rounded_full().bg(rgb(dot)).flex_none())
                    .child(
                        div().flex().flex_col().overflow_hidden().child(div().truncate().child(m.name.clone())).child(
                            div()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(rgb(DIM))
                                .child(format!("{folder} · {}", m.claude_status.as_deref().unwrap_or(&m.status))),
                        ),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.select(sid.clone(), window, cx)))
            })))
            .child(div().px_3().py_2().text_size(px(10.)).text_color(rgb(FAINT)).child(format!("engine {}", self.engine_id)))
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
        .hover(|d| d.bg(rgb(SURFACE)))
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

impl Render for Workspace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let meta = self.selected_meta().cloned();
        let header =
            div().flex().items_center().justify_between().px_5().py_2().border_b_1().border_color(rgb(SURFACE)).child(match &meta {
                Some(m) => div().flex().flex_col().child(div().font_weight(FontWeight::BOLD).child(m.name.clone())).child(
                    div().text_size(px(11.)).text_color(rgb(DIM)).child(format!(
                        "{} · {}",
                        m.cwd,
                        self.thread.claude_status.as_deref().unwrap_or(&m.status)
                    )),
                ),
                None => div().text_color(rgb(DIM)).child("Select a session"),
            });

        let thread = if self.selected.is_none() {
            div().flex_1().into_any_element()
        } else if !self.thread.has_snapshot || (self.thread.loading && self.thread.thread_items().is_empty()) {
            div().flex_1().p_5().text_color(rgb(DIM)).child("Loading…").into_any_element()
        } else if self.thread.thread_items().is_empty() {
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
                        .text_color(rgb(DIM))
                        .child("Edits, commands, and explanations. Tool calls and permission requests appear inline."),
                )
                .into_any_element()
        } else {
            div().flex().flex_col().flex_1().min_h_0().child(self.thread_view.clone()).into_any_element()
        };

        div().flex().size_full().bg(rgb(BG)).text_color(rgb(TEXT)).text_size(px(13.5)).child(self.render_sessions(cx)).child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(header)
                .when_some(self.status.clone(), |d, s| d.child(div().px_5().py_1().bg(rgb(0x45273a)).text_color(rgb(RED)).child(s)))
                .child(thread)
                .when(self.selected.is_some(), |d| d.child(self.composer.clone())),
        )
    }
}
