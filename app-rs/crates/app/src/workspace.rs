//! The window: sessions list (left), chat thread + composer (right).
//! Engine calls are blocking (engine_client is std-only), so they run on
//! GPUI's background executor; engine events arrive on the client's reader
//! thread and are forwarded through an unbounded channel to a foreground task.

use crate::input::{Submitted, TextInput};
use crate::markdown::{self, Block};
use crate::Startup;
use engine_client::sandbox::Sandbox;
use engine_client::{Client, SessionMeta, SessionThread, Snapshot, Subscription, ThreadItem};
use futures::channel::mpsc::{unbounded, UnboundedSender};
use futures::StreamExt;
use gpui::{
    div, list, prelude::*, px, rgb, AnyElement, ClickEvent, Context, Entity, FollowMode, FontWeight, Hsla, ListAlignment,
    ListState, SharedString, Window,
};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::rc::Rc;

const BG: u32 = 0x1e1e2e;
const PANEL: u32 = 0x181825;
const SURFACE: u32 = 0x313244;
const TEXT: u32 = 0xcdd6f4;
const DIM: u32 = 0x9399b2;
const ACCENT: u32 = 0x89b4fa;

pub enum Msg {
    Sessions(Vec<SessionMeta>),
    Event(String, Value),
    Snapshot(String, Option<Snapshot>),
    Error(String),
    Disconnected,
    Select(String),
}

struct Row {
    item: ThreadItem,
    md: Option<Rc<Vec<Block>>>,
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
    rows: Vec<Row>,
    list_state: ListState,
    expanded: HashSet<String>,
    composer: Entity<TextInput>,
    status: Option<String>,
    select_first: bool,
}

