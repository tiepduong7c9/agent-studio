//! P2-M7: session links (LINK-001…005: the title-bar button, the Links
//! dialog, the row's target menu, the repo link), ticket patterns and PR /
//! ticket capture badges (TAG-005 / TAG-006: the capture store, capturing
//! from the open thread, the pill's badges, the Ticket Patterns dialog) and
//! per-session git info (GIT-011 / GIT-012: the board card's worktree chip,
//! the remote URL). The logic is `studio_core::{links, git_info}`, git runs
//! through `host::git`; this file keeps the state and draws it.
//!
//! In the sandbox nothing is opened: every "open" is recorded in
//! `LinksCtl::opened` (the probe reads it).

use crate::agents::{field_box, help, input, modal_shell, primary};
use crate::workspace::{button, Workspace};
use gpui::{
    div, prelude::*, px, rgb, AnyElement, ClipboardItem, Context, Entity, EventEmitter, FocusHandle, FontWeight, MouseButton, Pixels,
    Point, SharedString, Subscription, Window,
};
use gpui_component::input::{Escape, InputEvent, TextareaState};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;
use studio_core::board::Capture;
use studio_core::git_info::{git_info_key, worktree_chip, GitWorktreeInfo, WorktreeChip, REFRESH_MS};
use studio_core::links::{
    captures_of, extract_links, links_view, new_pattern_id, pattern_hint, pill_badges, repo_web_url, target_menu, BrowserChoice,
    CapturePattern, CaptureStore, LinksView, PatternPatch, PillBadges, SessionLink, PILL_BADGES,
};
use ui::assets::icon;
use ui::menu::{MenuEvent, MenuItem, OpenMenu};
use ui::theme::*;

pub const CAPTURES_FILE: &str = "agent-studio.captures.json";

/// Scans are coalesced off the event path: one this long after a change
/// (a replay of thousands of events costs one scan at its end) …
const SCAN_DELAY: Duration = Duration::from_millis(200);
/// … and at most this often while a turn streams.
const LIVE_SCAN: Duration = Duration::from_millis(1000);

#[derive(Default)]
pub struct LinksCtl {
    /// TAG-005 / TAG-006: patterns and captures per session (`agent-studio.captures.json`).
    pub store: CaptureStore,
    path: Option<PathBuf>,
    save_gen: u64,
    pattern_seq: u64,
    /// Bumped when the patterns change (the open thread is classified again).
    patterns_gen: u64,
    /// LINK-004: the open session's links, and what they were computed from
    /// (session, event count, patterns, working).
    pub links: Vec<SessionLink>,
    key: Option<(String, usize, u64, bool)>,
    scan_pending: bool,
    /// Probe: how many scans ran (the throttle while streaming).
    pub scans: u64,
    /// GIT-012 / LINK-005: `git remote` per local folder (None = none), fetched once.
    pub remotes: HashMap<String, Option<String>>,
    remote_pending: HashSet<String>,
    /// GIT-011: per `host cwd` (None = not a repo); refreshed every minute while the board is open.
    pub git: HashMap<String, Option<GitWorktreeInfo>>,
    git_running: bool,
    git_gen: u64,
    /// BROW-003: detected browsers (fetched on the first target menu).
    pub browsers: Option<Vec<BrowserChoice>>,
    /// LINK-002
    pub dialog: Option<(Entity<LinksDialog>, Subscription)>,
    /// TAG-005
    pub patterns: Option<(Entity<PatternsDialog>, Subscription)>,
    /// Every open request (how, url): `window` | `app` | `default` | a browser id.
    pub opened: Vec<(String, String)>,
    pub sandboxed: bool,
}

impl LinksCtl {
    pub fn load(data_dir: Option<&std::path::Path>, sandboxed: bool) -> LinksCtl {
        let path = data_dir.map(|d| d.join(CAPTURES_FILE));
        let store = path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| CaptureStore::from_json(&t)).unwrap_or_default();
        LinksCtl { store, path, sandboxed, ..Default::default() }
    }

    /// Re-read the file (after an Electron import wrote it).
    pub fn reload(&mut self) {
        if let Some(t) = self.path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()) {
            self.store = CaptureStore::from_json(&t);
            self.patterns_gen += 1;
        }
    }

    pub fn save_now(&mut self) {
        self.save_gen += 1;
        if let Some(p) = &self.path {
            crate::roster::write_atomic(p, &self.store.to_json());
        }
    }

    /// The captures per session, as the board and switcher take them.
    pub fn captures(&self) -> HashMap<String, Vec<Capture>> {
        self.store.captures_by_sid.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
    }
}

