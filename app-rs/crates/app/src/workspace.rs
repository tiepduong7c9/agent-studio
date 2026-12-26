//! The window: sessions list (left), chat thread + composer (right).
//! Engine calls are blocking (engine_client is std-only), so they run on
//! GPUI's background executor; engine events arrive on the client's reader
//! thread and are forwarded through an unbounded channel to a foreground task.
//! Each event goes through the incremental thread model; only the resulting
//! `Delta` is handed to the thread view.

use crate::input::{Submitted, TextInput};
use crate::thread_view::{FileIndex, ThreadEvent, ThreadView};
use crate::Startup;
use engine_client::sandbox::Sandbox;
use engine_client::{Client, SessionMeta, SessionThread, Snapshot, Subscription};
use futures::channel::mpsc::{unbounded, UnboundedSender};
use futures::StreamExt;
use gpui::{div, prelude::*, px, rgb, ClickEvent, Context, Entity, FontWeight, Hsla, SharedString, Window};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;
use studio_core::thread::Delta;
use ui::theme::*;

pub enum Msg {
    Sessions(Vec<SessionMeta>),
    Event(String, Value),
    Snapshot(String, Option<Snapshot>),
    Files(String, FileIndex),
    Error(String),
    Disconnected,
    Select(String),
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
    composer: Entity<TextInput>,
    status: Option<String>,
    select_first: bool,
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