fn bg_spawn(cx: &mut Context<Workspace>, f: impl FnOnce() + Send + 'static) {
    cx.background_executor().spawn(async move { f() }).detach();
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
                        if let Some(sid) = seed_demo(&c, &cwd) { let _ = t.unbounded_send(Msg::Select(sid)); }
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

        // A sandbox (and its daemon) is removed when the app quits.
        cx.on_app_quit(|this, _| {
            drop(this._sandbox.take());
            async {}
        })
        .detach();

        let list_state = ListState::new(0, ListAlignment::Top, px(800.));
        list_state.set_follow_mode(FollowMode::Tail);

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
            rows: Vec::new(),
            list_state,
            expanded: HashSet::new(),
            composer,
            status: None,
            select_first: s.select_first,
        }
    }

    fn handle(&mut self, msg: Msg, cx: &mut Context<Self>) {
        if std::env::var_os("AGENT_STUDIO_DEBUG").is_some() {
            match &msg {
                Msg::Sessions(l) => eprintln!("[ui] sessions: {}", l.len()),
                Msg::Event(s, e) => eprintln!("[ui] event {s}: {}", e["type"]),
                Msg::Snapshot(s, snap) => eprintln!("[ui] snapshot {s}: {:?} events", snap.as_ref().map(|x| x.events.len())),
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
                if self.selected.as_deref() == Some(sid.as_str()) && self.thread.apply_live(ev) {
                    self.refresh_rows();
                }
            }
            Msg::Snapshot(sid, snap) => {
                if self.selected.as_deref() == Some(sid.as_str()) {
                    match snap {
                        Some(s) => drop(self.thread.apply_snapshot(s)),
                        None => self.status = Some("Session not found".into()),
                    }
                    self.refresh_rows();
                    self.list_state.scroll_to_end();
                }
            }
            Msg::Error(e) => self.status = Some(e),
            Msg::Disconnected => self.status = Some("Disconnected from the engine (no auto-reconnect in the spike)".into()),
            Msg::Select(sid) => self.select(sid, cx),
        }
        cx.notify();
    }

    /// Rebuild thread items; splice only the changed tail into the list.
    fn refresh_rows(&mut self) {
        let items = self.thread.items();
        let mut first = 0;
        while first < self.rows.len() && first < items.len() && self.rows[first].item == items[first] {
            first += 1;
        }
        let old_len = self.rows.len();
        self.rows.truncate(first);
        for item in items.into_iter().skip(first) {
            let md = match &item {
                ThreadItem::Assistant { text, .. } => Some(Rc::new(markdown::parse(text))),
                _ => None,
            };
            self.rows.push(Row { item, md });
        }
        self.list_state.splice(first..old_len, self.rows.len() - first);
    }

    fn select(&mut self, sid: String, cx: &mut Context<Self>) {
        if self.selected.as_deref() == Some(sid.as_str()) {
            return;
        }
        // Attach protocol: subscribe, then snapshot; the thread buffers live events until it lands.
        self.session_sub = None;
        self.thread = SessionThread::new();
        self.refresh_rows();
        self.expanded.clear();
        let t = self.tx.clone();
        let s2 = sid.clone();
        self.session_sub = Some(self.client.on_session_event(&sid, move |ev| {
            let _ = t.unbounded_send(Msg::Event(s2.clone(), ev));
        }));
        self.selected = Some(sid.clone());
        let (c, t) = (self.client.clone(), self.tx.clone());
        bg_spawn(cx, move || {
            let m = match c.snapshot(&sid) {
                Ok(s) => Msg::Snapshot(sid, s),
                Err(e) => Msg::Error(e.message),
            };
            let _ = t.unbounded_send(m);
        });
        cx.notify();
    }

    fn send_prompt(&mut self, text: String, cx: &mut Context<Self>) {
        let Some(sid) = self.selected.clone() else { return };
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
        let _ = self.thread.resolve_permission(&request_id, option.as_deref());
        self.refresh_rows();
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
                        (_, Some("waiting")) => 0xfab387,
                        (_, Some("working")) => ACCENT,
                        ("running", _) => 0xa6e3a1,
                        _ => 0x585b70,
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
            .child(div().px_3().py_2().text_size(px(10.)).text_color(rgb(0x585b70)).child(format!("engine {}", self.engine_id)))
    }

    fn render_row(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(row) = self.rows.get(ix) else { return div().into_any_element() };
        let body: AnyElement = match &row.item {
            ThreadItem::User { text, .. } => div()
                .bg(rgb(SURFACE))
                .rounded_lg()
                .px_3()
                .py_2()
                .child(div().text_size(px(11.)).text_color(rgb(DIM)).child("You"))
                .child(text.clone())
                .into_any_element(),
            ThreadItem::Assistant { .. } => markdown::render(row.md.as_deref().map(Vec::as_slice).unwrap_or(&[])),
            ThreadItem::Thought { text, .. } => div()
                .italic()
                .text_color(rgb(DIM))
                .child(format!("Thinking: {}", text.lines().next().unwrap_or("")))
                .into_any_element(),
            ThreadItem::Tool { id, title, status, content, .. } => {
                let open = self.expanded.contains(id);
                let key = id.clone();
                let color = match status.as_str() {
                    "completed" => 0xa6e3a1,
                    "failed" => 0xf38ba8,
                    "cancelled" => 0x585b70,
                    _ => ACCENT,
                };
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id(SharedString::from(format!("tool-{id}")))
                            .flex()
                            .gap_2()
                            .cursor_pointer()
                            .text_color(rgb(DIM))
                            .child(if open { "▾" } else { "▸" })
                            .child(div().text_color(rgb(TEXT)).child(title.clone()))
                            .child(div().text_color(rgb(color)).child(status.clone()))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                if !this.expanded.remove(&key) {
                                    this.expanded.insert(key.clone());
                                }
                                this.list_state.remeasure();
                                cx.notify();
                            })),
                    )
                    .when(open, |d| {
                        d.child(
                            div()
                                .mt_1()
                                .p_2()
                                .bg(rgb(PANEL))
                                .rounded_md()
                                .font_family(markdown::MONO)
                                .text_size(px(12.))
                                .child(tool_text(content)),
                        )
                    })
                    .into_any_element()
            }
            ThreadItem::Plan { entries, .. } => div()
                .flex()
                .flex_col()
                .child(div().text_color(rgb(DIM)).child("Plan"))
                .children(entries.iter().map(|e| {
                    let mark = match e["status"].as_str() {
                        Some("completed") => "☑",
                        Some("in_progress") => "◐",
                        _ => "☐",
                    };
                    format!("{mark} {}", e["content"].as_str().unwrap_or(""))
                }))
                .into_any_element(),
            ThreadItem::Permission { request_id, request, resolved, .. } => {
                let title = request["toolCall"]["title"].as_str().unwrap_or("A tool").to_string();
                let mut card = div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(rgb(0xfab387))
                    .child(div().font_weight(FontWeight::BOLD).child(format!("Permission: {title}")));
                match resolved {
                    Some(r) => {
                        let label = if r == "__cancelled__" { "Cancelled".to_string() } else { format!("Answered: {r}") };
                        card = card.child(div().text_color(rgb(DIM)).child(label));
                    }
                    None => {
                        let opts = request["options"].as_array().cloned().unwrap_or_default();
                        let mut bar = div().flex().gap_2();
                        for o in opts {
                            let oid = o["optionId"].as_str().unwrap_or("").to_string();
                            let name = o["name"].as_str().unwrap_or(&oid).to_string();
                            let color = if o["kind"].as_str().is_some_and(|k| k.starts_with("allow")) { 0xa6e3a1 } else { 0xf38ba8 };
                            let rid = request_id.clone();
                            bar = bar.child(
                                button(SharedString::from(format!("{request_id}-{oid}")), name, color)
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.answer(rid.clone(), Some(oid.clone()), cx))),
                            );
                        }
                        card = card.child(bar);
                    }
                }
                card.into_any_element()
            }
            ThreadItem::Elicitation { request, .. } => div()
                .text_color(rgb(DIM))
                .child(format!("Form: {} (forms not supported in the spike)", request["message"].as_str().unwrap_or("")))
                .into_any_element(),
            ThreadItem::Notice { text, .. } => div().text_size(px(11.)).text_color(rgb(DIM)).child(text.clone()).into_any_element(),
            ThreadItem::Interrupted { .. } => div().text_size(px(11.)).text_color(rgb(DIM)).child("— Interrupted —").into_any_element(),
            ThreadItem::Error { message, .. } => div().text_color(rgb(0xf38ba8)).child(format!("Error: {message}")).into_any_element(),
        };
        div().w_full().px_5().py_2().child(body).into_any_element()
    }
}