fn tip(text: String) -> impl Fn(&mut Window, &mut gpui::App) -> gpui::AnyView {
    move |_, cx| cx.new(|_| crate::chrome::Tip(text.clone().into())).into()
}

/// A PR / ticket badge (BOARD-005, WIN-005): green for PRs, accent for tickets.
pub fn badge_el(id: SharedString, label: &str, kind: &str) -> gpui::Stateful<gpui::Div> {
    let color = if kind == "pr" { GREEN() } else { ACCENT() };
    div()
        .id(id)
        .relative()
        .flex_none()
        .px(px(5.))
        .rounded_sm()
        .border_1()
        .border_color(rgb(mix(color, BG(), 0.35)))
        .font_family(ui::markdown_view::MONO)
        .text_size(px(10.5))
        .text_color(rgb(color))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(SURFACE())))
        .child(label.to_string())
}

/// The "+N" badge with the rest in its tooltip.
pub fn more_el(id: SharedString, text: &str, title: String) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .relative()
        .flex_none()
        .px(px(5.))
        .rounded_sm()
        .border_1()
        .border_color(rgb(SURFACE()))
        .font_family(ui::markdown_view::MONO)
        .text_size(px(10.5))
        .text_color(rgb(DIM()))
        .tooltip(tip(title))
        .child(text.to_string())
}

impl Workspace {
    // ── opening links ────────────────────────────────────────────────────────

    /// Open `url`: `window` (a new browser window, BROW-003), `app` (the
    /// in-app browser — the system browser until Phase 5, PLAN §4.1),
    /// `default` (the OS handler) or a detected browser's id. Recorded; in the
    /// sandbox nothing is launched.
    pub(crate) fn open_link(&mut self, how: &str, url: &str, cx: &mut Context<Self>) {
        self.links.opened.push((how.to_string(), url.to_string()));
        if std::env::var_os("AGENT_STUDIO_DEBUG").is_some() {
            eprintln!("[links] open ({how}) {url}");
        }
        if self.links.sandboxed || !host::opener::is_web_url(url) {
            return;
        }
        match how {
            "window" => match host::opener::open_in_new_window(url) {
                Ok(host::opener::NewWindow::Spawned(_)) => {}
                Ok(host::opener::NewWindow::Fallback) => cx.open_url(url),
                Err(e) => eprintln!("[links] {e}"),
            },
            "app" | "default" => cx.open_url(url),
            bin => {
                let detected: Vec<(String, String)> =
                    self.links.browsers.iter().flatten().map(|b| (b.id.clone(), b.name.clone())).collect();
                if let Err(e) = host::opener::open_in_browser(url, bin, &detected) {
                    eprintln!("[links] {e}");
                }
            }
        }
    }

    // ── capturing (TAG-006, LINK-004) ────────────────────────────────────────