        cx.spawn(async move |this, cx| {
            while let Some(msg) = rx.next().await {
                if this.update(cx, |this, cx| this.handle(msg, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        let composer = cx.new(|cx| TextInput::new("Message Claude…  (Enter to send)", cx));
        cx.subscribe(&composer, |this, _, ev: &Submitted, cx| this.send_prompt(ev.0.clone(), cx)).detach();
        window.focus(&composer.read(cx).focus_handle_clone(), cx);

        let thread_view = cx.new(ThreadView::new);
        cx.subscribe(&thread_view, |this, _, ev: &ThreadEvent, cx| match ev {
            ThreadEvent::Answer { request_id, option } => this.answer(request_id.clone(), option.clone(), cx),
            // The editor comes in Phase 4; until then a file link only logs (route stub).
            ThreadEvent::OpenFile(f) => eprintln!("[open-file] {} ({})", f.rel, f.abs),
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
        }
    }

    fn push_delta(&mut self, d: Delta, cx: &mut Context<Self>) {
        let working = self.thread.is_working();
        let items = self.thread.thread_items();
        self.thread_view.update(cx, |tv, cx| {
            tv.apply(items, &d, cx);
            tv.set_working(working, cx);
        });
    }

    fn handle(&mut self, msg: Msg, cx: &mut Context<Self>) {
        if std::env::var_os("AGENT_STUDIO_DEBUG").is_some() {
            match &msg {
                Msg::Sessions(l) => eprintln!("[ui] sessions: {}", l.len()),
                Msg::Event(s, e) => eprintln!("[ui] event {s}: {}", e["type"]),
                Msg::Snapshot(s, snap) => eprintln!("[ui] snapshot {s}: {:?} events", snap.as_ref().map(|x| x.events.len())),
                Msg::Files(s, f) => eprintln!("[ui] files {s}: {} under {}", f.files.len(), f.root),
                Msg::Error(e) => eprintln!("[ui] error: {e}"),
                Msg::Disconnected => eprintln!("[ui] disconnected"),
                Msg::Select(s) => eprintln!("[ui] select {s}"),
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
                if self.select_first && self.selected.is_none() {
                    if let Some(first) = self.sessions.first().map(|m| m.id.clone()) {
                        self.select_first = false;
                        self.select(first, cx);
                    }
                }
            }
            Msg::Event(sid, ev) => {
                if self.selected.as_deref() == Some(sid.as_str()) {
                    match self.thread.apply_event(ev) {
                        Some(d) => self.push_delta(d, cx),
                        None => {
                            let working = self.thread.is_working();
                            self.thread_view.update(cx, |tv, cx| tv.set_working(working, cx));
                        }
                    }
                }
            }
            Msg::Snapshot(sid, snap) => {
                if self.selected.as_deref() == Some(sid.as_str()) {
                    match snap {
                        Some(s) => {
                            let d = self.thread.apply_snapshot(s);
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
            Msg::Error(e) => self.status = Some(e),
            Msg::Disconnected => self.status = Some("Disconnected from the engine (no auto-reconnect yet)".into()),
            Msg::Select(sid) => self.select(sid, cx),
        }
        cx.notify();
    }

    fn select(&mut self, sid: String, cx: &mut Context<Self>) {
        if self.selected.as_deref() == Some(sid.as_str()) {
            return;
        }
        // Attach protocol: subscribe, then snapshot; the thread buffers live events until it lands.
        self.session_sub = None;
        self.thread = SessionThread::new();
        let cwd = self.sessions.iter().find(|m| m.id == sid).map(|m| m.cwd.clone());
        self.thread_view.update(cx, |tv, cx| {
            tv.clear(cx);
            tv.set_cwd(cwd.clone());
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
                Ok(s) => Msg::Snapshot(s3, s),
                Err(e) => Msg::Error(e.message),
            };
            let _ = t.unbounded_send(m);
        });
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

    fn send_prompt(&mut self, text: String, cx: &mut Context<Self>) {
        let Some(sid) = self.selected.clone() else { return };
        self.thread_view.update(cx, |tv, cx| tv.stick_to_bottom(cx));
        let (c, t) = (self.client.clone(), self.tx.clone());
        bg_spawn(cx, move || {
            if let Err(e) = c.prompt_text(&sid, &text) {
                let _ = t.unbounded_send(Msg::Error(e.message));
            }
        });
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.selected.clone() else { return };
        let c = self.client.clone();
        bg_spawn(cx, move || {
            let _ = c.cancel(&sid);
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
    pub fn demo_select(&mut self, cx: &mut Context<Self>) {
        self.thread_view.update(cx, |tv, cx| tv.select_across_last_reply(cx));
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
            .child(
                div().id("sessions-scroll").flex_1().overflow_y_scroll().children(self.sessions.iter().map(|m| {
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
                            div()
                                .flex()
                                .flex_col()
                                .overflow_hidden()
                                .child(div().truncate().child(m.name.clone()))
                                .child(div().truncate().text_size(px(11.)).text_color(rgb(DIM)).child(format!(
                                    "{folder} · {}",
                                    m.claude_status.as_deref().unwrap_or(&m.status)
                                ))),
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select(sid.clone(), cx)))
                })),
            )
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

fn seed_demo(c: &Client, cwd: &Path) -> Option<String> {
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
        let working = self.thread.is_working();
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .px_5()
            .py_2()
            .border_b_1()
            .border_color(rgb(SURFACE))
            .child(match &meta {
                Some(m) => div()
                    .flex()
                    .flex_col()
                    .child(div().font_weight(FontWeight::BOLD).child(m.name.clone()))
                    .child(div().text_size(px(11.)).text_color(rgb(DIM)).child(format!(
                        "{} · {}",
                        m.cwd,
                        self.thread.claude_status.as_deref().unwrap_or(&m.status)
                    ))),
                None => div().text_color(rgb(DIM)).child("Select a session"),
            })
            .when(working, |d| d.child(button("stop", "■ Stop", RED).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.stop(cx)))));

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

        let composer = div()
            .flex()
            .items_center()
            .gap_2()
            .m_3()
            .px_3()
            .py_2()
            .rounded_lg()
            .bg(rgb(SURFACE))
            .child(div().flex_1().child(self.composer.clone()))
            .child(if working {
                button("stop2", "Stop", RED).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.stop(cx)))
            } else {
                button("send", "Send", ACCENT).on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    let text = this.composer.read(cx).text().to_string();
                    if !text.trim().is_empty() {
                        this.composer.update(cx, |c, cx| c.clear(window, cx));
                        this.send_prompt(text, cx);
                    }
                }))
            });

        div()
            .flex()
            .size_full()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .text_size(px(13.5))
            .child(self.render_sessions(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(header)
                    .when_some(self.status.clone(), |d, s| d.child(div().px_5().py_1().bg(rgb(0x45273a)).text_color(rgb(RED)).child(s)))
                    .child(thread)
                    .when(self.selected.is_some(), |d| d.child(composer)),
            )
    }
}