fn tool_text(content: &[Value]) -> String {
    let mut s = String::new();
    for c in content {
        match c["type"].as_str() {
            Some("content") => s.push_str(c["content"]["text"].as_str().unwrap_or("")),
            Some("diff") => s.push_str(&format!("diff {}\n- {}\n+ {}", c["path"].as_str().unwrap_or(""), c["oldText"].as_str().unwrap_or(""), c["newText"].as_str().unwrap_or(""))),
            _ => s.push_str(&c.to_string()),
        }
        s.push('\n');
    }
    if s.len() > 4000 {
        let mut cut = 4000;
        while !s.is_char_boundary(cut) {
            cut -= 1;
        }
        s.truncate(cut);
        s.push_str("\n…");
    }
    if s.trim().is_empty() {
        "(no output)".into()
    } else {
        s.trim_end().to_string()
    }
}

fn button(id: impl Into<SharedString>, label: impl Into<SharedString>, color: u32) -> gpui::Stateful<gpui::Div> {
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

fn seed_demo(c: &Client, cwd: &std::path::Path) -> Option<String> {
    let _ = std::fs::create_dir_all(cwd);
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
    if let Ok(m) = c.create_session(cwd, Some("GPUI spike demo")) {
        wait_ready(&m.id);
        let md = "Here is **bold**, *italic* and `inline code`.\n\n## A heading\n\n- first item\n- second item with `code`\n  1. nested ordered\n\n```rust\nfn main() {\n    println!(\"hello from a code block\");\n}\n```\n\n> a quote";
        let _ = c.prompt(&m.id, json!([{ "type": "text", "text": md }]));
        idle(&m.id);
        let _ = c.prompt_text(&m.id, "permission");
        return Some(m.id);
    }
    None
}

impl Render for Workspace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::env::var_os("AGENT_STUDIO_DEBUG").is_some() {
            eprintln!("[ui] render: {} sessions, {} rows", self.sessions.len(), self.rows.len());
        }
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
            .when(working, |d| d.child(button("stop", "■ Stop", 0xf38ba8).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.stop(cx)))));

        let thread = if self.selected.is_none() {
            div().flex_1().into_any_element()
        } else if !self.thread.has_snapshot || (self.thread.loading && self.rows.is_empty()) {
            div().flex_1().p_5().text_color(rgb(DIM)).child("Loading…").into_any_element()
        } else {
            list(self.list_state.clone(), cx.processor(|this, ix: usize, _window, cx| this.render_row(ix, cx)))
                .flex_1()
                .into_any_element()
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
                button("stop2", "Stop", 0xf38ba8).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.stop(cx)))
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
                    .h_full()
                    .child(header)
                    .when_some(self.status.clone(), |d, s| d.child(div().px_5().py_1().bg(rgb(0x45273a)).text_color(rgb(0xf38ba8)).child(s)))
                    .child(thread)
                    .when(self.selected.is_some(), |d| d.child(composer)),
            )
    }
}