    /// After the open thread changed: its links again (at most every second
    /// while a turn streams), and — when no turn runs (`useCaptureSync`) —
    /// its captures into the store. The repo link is fetched once per folder.
    pub(crate) fn links_sync(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.selected.clone() else { return };
        if self.links.key.as_ref().is_some_and(|k| k.0 != sid) {
            self.links.links.clear();
            self.links.key = None;
        }
        self.repo_ensure(&sid, cx);
        if self.links.scan_pending {
            return;
        }
        self.links.scan_pending = true;
        let working = self.thread.claude_status.as_deref() == Some("working");
        let delay = if working { LIVE_SCAN } else { SCAN_DELAY };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |this, cx| {
                this.links.scan_pending = false;
                this.links_scan(cx);
            });
        })
        .detach();
    }

    /// The scan itself (when the thread changed since the last one).
    fn links_scan(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.selected.clone() else { return };
        if self.thread.loading || !self.thread.has_snapshot {
            return;
        }
        let working = self.thread.claude_status.as_deref() == Some("working");
        let key = (sid.clone(), self.thread.events.len(), self.links.patterns_gen, working);
        if self.links.key.as_ref() == Some(&key) {
            return;
        }
        let t0 = std::time::Instant::now();
        self.links.links = extract_links(&self.thread.events);
        if std::env::var_os("AGENT_STUDIO_DEBUG").is_some() {
            eprintln!(
                "[links] scan {} events → {} links in {:.1} ms",
                self.thread.events.len(),
                self.links.links.len(),
                t0.elapsed().as_secs_f64() * 1e3
            );
        }
        self.links.scans += 1;
        self.links.key = Some(key);
        if !working {
            let caps = captures_of(&self.links.links, &self.links.store.patterns);
            if self.links.store.set_captures(&sid, caps) {
                self.save_captures_soon(cx);
            }
        }
        if let Some(d) = self.links.dialog.as_ref().map(|(d, _)| d.clone()) {
            let view = self.links_view_now();
            d.update(cx, |d, cx| d.set_view(view, cx));
        }
        cx.notify();
    }

    pub(crate) fn save_captures_soon(&mut self, cx: &mut Context<Self>) {
        self.links.save_gen += 1;
        let gen = self.links.save_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            let _ = this.update(cx, |this, _| {
                if this.links.save_gen == gen {
                    this.links.save_now();
                }
            });
        })
        .detach();
    }

    /// SESS-013 / PREF-004: drop gone sessions' captures (behind the prune gate).
    pub(crate) fn links_prune(&mut self, live: &HashSet<String>, cx: &mut Context<Self>) {
        if self.links.store.prune(live) {
            self.save_captures_soon(cx);
        }
        let keys: HashSet<String> = self.sessions.iter().map(|m| git_info_key(&m.cwd, m.host.as_deref())).collect();
        self.links.git.retain(|k, _| keys.contains(k));
    }

    // ── the repo link (LINK-005, GIT-012) ────────────────────────────────────

    fn repo_ensure(&mut self, sid: &str, cx: &mut Context<Self>) {
        let Some(m) = self.sessions.iter().find(|m| m.id == sid) else { return };
        // A remote host's folder needs SSH (Phase 3).
        if m.host.is_some() || self.links.remotes.contains_key(&m.cwd) || !self.links.remote_pending.insert(m.cwd.clone()) {
            return;
        }
        let cwd = m.cwd.clone();
        cx.spawn(async move |this, cx| {
            let c = cwd.clone();
            let remote = cx.background_executor().spawn(async move { host::git::remote_url(&c) }).await;
            let _ = this.update(cx, |this, cx| {
                this.links.remote_pending.remove(&cwd);
                this.links.remotes.insert(cwd, remote);
                this.refresh_links_dialog(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// The open session's repository as a web link.
    pub(crate) fn repo_link(&self) -> Option<String> {
        let m = self.selected_meta_pub()?;
        self.links.remotes.get(&m.cwd)?.as_deref().and_then(repo_web_url)
    }

    pub(crate) fn links_view_now(&self) -> LinksView {
        links_view(&self.links.links, self.repo_link().as_deref())
    }

    // ── git info (GIT-011) ───────────────────────────────────────────────────

    /// Probe the local session folders: the ones not cached yet, or all of
    /// them (`refresh`). One background job at a time.
    pub(crate) fn git_ensure(&mut self, refresh: bool, cx: &mut Context<Self>) {
        if self.links.git_running {
            return;
        }
        let mut cwds: Vec<String> = self
            .sessions
            .iter()
            .filter(|m| m.host.is_none())
            .map(|m| m.cwd.clone())
            .filter(|c| refresh || !self.links.git.contains_key(&git_info_key(c, None)))
            .collect();
        cwds.sort();
        cwds.dedup();
        if cwds.is_empty() {
            return;
        }
        self.links.git_running = true;
        cx.spawn(async move |this, cx| {
            let got = cx
                .background_executor()
                .spawn(async move { cwds.into_iter().map(|c| (git_info_key(&c, None), host::git::worktree_info(&c))).collect::<Vec<_>>() })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.links.git_running = false;
                this.links.git.extend(got);
                cx.notify();
            });
        })
        .detach();
    }

    /// While the board is open: probe new folders now, all of them every minute.
    pub(crate) fn start_git_refresh(&mut self, cx: &mut Context<Self>) {
        self.git_ensure(false, cx);
        self.links.git_gen += 1;
        let gen = self.links.git_gen;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(REFRESH_MS)).await;
            let alive = this
                .update(cx, |this, cx| {
                    let on = this.board.open && this.links.git_gen == gen;
                    if on {
                        this.git_ensure(true, cx);
                    }
                    on
                })
                .unwrap_or(false);
            if !alive {
                break;
            }
        })
        .detach();
    }

    pub(crate) fn worktree_chip_for(&self, cwd: &str, host: Option<&str>) -> Option<WorktreeChip> {
        worktree_chip(self.links.git.get(&git_info_key(cwd, host)).and_then(Option::as_ref))
    }

    // ── the title bar (LINK-001, WIN-005 badges) ─────────────────────────────

    /// LINK-001: the link button with its count; toggles the dialog.
    pub(crate) fn render_links_button(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let v = self.links_view_now();
        let open = self.links.dialog.is_some();
        div()
            .id("links-button")
            .relative()
            .children(self.roster.hit("links-button".into()))
            .h(px(26.))
            .px(px(5.))
            .flex()
            .items_center()
            .gap(px(3.))
            .rounded_md()
            .cursor_pointer()
            .when(open, |d| d.bg(rgb(SURFACE())))
            .hover(|d| d.bg(rgb(SURFACE())))
            .tooltip(tip(v.title.clone()))
            .child(icon("link", px(15.), rgb(DIM())))
            .when_some(v.badge.clone(), |d, b| {
                d.child(
                    div()
                        .px(px(4.))
                        .rounded(px(7.))
                        .bg(rgb(SURFACE()))
                        .text_size(px(10.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(DIM()))
                        .child(b),
                )
            })
            .on_click(cx.listener(|this, _, window, cx| this.toggle_links_dialog(window, cx)))
            .into_any_element()
    }

    /// WIN-005 / TAG-006: the pill's badges (2, then "+N"); a click opens the
    /// URL in a new browser window.
    pub(crate) fn render_pill_badges(&mut self, sid: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let caps = self.links.store.captures_by_sid.get(sid)?;
        let PillBadges { shown, more } = pill_badges(caps, PILL_BADGES);
        let mut row = div().flex().flex_none().items_center().gap(px(4.));
        for (i, b) in shown.into_iter().enumerate() {
            let url = b.url.clone();
            row = row.child(
                badge_el(SharedString::from(format!("pill-badge-{i}")), &b.label, &b.kind)
                    .children(self.roster.hit(format!("pill-badge-{i}")))
                    .tooltip(tip(b.url.clone()))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_link("window", &url, cx);
                    })),
            );
        }
        if let Some(m) = more {
            row = row.child(more_el("pill-badge-more".into(), &m.text, m.title));
        }
        Some(row.into_any_element())
    }

    // ── the Links dialog (LINK-002 / LINK-003) ───────────────────────────────

    pub(crate) fn toggle_links_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.links.dialog.take().is_some() {
            self.refocus(window, cx);
            cx.notify();
            return;
        }
        let view = self.links_view_now();
        let hits = self.roster.hits_for_dialog();
        let d = cx.new(|cx| LinksDialog::new(view, hits, window, cx));
        let sub = cx.subscribe_in(&d, window, |this, _, ev: &LinksEvent, window, cx| {
            match ev {
                LinksEvent::Close => {
                    this.links.dialog = None;
                    this.refocus(window, cx);
                }
                LinksEvent::Open(url) => {
                    this.open_link("window", url, cx);
                    this.links.dialog = None;
                    this.refocus(window, cx);
                }
                LinksEvent::Menu(url, at) => this.open_target_menu(url.clone(), *at, window, cx),
            }
            cx.notify();
        });
        self.links.dialog = Some((d, sub));
        cx.notify();
    }

    fn refresh_links_dialog(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.links.dialog.as_ref().map(|(d, _)| d.clone()) {
            let view = self.links_view_now();
            d.update(cx, |d, cx| d.set_view(view, cx));
        }
    }

    /// LINK-003 / BROW-003: Open in app, Open in new window, the browsers, Copy link.
    pub(crate) fn open_target_menu(&mut self, url: String, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let browsers = self
            .links
            .browsers
            .get_or_insert_with(|| host::opener::list_browsers().into_iter().map(|(id, name)| BrowserChoice { id, name }).collect())
            .clone();
        let ids: Vec<String> = ["app".to_string(), "window".to_string()]
            .into_iter()
            .chain(browsers.iter().map(|b| b.id.clone()))
            .chain(["copy".to_string()])
            .collect();
        let mut ids = ids.into_iter();
        let items: Vec<MenuItem> = target_menu(&browsers)
            .into_iter()
            .map(|l| match l {
                None => MenuItem::Separator,
                Some(label) => MenuItem::action(ids.next().unwrap_or_default(), label),
            })
            .collect();
        self.chrome.menu = Some(OpenMenu::new(items, at, format!("link:{url}"), window, cx, |this: &mut Self, tag, ev, _, cx| {
            this.chrome.menu = None;
            let url = tag.strip_prefix("link:").unwrap_or(tag).to_string();
            if let MenuEvent::Chose(id) = ev {
                match id.as_ref() {
                    "copy" => {
                        this.links.opened.push(("copy".into(), url.clone()));
                        cx.write_to_clipboard(ClipboardItem::new_string(url));
                    }
                    how => {
                        let how = how.to_string();
                        this.open_link(&how, &url, cx);
                        if how == "app" || how == "window" {
                            this.links.dialog = None;
                        }
                    }
                }
            }
            cx.notify();
        }));
        cx.notify();
    }

    // ── the Ticket Patterns dialog (TAG-005) ─────────────────────────────────

    pub(crate) fn open_patterns(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.chrome.menu = None;
        let patterns = self.links.store.patterns.clone();
        let hits = self.roster.hits_for_dialog();
        let d = cx.new(|cx| PatternsDialog::new(patterns, hits, window, cx));
        let sub = cx.subscribe_in(&d, window, |this, d, ev: &PatternsEvent, window, cx| {
            match ev {
                PatternsEvent::Close => {
                    this.links.patterns = None;
                    this.refocus(window, cx);
                }
                PatternsEvent::Add => {
                    this.links.pattern_seq += 1;
                    let id = new_pattern_id(crate::workspace::now_ms_u64(), this.links.pattern_seq);
                    // TAG-005: name '', kind Ticket, regex '', label $1.
                    this.links.store.add_pattern(id.clone(), "", "ticket", "", "$1");
                    this.patterns_changed(cx);
                    let patterns = this.links.store.patterns.clone();
                    d.update(cx, |d, cx| d.set_patterns(patterns, Some(&id), window, cx));
                }
                PatternsEvent::Update(id, patch) => {
                    this.links.store.update_pattern(id, patch);
                    this.patterns_changed(cx);
                    let patterns = this.links.store.patterns.clone();
                    d.update(cx, |d, cx| d.set_patterns(patterns, None, window, cx));
                }
                PatternsEvent::Remove(id) => {
                    this.links.store.remove_pattern(id);
                    this.patterns_changed(cx);
                    let patterns = this.links.store.patterns.clone();
                    d.update(cx, |d, cx| d.set_patterns(patterns, None, window, cx));
                }
            }
            cx.notify();
        });
        self.links.patterns = Some((d, sub));
        cx.notify();
    }

    /// Edits apply immediately: saved, and the open thread classified again.
    fn patterns_changed(&mut self, cx: &mut Context<Self>) {
        self.links.patterns_gen += 1;
        self.save_captures_soon(cx);
        self.links_sync(cx);
    }
}

// ── LinksDialog ──────────────────────────────────────────────────────────────

pub enum LinksEvent {
    Close,
    /// A row's click: open in a new window and close.
    Open(String),
    /// Right-click / the chevron: the target menu at a point.
    Menu(String, Point<Pixels>),
}

impl EventEmitter<LinksEvent> for LinksDialog {}

pub struct LinksDialog {
    pub view: LinksView,
    focus: FocusHandle,
    hits: Option<crate::roster::Hits>,
}

impl LinksDialog {
    pub fn new(view: LinksView, hits: Option<crate::roster::Hits>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        LinksDialog { view, focus, hits }
    }

    pub fn set_view(&mut self, view: LinksView, cx: &mut Context<Self>) {
        if view != self.view {
            self.view = view;
            cx.notify();
        }
    }
}

impl Render for LinksDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let v = &self.view;
        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .child(icon("link", px(14.), rgb(DIM())))
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Links"))
            .when_some(v.badge.clone(), |d, b| {
                d.child(div().px(px(6.)).rounded(px(8.)).bg(rgb(SURFACE())).text_size(px(11.)).text_color(rgb(DIM())).child(b))
            })
            .child(div().flex_1())
            .child(
                div()
                    .id("links-close")
                    .relative()
                    .children(crate::roster::hit_el(self.hits.as_ref(), "links-close".into()))
                    .p(px(3.))
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(SURFACE())))
                    .tooltip(tip("Close".into()))
                    .child(icon("x", px(14.), rgb(DIM())))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(LinksEvent::Close))),
            );
        let mut body = div().id("links-body").flex().flex_col().gap(px(2.)).max_h(px(420.)).overflow_y_scroll();
        if let Some(e) = v.empty {
            body = body.child(div().py_3().text_color(rgb(DIM())).text_size(px(12.5)).child(e));
        }
        for (i, r) in v.rows.iter().enumerate() {
            let (u1, u2, u3) = (r.url.clone(), r.url.clone(), r.url.clone());
            let src_color = match r.source {
                studio_core::links::LinkSource::Repo => GREEN(),
                studio_core::links::LinkSource::User => ACCENT(),
                studio_core::links::LinkSource::Assistant => DIM(),
            };
            body = body.child(
                div()
                    .id(SharedString::from(format!("link-row-{i}")))
                    .relative()
                    .children(crate::roster::hit_el(self.hits.as_ref(), format!("link-row-{i}")))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py(px(5.))
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(HOVER())))
                    .tooltip(tip(r.url.clone()))
                    .child(
                        div()
                            .id(SharedString::from(format!("link-src-{i}")))
                            .flex_none()
                            .w(px(46.))
                            .flex()
                            .justify_center()
                            .px(px(4.))
                            .rounded_sm()
                            .bg(rgb(mix(src_color, BG(), 0.14)))
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(src_color))
                            .tooltip(tip(r.source_title.to_string()))
                            .child(r.label),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(div().flex_none().child(r.host.clone()))
                            .child(div().min_w_0().truncate().text_color(rgb(FAINT())).child(r.rest.clone())),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("link-more-{i}")))
                            .relative()
                            .children(crate::roster::hit_el(self.hits.as_ref(), format!("link-more-{i}")))
                            .flex_none()
                            .p(px(2.))
                            .rounded_sm()
                            .hover(|d| d.bg(rgb(SURFACE())))
                            .tooltip(tip("Open in…".into()))
                            .child(icon("chevron-down", px(13.), rgb(DIM())))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |_, ev: &gpui::ClickEvent, _, cx| {
                                cx.stop_propagation();
                                cx.emit(LinksEvent::Menu(u1.clone(), ev.position()));
                            })),
                    )
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(LinksEvent::Open(u2.clone()))))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |_, ev: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            cx.emit(LinksEvent::Menu(u3.clone(), ev.position));
                        }),
                    ),
            );
        }
        modal_shell("links-dialog", 520.)
            .track_focus(&self.focus)
            .capture_action(cx.listener(|_, _: &Escape, _, cx| {
                cx.stop_propagation();
                cx.emit(LinksEvent::Close);
            }))
            .on_action(cx.listener(|_, _: &crate::chrome::DialogCancel, _, cx| cx.emit(LinksEvent::Close)))
            .child(header)
            .child(body)
    }
}

// ── PatternsDialog ───────────────────────────────────────────────────────────

pub enum PatternsEvent {
    Close,
    Add,
    Update(String, PatternPatch),
    Remove(String),
}

impl EventEmitter<PatternsEvent> for PatternsDialog {}

/// A pattern row's three fields.
pub struct PatternFields {
    pub name: Entity<TextareaState>,
    pub label: Entity<TextareaState>,
    pub regex: Entity<TextareaState>,
}

pub struct PatternsDialog {
    pub patterns: Vec<CapturePattern>,
    pub fields: HashMap<String, PatternFields>,
    focus: FocusHandle,
    hits: Option<crate::roster::Hits>,
    _subs: HashMap<String, Vec<Subscription>>,
}

impl PatternsDialog {
    pub fn new(patterns: Vec<CapturePattern>, hits: Option<crate::roster::Hits>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut d = PatternsDialog { patterns: Vec::new(), fields: HashMap::new(), focus, hits, _subs: HashMap::new() };
        d.set_patterns(patterns, None, window, cx);
        d
    }

    /// The store's patterns again: fields for new rows (focusing `focus`'s
    /// name), dropped for removed ones; existing fields keep their text.
    pub fn set_patterns(&mut self, patterns: Vec<CapturePattern>, focus: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let ids: HashSet<String> = patterns.iter().map(|p| p.id.clone()).collect();
        self.fields.retain(|k, _| ids.contains(k));
        self._subs.retain(|k, _| ids.contains(k));
        for p in &patterns {
            if self.fields.contains_key(&p.id) {
                continue;
            }
            let name = input(window, cx, "Name (e.g. Jira)");
            let label = input(window, cx, "Label (e.g. $1)");
            let regex = input(window, cx, r"URL regex with a capture group, e.g. atlassian\.net/browse/([A-Z][A-Z0-9]+-\d+)");
            for (f, v) in [(&name, &p.name), (&label, &p.label), (&regex, &p.url_regex)] {
                let v = v.clone();
                f.update(cx, |s, cx| s.set_value(v, window, cx));
            }
            let mut subs = Vec::new();
            for (which, f) in [(0u8, &name), (1, &label), (2, &regex)] {
                let id = p.id.clone();
                subs.push(cx.subscribe_in(f, window, move |this, f, ev: &InputEvent, _, cx| {
                    if !matches!(ev, InputEvent::Change) {
                        return;
                    }
                    let v = f.read(cx).value().to_string();
                    let Some(p) = this.patterns.iter().find(|p| p.id == id) else { return };
                    let same = match which {
                        0 => p.name == v,
                        1 => p.label == v,
                        _ => p.url_regex == v,
                    };
                    if same || p.is_builtin() {
                        return;
                    }
                    let patch = match which {
                        0 => PatternPatch { name: Some(v), ..Default::default() },
                        1 => PatternPatch { label: Some(v), ..Default::default() },
                        _ => PatternPatch { url_regex: Some(v), ..Default::default() },
                    };
                    cx.emit(PatternsEvent::Update(id.clone(), patch));
                }));
            }
            self._subs.insert(p.id.clone(), subs);
            self.fields.insert(p.id.clone(), PatternFields { name, label, regex });
        }
        self.patterns = patterns;
        if let Some(f) = focus.and_then(|id| self.fields.get(id)) {
            f.name.update(cx, |s, cx| s.focus(window, cx));
        }
        cx.notify();
    }

    fn row(&self, i: usize, p: &CapturePattern, cx: &mut Context<Self>) -> AnyElement {
        let Some(f) = self.fields.get(&p.id) else { return div().into_any_element() };
        let locked = p.is_builtin();
        let hint = pattern_hint(&p.url_regex);
        let kind_btn = |k: &'static str, text: &'static str, cx: &mut Context<Self>| {
            let on = p.kind == k;
            let id = p.id.clone();
            div()
                .id(SharedString::from(format!("pattern-kind-{i}-{k}")))
                .relative()
                .children(crate::roster::hit_el(self.hits.as_ref(), format!("pattern-kind-{i}-{k}")))
                .px_2()
                .py(px(3.))
                .text_size(px(12.))
                .when(on, |d| d.bg(rgb(SURFACE())).text_color(rgb(TEXT())).font_weight(FontWeight::SEMIBOLD))
                .when(!on, |d| d.text_color(rgb(DIM())))
                .when(!locked, |d| d.cursor_pointer().hover(|d| d.bg(rgb(HOVER()))))
                .child(text)
                .when(!locked && !on, |d| {
                    d.on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(PatternsEvent::Update(id.clone(), PatternPatch { kind: Some(k.to_string()), ..Default::default() }))
                    }))
                })
        };
        let kind = div()
            .flex_none()
            .flex()
            .rounded_md()
            .border_1()
            .border_color(rgb(BORDER()))
            .overflow_hidden()
            .when(locked, |d| d.opacity(0.6))
            .child(kind_btn("pr", "PR", cx))
            .child(kind_btn("ticket", "Ticket", cx));
        let action: AnyElement = if locked {
            div()
                .id(SharedString::from(format!("pattern-lock-{i}")))
                .p(px(4.))
                .tooltip(tip("Built-in — cannot be removed".into()))
                .child(icon("lock", px(14.), rgb(DIM())))
                .into_any_element()
        } else {
            let id = p.id.clone();
            div()
                .id(SharedString::from(format!("pattern-remove-{i}")))
                .relative()
                .children(crate::roster::hit_el(self.hits.as_ref(), format!("pattern-remove-{i}")))
                .p(px(4.))
                .rounded_md()
                .cursor_pointer()
                .hover(|d| d.bg(rgb(SURFACE())))
                .tooltip(tip("Remove pattern".into()))
                .child(icon("trash", px(14.), rgb(DIM())))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(PatternsEvent::Remove(id.clone()))))
                .into_any_element()
        };
        let hint_el = hint.map(|h| {
            let c = if h.kind == "error" { RED() } else { mix(LANE_NEEDS, TEXT(), 0.7) };
            div().text_size(px(11.5)).text_color(rgb(c)).child(h.text)
        });
        div()
            .id(SharedString::from(format!("pattern-row-{i}")))
            .flex()
            .gap_2()
            .p_2()
            .rounded_md()
            .border_1()
            .border_color(rgb(SURFACE()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(div().flex_1().min_w_0().child(field_box(&f.name, locked)))
                            .child(kind)
                            .child(div().w(px(110.)).flex_none().child(field_box(&f.label, locked))),
                    )
                    .child(field_box(&f.regex, locked).font_family(ui::markdown_view::MONO))
                    .children(hint_el),
            )
            .child(div().flex_none().child(action))
            .into_any_element()
    }
}

impl Render for PatternsDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let patterns = self.patterns.clone();
        let mut list = div().id("pattern-list").flex().flex_col().gap_2().max_h(px(460.)).overflow_y_scroll();
        for (i, p) in patterns.iter().enumerate() {
            list = list.child(self.row(i, p, cx));
        }
        modal_shell("patterns-dialog", 620.)
            .track_focus(&self.focus)
            .capture_action(cx.listener(|_, _: &Escape, _, cx| {
                cx.stop_propagation();
                cx.emit(PatternsEvent::Close);
            }))
            .on_action(cx.listener(|_, _: &crate::chrome::DialogCancel, _, cx| cx.emit(PatternsEvent::Close)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icon("hash", px(15.), rgb(TEXT())))
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(14.)).child("Ticket Patterns")),
            )
            .child(help(
                "Links in a session that match a pattern become badges. The first capture group is the id; $1 in the label is replaced with it.",
            ))
            .child(list)
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        button("pattern-add", "+ Add pattern", DIM())
                            .relative()
                            .children(crate::roster::hit_el(self.hits.as_ref(), "pattern-add".into()))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(PatternsEvent::Add))),
                    )
                    .child(div().flex_1())
                    .child(
                        primary("pattern-done", "Done", true, false)
                            .relative()
                            .children(crate::roster::hit_el(self.hits.as_ref(), "pattern-done".into()))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(PatternsEvent::Close))),
                    ),
            )
    }
}
