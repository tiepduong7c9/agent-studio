//! The chat thread: a virtual list of thread items fed by `Delta`s from the
//! incremental thread model (only the changed rows are rebuilt and
//! re-measured), selectable markdown, copy, the selection popover and
//! auto-scroll.
//!
//! Selection is kept in model coordinates (row, fragment, offset), so it
//! survives rows scrolling out of the list. Mouse handling is done at the
//! window level while a drag is in progress, so dragging outside the thread
//! (or the window) keeps extending the selection.

mod app_cards;
#[cfg(feature = "screenshot")]
pub use app_cards::ProbeAppRow;
/// Probe: painted bounds by key (shared with the roster's).
#[cfg(feature = "screenshot")]
pub type HitMap = Rc<RefCell<HashMap<String, gpui::Bounds<Pixels>>>>;
mod bookmarks;
mod cards;
mod media;

use crate::images::{ImageLoaded, ImageRef, ImageStore};
use crate::load_trace::{LoadSummary, LoadTrace};
use gpui::{
    anchored, canvas, deferred, div, list, point, prelude::*, pulsating_between, px, relative, rgb, Animation, AnimationExt, AnyElement,
    App, ClipboardItem, Context, Entity, EventEmitter, FocusHandle, FollowMode, KeyBinding, ListAlignment, ListState, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, SharedString, Subscription, Window,
};
use host::media::{LocalFs, MediaProvider};
use media::ImgStyle;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use studio_core::cards::{plan_text, working_row, CardSection, ToolCard, WorkingRow};
use studio_core::file_refs::{base_index, BaseIndex, FileMatch, FileMatcher};
use studio_core::markdown::{self, Block, Fragment, Link};
use studio_core::media::ImageSrcOptions;
use studio_core::safe;
use studio_core::selection::{SelPos, Selection};
use studio_core::text::floor_boundary;
use studio_core::thread::{on_rail, rail_segments, Delta, ThreadItem};
use ui::assets::icon;
use ui::code::HighlightCache;
use ui::markdown_view::{self, MdContext};
use ui::selectable_text::{FragKey, SelectableText, TextRegistry};
use ui::theme::*;

/// The item kind as buildThread.ts names it (`working_row` wants it).
fn kind_of(it: &ThreadItem) -> &'static str {
    match it {
        ThreadItem::User { .. } => "user",
        ThreadItem::Assistant { .. } => "assistant",
        ThreadItem::Thought { .. } => "thought",
        ThreadItem::Tool { .. } => "tool",
        ThreadItem::Plan { .. } => "plan",
        ThreadItem::Permission { .. } => "permission",
        ThreadItem::Elicitation { .. } => "elicitation",
        ThreadItem::Notice { .. } => "notice",
        ThreadItem::Interrupted { .. } => "interrupted",
        ThreadItem::Error { .. } => "error",
    }
}

gpui::actions!(chat_thread, [CopySelection, SelectAllText, ClearSelection]);

pub fn bind_keys(cx: &mut App) {
    let c = Some("ChatThread");
    cx.bind_keys([
        KeyBinding::new("cmd-c", CopySelection, c),
        KeyBinding::new("ctrl-c", CopySelection, c),
        KeyBinding::new("cmd-a", SelectAllText, c),
        KeyBinding::new("ctrl-a", SelectAllText, c),
        KeyBinding::new("escape", ClearSelection, c),
    ]);
    media::bind_keys(cx);
}

pub enum ThreadEvent {
    Answer {
        request_id: String,
        option: Option<String>,
    },
    /// PERM-005: a question form was submitted (`{action:'accept',content}`) or skipped.
    Elicit {
        request_id: String,
        response: Value,
    },
    OpenFile(FileMatch),
    /// MEDIA-006 "Open file" on a lightbox image (absolute path).
    OpenImage(String),
    /// CHAT-021: quote the selected text into the composer.
    Mention(String),
    /// CHAT-020
    AddBookmark(studio_core::bookmarks::Bookmark),
    RemoveBookmark(String),
    /// A link-menu row was chosen (id, url) — for logs and probes.
    LinkAction(String, String),
    /// NAV-017: "Open task" on a task-update card: open that session's chat.
    OpenSession(String),
}

impl EventEmitter<ThreadEvent> for ThreadView {}

struct Row {
    item: ThreadItem,
    /// Markdown of an assistant reply, or of a permission's plan (PERM-003).
    blocks: Option<Rc<Vec<Block>>>,
    /// What a tool card draws (TOOL-001…005), computed when the item changes.
    card: Option<Rc<ToolCard>>,
    /// The images the row draws, in order (MEDIA-001/004, COMP-004 in bubbles).
    images: Vec<ImageRef>,
    /// CHAT-022/023: a user row the app sent (system line or task-update cards).
    app: Option<Rc<app_cards::AppRow>>,
}

/// The project file index used to link file paths (CHAT-011/012).
pub struct FileIndex {
    pub root: String,
    pub files: HashSet<String>,
    /// Basename lookup, built once (on the worker that walks the project):
    /// a matcher is made for every thread update.
    pub by_base: BaseIndex,
    /// Unindexed file-shaped paths already checked on disk (CHAT-012).
    pub on_disk: RefCell<HashMap<String, bool>>,
}

impl FileIndex {
    pub fn new(root: String, files: HashSet<String>) -> Self {
        let by_base = base_index(&files);
        FileIndex { root, files, by_base, on_disk: RefCell::default() }
    }
}

pub struct ThreadView {
    rows: Vec<Row>,
    list: ListState,
    focus: FocusHandle,
    registry: TextRegistry,
    selection: Option<Selection>,
    dragging: bool,
    popover_hidden: bool,
    expanded_tools: HashSet<String>,
    collapsed_thoughts: HashSet<String>,
    files: Option<Rc<FileIndex>>,
    cwd: Option<String>,
    working: bool,
    /// CHAT-013/014: the pulsing thought, and whether "Working…" shows.
    live: WorkingRow,
    highlights: HighlightCache,
    /// PERM-005: the answers typed into open question forms, by request id.
    forms: HashMap<String, cards::Form>,
    /// Image loading and cache (shared by every row).
    images: Entity<ImageStore>,
    /// MEDIA-003: an agent session's home and allowed folders.
    extra_roots: Vec<String>,
    lightbox: Option<media::Lightbox>,
    lightbox_focus: FocusHandle,
    /// The list's width last frame (image sizes; the list can't be asked mid-layout).
    list_width: f32,
    /// CHAT-020
    marks: bookmarks::BookmarkUi,
    /// CHAT-010: the open link menu.
    link_menu: Option<ui::menu::OpenMenu>,
    /// CHAT-023: "Open task" targets of the chat on screen (task id → sid).
    task_sessions: HashMap<String, String>,
    /// CHAT-023: replies unfolded ("Show more") and step lists opened, by "<row id>#<card>".
    expanded_replies: HashSet<String>,
    open_steps: HashSet<String>,
    /// Probe: the hit map card buttons record their bounds in.
    #[cfg(feature = "screenshot")]
    hits: Option<HitMap>,
    _subs: Vec<Subscription>,
    debug: bool,
    /// The running session open's timing (logged by the paint pass once settled).
    trace: Rc<RefCell<Option<LoadTrace>>>,
    last_load: Rc<RefCell<Option<LoadSummary>>>,
}

/// Resolves file paths against the index; unindexed file-shaped paths are
/// checked on disk (CHAT-012; local sessions only until Phase 3).
/// Each path is checked on disk once per index (an open): a long thread names
/// the same files over and over, and every check is a `stat` on the UI thread.
fn matcher_for<'a>(index: &'a FileIndex, cwd: Option<&'a str>) -> FileMatcher<'a> {
    FileMatcher::with_base_index(&index.files, &index.by_base, &index.root, cwd).with_exists(|abs| {
        if let Some(&hit) = index.on_disk.borrow().get(abs) {
            return hit;
        }
        let hit = std::path::Path::new(abs).is_file();
        index.on_disk.borrow_mut().insert(abs.to_string(), hit);
        hit
    })
}

/// Adds the time until dropped to the load trace's `files` (linking file paths).
struct FilesTimer(Instant, Rc<RefCell<Option<LoadTrace>>>);

impl Drop for FilesTimer {
    fn drop(&mut self) {
        match self.1.borrow_mut().as_mut() {
            Some(t) => t.files += self.0.elapsed(),
            // The index came after the load finished: its own line.
            None => eprintln!("[load] file links (index after the load) {}", crate::load_trace::fmt_dur(self.0.elapsed())),
        }
    }
}

fn plain(t: &str) -> Fragment<'_> {
    Fragment::plain(t)
}

impl ThreadView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let list = ListState::new(0, ListAlignment::Top, px(600.));
        list.set_follow_mode(FollowMode::Tail);
        let images = cx.new(|_| ImageStore::new());
        // Big code blocks are highlighted on a worker thread: redraw when one lands.
        let highlights = HighlightCache::default();
        let (wake_tx, mut wake_rx) = futures::channel::mpsc::unbounded::<()>();
        highlights.set_waker(move || {
            let _ = wake_tx.unbounded_send(());
        });
        cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while wake_rx.next().await.is_some() {
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
        let weak = cx.entity().downgrade();
        // GPUI calls this from inside the list's own mutable borrow
        // (`StateInner::scroll`, on a wheel event): any ListState call made
        // synchronously here — `on_scrolled` asks `is_following_tail` — panics
        // with "RefCell already mutably borrowed" and, inside the platform's
        // event callback, aborts the app. So only schedule the work: deferred
        // effects run once the event is dispatched and the borrow is released.
        list.set_scroll_handler(move |ev, _window, cx| {
            if ev.is_scrolled {
                let weak = weak.clone();
                cx.defer(move |cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.popover_hidden = true;
                        this.on_scrolled(cx);
                    });
                });
            }
        });
        ThreadView {
            rows: Vec::new(),
            list,
            focus: cx.focus_handle(),
            registry: TextRegistry::default(),
            selection: None,
            dragging: false,
            popover_hidden: false,
            expanded_tools: HashSet::new(),
            collapsed_thoughts: HashSet::new(),
            files: None,
            cwd: None,
            working: false,
            live: WorkingRow { show_working: false, live_thought: None },
            highlights,
            forms: HashMap::new(),
            debug: std::env::var_os("AGENT_STUDIO_DEBUG").is_some(),
            _subs: vec![cx.subscribe(&images, Self::image_loaded)],
            images,
            extra_roots: Vec::new(),
            lightbox: None,
            lightbox_focus: cx.focus_handle(),
            list_width: 0.,
            marks: bookmarks::BookmarkUi::default(),
            link_menu: None,
            task_sessions: HashMap::new(),
            expanded_replies: HashSet::new(),
            open_steps: HashSet::new(),
            #[cfg(feature = "screenshot")]
            hits: None,
            trace: Rc::default(),
            last_load: Rc::default(),
        }
    }

    /// Start timing a session open (replaces an unfinished one).
    pub fn start_trace(&mut self, sid: &str, bytes_received: u64, cx: &mut Context<Self>) {
        let (n, busy, _) = self.highlights.stats();
        let images = self.images.read(cx).stats.started;
        *self.trace.borrow_mut() = Some(LoadTrace::new(sid, bytes_received, (n, busy), images));
    }

    pub fn trace(&self) -> Rc<RefCell<Option<LoadTrace>>> {
        self.trace.clone()
    }

    /// Paint pass: note the first frame with rows; once the open is loaded and
    /// nothing visible is pending (code blocks highlighting on a worker, images
    /// loading), log the trace and end it.
    fn trace_paint(
        trace: &Rc<RefCell<Option<LoadTrace>>>,
        done: &Rc<RefCell<Option<LoadSummary>>>,
        highlights: &HighlightCache,
        images: &Entity<ImageStore>,
        cx: &App,
    ) {
        let mut tr = trace.borrow_mut();
        let Some(t) = tr.as_mut() else { return };
        t.painted();
        if !t.loaded() {
            return;
        }
        let (n, busy, pending) = highlights.stats();
        let s = &images.read(cx).stats;
        if pending > 0 || s.started > s.decoded + s.failed {
            return;
        }
        let lines = t.lines((n, busy), s.started);
        for line in &lines {
            eprintln!("{line}");
        }
        *done.borrow_mut() = Some(t.summary(lines));
        *tr = None;
    }

    /// The last finished open, taken (load probe).
    #[cfg(feature = "screenshot")]
    pub fn take_last_load(&mut self) -> Option<LoadSummary> {
        self.last_load.borrow_mut().take()
    }

    /// Probe: select the whole thread (as Cmd/Ctrl+A in the thread).
    #[cfg(feature = "screenshot")]
    pub fn probe_select_all(&mut self, cx: &mut Context<Self>) {
        let last = (0..self.rows.len()).rev().find_map(|r| {
            let f = self.fragments(r);
            f.last().map(|l| SelPos::new(r, f.len() - 1, l.text.len()))
        });
        if let Some(end) = last {
            self.set_selection(Some(Selection { anchor: SelPos::default(), head: end }), cx);
        }
    }

    /// An image finished loading: the rows showing it change height.
    fn image_loaded(&mut self, _: Entity<ImageStore>, ev: &ImageLoaded, cx: &mut Context<Self>) {
        for (ix, r) in self.rows.iter().enumerate() {
            if r.images.iter().any(|i| i.key == ev.0) {
                self.list.remeasure_items(ix..ix + 1);
            }
        }
        cx.notify();
    }

    /// Where the session's images may be read from (MEDIA-001/003): the
    /// session folder (root and cwd, as for file links) and an agent's extra
    /// folders, each through its own local provider.
    fn media_opts(&self) -> (Option<String>, Vec<String>) {
        (self.cwd.clone(), self.extra_roots.clone())
    }

    /// Probe (MEDIA-003): the session folder and the agent's extra image roots.
    #[cfg(feature = "screenshot")]
    pub fn probe_media_roots(&self) -> (Option<String>, Vec<String>) {
        self.media_opts()
    }

    fn refresh_media(&mut self, cx: &mut Context<Self>) {
        let (root, extra) = self.media_opts();
        let providers: Vec<Arc<dyn MediaProvider>> =
            root.iter().chain(extra.iter()).map(|r| Arc::new(LocalFs::new(r)) as Arc<dyn MediaProvider>).collect();
        self.images.update(cx, |s, _| s.set_providers(providers));
        let opts = ImageSrcOptions { root: root.as_deref(), cwd: root.as_deref(), extra_roots: &extra };
        for row in self.rows.iter_mut() {
            row.images = media::row_images(&row.item, row.blocks.as_deref().map(Vec::as_slice), &opts);
        }
        self.list.remeasure();
        cx.notify();
    }

    /// MEDIA-003: the agent's home and allowed folders not under the session root.
    pub fn set_extra_roots(&mut self, roots: Vec<String>, cx: &mut Context<Self>) {
        if roots != self.extra_roots {
            self.extra_roots = roots;
            self.refresh_media(cx);
        }
    }

    /// The image store (probe).
    #[cfg(feature = "screenshot")]
    pub fn image_store(&self) -> Entity<ImageStore> {
        self.images.clone()
    }

    /// Every image the thread draws: (row, raw src, key) (probe).
    #[cfg(feature = "screenshot")]
    pub fn image_refs(&self) -> Vec<(usize, ImageRef)> {
        self.rows.iter().enumerate().flat_map(|(i, r)| r.images.iter().map(move |m| (i, m.clone()))).collect()
    }

    fn update_live(&mut self) {
        // working_row only looks at the last thought and the last item (and at
        // nothing when idle): pass just those instead of walking every row on
        // each update — a replay of thousands of rows made that quadratic.
        let tail: Vec<&Row> = if self.working {
            let last_thought = self.rows.iter().rev().find(|r| matches!(r.item, ThreadItem::Thought { .. }));
            last_thought.into_iter().chain(self.rows.last()).collect()
        } else {
            Vec::new()
        };
        let live = working_row(tail.into_iter().map(|r| (kind_of(&r.item), r.item.id())), self.working);
        if live != self.live {
            // The live thought's label and the old one's change.
            let ids = [self.live.live_thought.clone(), live.live_thought.clone()];
            for ix in ids.iter().flatten().filter_map(|id| self.rows.iter().position(|r| r.item.id() == id)) {
                self.list.remeasure_items(ix..ix + 1);
            }
            self.live = live;
        }
    }

    /// Select from the start of the second-to-last fragment of the last
    /// markdown reply to a few characters into the next message (screenshots).
    #[cfg(feature = "screenshot")]
    pub fn select_across_last_reply(&mut self, cx: &mut Context<Self>) {
        let Some(r) = (0..self.rows.len().saturating_sub(1)).rev().find(|&r| self.rows[r].blocks.as_ref().is_some_and(|b| b.len() > 3))
        else {
            return;
        };
        let n = self.fragments(r).len();
        let next_len = self.fragments(r + 1).first().map_or(0, |f| f.text.len());
        let s = Selection { anchor: SelPos::new(r, n.saturating_sub(2), 0), head: SelPos::new(r + 1, 0, next_len.min(5)) };
        self.set_selection(Some(s), cx);
        eprintln!("[screenshot] selected: {:?}", self.selected_text());
    }

    /// Select one task-list line of the last markdown reply (screenshots, M2).
    #[cfg(feature = "screenshot")]
    pub fn select_in_last_reply(&mut self, cx: &mut Context<Self>) {
        let Some(r) = (0..self.rows.len()).rev().find(|&r| self.rows[r].blocks.as_ref().is_some_and(|b| b.len() > 3)) else {
            return;
        };
        let frags = self.fragments(r);
        let f = frags.iter().position(|f| f.text.contains("multi-line composer")).unwrap_or(0);
        let len = frags.get(f).map_or(0, |x| x.text.len());
        self.set_selection(Some(Selection { anchor: SelPos::new(r, f, 0), head: SelPos::new(r, f, len) }), cx);
    }

    /// Probe: select all selectable text of row `ix`.
    #[cfg(feature = "screenshot")]
    pub fn select_row(&mut self, ix: usize, cx: &mut Context<Self>) {
        let f = self.fragments(ix);
        if let Some(last) = f.last() {
            let s = Selection { anchor: SelPos::new(ix, 0, 0), head: SelPos::new(ix, f.len() - 1, last.text.len()) };
            self.set_selection(Some(s), cx);
        }
    }

    /// Probe: ("Working…" shown, the live thought id, highlights computed).
    #[cfg(feature = "screenshot")]
    pub fn probe_state(&self) -> (bool, Option<String>, usize) {
        (self.live.show_working, self.live.live_thought.clone(), self.highlights.computed())
    }

    /// Probe (stress): (following the tail, top row, rows, "Working…" shown, lightbox open).
    #[cfg(feature = "screenshot")]
    pub fn probe_scroll(&self) -> (bool, usize, usize, bool, bool) {
        (self.following(), self.list.logical_scroll_top().item_ix, self.rows.len(), self.live.show_working, self.lightbox.is_some())
    }

    /// Expand every tool card with a body and scroll to the end (screenshots, M3).
    #[cfg(feature = "screenshot")]
    pub fn expand_all_tools(&mut self, cx: &mut Context<Self>) {
        for r in &self.rows {
            if let (ThreadItem::Tool { id, .. }, Some(c)) = (&r.item, &r.card) {
                if c.has_content {
                    self.expanded_tools.insert(id.clone());
                }
            }
        }
        self.list.remeasure();
        self.stick_to_bottom(cx);
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        let n = self.rows.len();
        self.rows.clear();
        self.list.splice(0..n, 0);
        self.selection = None;
        self.expanded_tools.clear();
        self.collapsed_thoughts.clear();
        self.forms.clear();
        self.lightbox = None;
        self.files = None;
        self.marks = bookmarks::BookmarkUi::default();
        self.link_menu = None;
        self.update_live();
        self.list.set_follow_mode(FollowMode::Tail);
        cx.notify();
    }

    pub fn set_working(&mut self, working: bool, cx: &mut Context<Self>) {
        if self.working != working {
            self.working = working;
            self.update_live();
            cx.notify();
        }
    }

    /// The session folder: file links and images resolve against it. Agent
    /// folders are reset until the workspace knows them (MEDIA-003).
    pub fn set_cwd(&mut self, cwd: Option<String>, cx: &mut Context<Self>) {
        self.cwd = cwd;
        self.extra_roots.clear();
        self.refresh_media(cx);
    }

    /// Install the project file index and link file paths in all rows.
    pub fn set_files(&mut self, index: FileIndex, cx: &mut Context<Self>) {
        let t0 = Instant::now();
        let _timed = FilesTimer(t0, self.trace.clone());
        let index = Rc::new(index);
        self.files = Some(index.clone());
        let matcher = matcher_for(&index, self.cwd.as_deref());
        for row in self.rows.iter_mut() {
            if let Some(b) = row.blocks.as_mut() {
                // Linked on a copy: a panic leaves the row's blocks as they were.
                let linked = safe::or_fallback(
                    "file links of a reply",
                    || {
                        let mut v = (**b).clone();
                        markdown::link_files(&mut v, &matcher);
                        Some(v)
                    },
                    || None,
                );
                if let Some(v) = linked {
                    *b = Rc::new(v);
                }
            }
        }
        self.list.remeasure();
        cx.notify();
    }

    pub fn list_state(&self) -> ListState {
        self.list.clone()
    }

    /// Re-stick to the bottom (sending a prompt, CHAT-019).
    pub fn stick_to_bottom(&mut self, cx: &mut Context<Self>) {
        self.list.set_follow_mode(FollowMode::Tail);
        self.list.scroll_to_end();
        cx.notify();
    }

    /// Apply a model delta: rebuild only the rows in its range.
    pub fn apply(&mut self, items: &[ThreadItem], d: &Delta, cx: &mut Context<Self>) {
        if d.is_empty() {
            return;
        }
        if !self.marks.stored.is_empty() {
            self.refresh_visible_bookmarks(items);
        }
        let t0 = Instant::now();
        let old_total = self.rows.len();
        let old: Vec<Row> = self.rows.splice(d.removed.clone(), std::iter::empty()).collect();
        let files = self.files.clone();
        let cwd = self.cwd.clone();
        let matcher = files.as_deref().map(|f| matcher_for(f, cwd.as_deref()));
        let (root, extra) = self.media_opts();
        let opts = ImageSrcOptions { root: root.as_deref(), cwd: root.as_deref(), extra_roots: &extra };
        let mut reparsed = 0;
        let (mut md_time, mut card_time) = (Duration::ZERO, Duration::ZERO);
        let new_rows: Vec<Row> = items[d.inserted_range()]
            .iter()
            .enumerate()
            .map(|(k, item)| {
                let mut card = None;
                let tk = Instant::now();
                let is_card = matches!(item, ThreadItem::Tool { .. });
                let blocks = match item {
                    ThreadItem::Assistant { id, text } => {
                        let prev = old.get(k).filter(|r| r.item.id() == id).and_then(|r| r.blocks.clone());
                        reparsed += 1;
                        // One bad message must not take the app down: a panic in
                        // parsing/linking falls back to the plain text.
                        let b = safe::or_fallback(
                            "markdown of a reply",
                            || {
                                let mut b = match prev {
                                    Some(p) => markdown::reparse_tail(&p, text),
                                    None => markdown::parse(text),
                                };
                                if let Some(m) = &matcher {
                                    markdown::link_files(&mut b, m);
                                }
                                b
                            },
                            || markdown::plain_blocks(text),
                        );
                        Some(Rc::new(b))
                    }
                    // PERM-003: a plan in the permission request, as markdown.
                    ThreadItem::Permission { id, request, .. } => {
                        let prev = old.get(k).filter(|r| r.item.id() == id).and_then(|r| r.blocks.clone());
                        prev.or_else(|| {
                            let t = plan_text(request);
                            (!t.is_empty()).then(|| {
                                let b = safe::or_fallback(
                                    "markdown of a plan",
                                    || {
                                        let mut b = markdown::parse(&t);
                                        if let Some(m) = &matcher {
                                            markdown::link_files(&mut b, m);
                                        }
                                        b
                                    },
                                    || markdown::plain_blocks(&t),
                                );
                                Rc::new(b)
                            })
                        })
                    }
                    ThreadItem::Tool { title, status, tool_kind, content, .. } => {
                        let c = safe::or_fallback(
                            "a tool card",
                            || ToolCard::new(tool_kind.as_deref(), title, status, content),
                            || ToolCard::plain(title, status),
                        );
                        card = Some(Rc::new(c));
                        None
                    }
                    _ => None,
                };
                // CHAT-022/023: an app-sent prompt (its replies linked like a reply's files).
                let app = match item {
                    ThreadItem::User { text, meta, .. } => app_cards::AppRow::parse(text, meta.as_ref(), |b| {
                        if let Some(m) = &matcher {
                            markdown::link_files(b, m);
                        }
                    })
                    .map(Rc::new),
                    _ => None,
                };
                if is_card {
                    card_time += tk.elapsed();
                } else if blocks.is_some() {
                    md_time += tk.elapsed();
                }
                // Same sources → same refs (a streaming reply keeps its images' keys).
                let images = media::row_images(item, blocks.as_deref().map(Vec::as_slice), &opts);
                Row { item: item.clone(), blocks, card, images, app }
            })
            .collect();
        drop(matcher);
        let start = d.removed.start;
        drop(old);
        self.rows.splice(start..start, new_rows);
        self.list.splice(d.removed.clone(), d.inserted);
        // Keep the selection on the same rows.
        if let Some(s) = self.selection.as_mut() {
            if start == 0 && d.removed.end == old_total && old_total > 1 {
                self.selection = None;
            } else {
                let shift = d.inserted as isize - d.removed.len() as isize;
                for p in [&mut s.anchor, &mut s.head] {
                    if p.row >= d.removed.end && shift != 0 {
                        p.row = (p.row as isize + shift).max(0) as usize;
                    }
                }
            }
        }
        // Answered forms drop their typed state.
        self.forms.retain(|rid, _| {
            self.rows.iter().any(|r| matches!(&r.item, ThreadItem::Elicitation { request_id, resolved: None, .. } if request_id == rid))
        });
        self.update_live();
        if let Some(t) = self.trace.borrow_mut().as_mut() {
            t.markdown += md_time;
            t.cards += card_time;
            t.rows_total += t0.elapsed();
            t.rows = self.rows.len();
        }
        if self.debug {
            eprintln!(
                "[thread] delta {:?} +{} → {} rows ({} markdown re-parsed) in {:?}",
                d.removed,
                d.inserted,
                self.rows.len(),
                reparsed,
                t0.elapsed()
            );
        }
        cx.notify();
    }

    // ── selection ──────────────────────────────────────────────────────────

    fn fragments(&self, row: usize) -> Vec<Fragment<'_>> {
        let Some(r) = self.rows.get(row) else { return Vec::new() };
        match &r.item {
            ThreadItem::User { text, .. } => match r.app.as_deref() {
                Some(app) => app.fragments(),
                None => vec![plain(text)],
            },
            ThreadItem::Assistant { .. } => r.blocks.as_deref().map(|b| markdown::fragments(b)).unwrap_or_default(),
            ThreadItem::Thought { id, text, .. } => {
                if !text.trim().is_empty() && !self.collapsed_thoughts.contains(id) {
                    vec![plain(text)]
                } else {
                    Vec::new()
                }
            }
            ThreadItem::Notice { text, .. } => vec![plain(text)],
            ThreadItem::Error { message, .. } => vec![plain(message)],
            // Must list exactly what cards.rs draws as selectable text, in order.
            ThreadItem::Tool { id, .. } => {
                let Some(card) = r.card.as_deref() else { return Vec::new() };
                let mut v = vec![plain(&card.title)];
                if card.has_content && self.expanded_tools.contains(id) {
                    for s in &card.sections {
                        match s {
                            CardSection::Diff { path, rows } => {
                                v.extend(path.as_deref().map(plain));
                                v.extend(rows.iter().map(|d| plain(&d.text)));
                            }
                            CardSection::Output(o) => v.push(plain(&o.body)),
                        }
                    }
                }
                v
            }
            ThreadItem::Plan { entries, .. } => entries.iter().map(|e| plain(e["content"].as_str().unwrap_or(""))).collect(),
            ThreadItem::Permission { request, .. } => {
                let mut v: Vec<Fragment<'_>> = request.pointer("/toolCall/title").and_then(Value::as_str).map(plain).into_iter().collect();
                v.extend(r.blocks.as_deref().map(|b| markdown::fragments(b)).unwrap_or_default());
                v
            }
            ThreadItem::Elicitation { request, .. } => {
                request["message"].as_str().filter(|m| !m.is_empty()).map(plain).into_iter().collect()
            }
            ThreadItem::Interrupted { .. } => Vec::new(),
        }
    }

    /// Probe: a point on painted text inside `within`, as high up as possible
    /// (a press on a tool header or an image deliberately starts no selection).
    #[cfg(feature = "screenshot")]
    pub fn probe_text_point(&self, within: gpui::Bounds<Pixels>) -> Option<Point<Pixels>> {
        // Well inside: the thread's edges belong to what borders it.
        let inner =
            gpui::Bounds::new(within.origin + gpui::point(px(0.), px(24.)), gpui::size(within.size.width, within.size.height - px(80.)));
        let mut b: Vec<_> =
            self.registry.painted_bounds().into_iter().filter(|b| inner.contains(&b.origin) && b.size.width > px(20.)).collect();
        b.sort_by(|a, c| a.top().partial_cmp(&c.top()).unwrap_or(std::cmp::Ordering::Equal));
        b.first().map(|b| gpui::point(b.left() + px(4.), b.top() + b.size.height.min(px(16.)) / 2.))
    }

    /// Probe: the selection and drag state.
    #[cfg(feature = "screenshot")]
    pub fn probe_selection(&self) -> String {
        format!("{:?} dragging={}", self.selection, self.dragging)
    }

    pub fn selected_text(&self) -> String {
        self.selection.map(|s| s.text(|row| self.fragments(row))).unwrap_or_default()
    }

    pub fn set_selection(&mut self, s: Option<Selection>, cx: &mut Context<Self>) {
        self.selection = s;
        self.popover_hidden = false;
        cx.notify();
    }

    fn copy(&mut self, _: &CopySelection, _: &mut Window, cx: &mut Context<Self>) {
        let t = self.selected_text();
        if !t.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(t));
        }
    }

    /// CHAT-021 Mention: hand the (trimmed) selection to the composer and
    /// drop the selection and popover.
    pub fn mention_selection(&mut self, cx: &mut Context<Self>) {
        let t = self.selected_text().trim().to_string();
        if !t.is_empty() {
            cx.emit(ThreadEvent::Mention(t));
        }
        self.set_selection(None, cx);
    }

    fn select_all(&mut self, _: &SelectAllText, _: &mut Window, cx: &mut Context<Self>) {
        let last = (0..self.rows.len()).rev().find_map(|r| {
            let f = self.fragments(r);
            f.last().map(|l| SelPos::new(r, f.len() - 1, l.text.len()))
        });
        if let Some(end) = last {
            self.set_selection(Some(Selection { anchor: SelPos::default(), head: end }), cx);
        }
    }

    fn clear_selection(&mut self, _: &ClearSelection, _: &mut Window, cx: &mut Context<Self>) {
        // Esc also closes the bookmark list (CHAT-020).
        self.marks.list_open = false;
        self.set_selection(None, cx);
    }

    fn pos_at(&self, p: Point<Pixels>) -> Option<(SelPos, bool)> {
        let (k, ix, exact) = self.registry.hit_test(p)?;
        Some((SelPos::new(k.row, k.frag, ix), exact))
    }

    fn mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let Some((pos, _)) = self.pos_at(ev.position) else {
            self.set_selection(None, cx);
            return;
        };
        let text = self.fragments(pos.row).get(pos.frag).map(|f| f.text.to_string()).unwrap_or_default();
        let sel = match ev.click_count {
            2 => {
                let (a, b) = word_at(&text, pos.offset);
                Selection { anchor: SelPos { offset: a, ..pos }, head: SelPos { offset: b, ..pos } }
            }
            n if n >= 3 => Selection { anchor: SelPos { offset: 0, ..pos }, head: SelPos { offset: text.len(), ..pos } },
            _ if ev.modifiers.shift => Selection { anchor: self.selection.map_or(pos, |s| s.anchor), head: pos },
            _ => Selection::caret(pos),
        };
        self.dragging = ev.click_count <= 1;
        self.set_selection(Some(sel), cx);
    }

    /// CHAT-010 / WIN-014: a right-click on a web link opens the link menu;
    /// anywhere else it falls through (no menu), as in Electron.
    fn right_click(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.lightbox.is_some() {
            return;
        }
        if let Some((pos, true)) = self.pos_at(ev.position) {
            if let Some(Link::Url(u)) = self.fragments(pos.row).get(pos.frag).and_then(|f| f.link_at(pos.offset)) {
                if host::opener::is_web_url(&u) {
                    self.open_link_menu(u, ev.position, window, cx);
                }
            }
        }
    }

    fn mouse_move(&mut self, ev: &MouseMoveEvent, bounds: gpui::Bounds<Pixels>, cx: &mut Context<Self>) {
        if !self.dragging || ev.pressed_button != Some(MouseButton::Left) {
            return;
        }
        // Drag beyond the thread: scroll it.
        if ev.position.y < bounds.top() {
            self.list.scroll_by(-(bounds.top() - ev.position.y).min(px(60.)));
        } else if ev.position.y > bounds.bottom() {
            self.list.scroll_by((ev.position.y - bounds.bottom()).min(px(60.)));
        }
        if let (Some(mut s), Some((pos, _))) = (self.selection, self.pos_at(ev.position)) {
            if s.head != pos {
                s.head = pos;
                self.set_selection(Some(s), cx);
            }
        }
    }

    fn mouse_up(&mut self, ev: &MouseUpEvent, cx: &mut Context<Self>) {
        if !self.dragging {
            return;
        }
        self.dragging = false;
        let Some(s) = self.selection else { return };
        if !s.is_empty() {
            cx.notify();
            return;
        }
        self.selection = None;
        // A click (no drag): follow a link under the pointer (CHAT-010/011).
        if let Some((pos, true)) = self.pos_at(ev.position) {
            let link = self.fragments(pos.row).get(pos.frag).and_then(|f| f.link_at(pos.offset));
            match link {
                Some(Link::Url(u)) if u.starts_with("http://") || u.starts_with("https://") || u.starts_with("mailto:") => {
                    if self.debug {
                        eprintln!("[thread] open {u}");
                    }
                    cx.open_url(&u)
                }
                Some(Link::Url(u)) => eprintln!("[thread] link not opened (not a web link): {u}"),
                Some(Link::File(f)) => cx.emit(ThreadEvent::OpenFile(f)),
                None => {}
            }
        }
        cx.notify();
    }

    // ── rendering ──────────────────────────────────────────────────────────

    fn sel_of(&self, row: usize, frag: usize, text: &str) -> Option<std::ops::Range<usize>> {
        self.selection.and_then(|s| s.frag_range(row, frag, text))
    }

    fn text(&self, row: usize, text: &str) -> SelectableText {
        SelectableText::new(FragKey { row, frag: 0 }, text.to_string(), &self.registry).selected(self.sel_of(row, 0, text))
    }

    fn render_row(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(kind) = self.rows.get(ix).map(|r| kind_of(&r.item)) else { return div().into_any_element() };
        let is_app = self.rows[ix].app.is_some();
        let card = match kind {
            "user" if is_app => Some(self.render_app(ix, window, cx)),
            "thought" => Some(self.render_thought(ix, cx)),
            "tool" => Some(self.render_tool(ix, window, cx)),
            "plan" => Some(self.render_plan(ix)),
            "permission" => Some(self.render_permission(ix, window, cx)),
            "elicitation" => Some(self.render_elicitation(ix, window, cx)),
            _ => None,
        };
        // MEDIA-001/COMP-004: the row's images, drawn before the row borrows self.
        let images = match self.rows.get(ix).map(|r| &r.item) {
            Some(ThreadItem::User { .. }) if !is_app => self.image_els(ix, ImgStyle::User, cx),
            Some(ThreadItem::Assistant { .. }) => self.image_els(ix, ImgStyle::Markdown, cx),
            _ => Vec::new(),
        };
        let row = &self.rows[ix];
        let body: AnyElement = match &row.item {
            _ if card.is_some() => card.unwrap_or_else(|| div().into_any_element()),
            ThreadItem::User { text, .. } => div()
                .flex()
                .flex_col()
                .gap_1()
                .bg(rgb(SURFACE()))
                .rounded_lg()
                .px_3()
                .py_2()
                .when(!images.is_empty(), |d| d.child(div().flex().flex_wrap().gap(px(6.)).children(images)))
                .when(!text.is_empty(), |d| d.child(self.text(ix, text)))
                .into_any_element(),
            ThreadItem::Assistant { id, .. } => {
                let blocks = row.blocks.clone().unwrap_or_default();
                let images = RefCell::new(images.into_iter().map(Some).collect());
                let ctx = MdContext {
                    row: ix,
                    first_frag: 0,
                    id,
                    selection: self.selection,
                    registry: &self.registry,
                    highlights: &self.highlights,
                    images: Some(&images),
                };
                markdown_view::render(&blocks, &ctx, window, cx)
            }
            ThreadItem::Thought { .. }
            | ThreadItem::Tool { .. }
            | ThreadItem::Plan { .. }
            | ThreadItem::Permission { .. }
            | ThreadItem::Elicitation { .. } => div().into_any_element(),
            // CHAT-017: quiet inline notice.
            ThreadItem::Notice { text, notice, .. } => div()
                .flex()
                .justify_center()
                .items_center()
                .gap_2()
                .text_size(px(12.))
                .text_color(rgb(DIM()))
                .child(icon(if notice.as_deref() == Some("effort") { "gauge" } else { "cpu" }, px(12.), rgb(DIM())))
                .child(self.text(ix, text))
                .into_any_element(),
            // CHAT-015
            ThreadItem::Interrupted { .. } => div()
                .flex()
                .justify_center()
                .items_center()
                .gap_1()
                .text_size(px(11.))
                .text_color(rgb(DIM()))
                .child(icon("circle-slash", px(11.), rgb(DIM())))
                .child("Interrupted by user")
                .into_any_element(),
            // CHAT-016
            ThreadItem::Error { message, .. } => div()
                .flex()
                .gap_2()
                .px_3()
                .py_2()
                .rounded_md()
                .bg(rgb(WARN_BG()))
                .border_1()
                .border_color(rgb(ORANGE()))
                .text_color(rgb(YELLOW()))
                .child(icon("triangle-alert", px(14.), rgb(YELLOW())))
                .child(div().flex_1().min_w_0().child(self.text(ix, message)))
                .into_any_element(),
        };
        // CHAT-018: a timeline dot in the gutter (tools green, failed red; none for
        // user bubbles, notices and interrupted rows); the live thought's pulses.
        let dot = match &row.item {
            ThreadItem::User { .. } | ThreadItem::Notice { .. } | ThreadItem::Interrupted { .. } => None,
            ThreadItem::Tool { status, .. } if matches!(status.as_str(), "failed" | "cancelled") => Some(RED()),
            ThreadItem::Tool { .. } => Some(GREEN()),
            ThreadItem::Error { .. } => Some(mix(RED(), BG(), 0.65)),
            _ => Some(FAINT()),
        };
        // CHAT-018: a bookmarked row shows a bookmark glyph in the gutter.
        let marked = self.is_bookmarked(row.item.id());
        let dot = if marked { None } else { dot };
        let pulse = matches!(&row.item, ThreadItem::Thought { id, .. } if self.live.live_thought.as_deref() == Some(id.as_str()));
        // App messages sit on the left like the agent's output (AppMessageCard.css).
        let user = matches!(row.item, ThreadItem::User { .. }) && !is_app;
        // CHAT-018: the rail joining this dot to its neighbours on the timeline.
        let (up, down) = rail_segments(|i| self.rows.get(i).map(|r| on_rail(&r.item)), ix);
        let rail = |d: gpui::Div| d.absolute().left(px(18.25)).w(px(1.5)).bg(rgb(SURFACE()));
        div()
            .w_full()
            .pl(px(34.))
            .pr_5()
            .py_1p5()
            .relative()
            .when(up, |d| d.child(rail(div()).top_0().h(px(16.))))
            .when(down, |d| d.child(rail(div()).top(px(16.)).bottom_0()))
            .when_some(dot, |d, c| {
                let dot = div().absolute().left(px(16.)).top(px(13.)).size(px(6.)).rounded_full().bg(rgb(if pulse { ACCENT() } else { c }));
                d.child(if pulse {
                    dot.with_animation(
                        SharedString::from(format!("dot-{}", row.item.id())),
                        Animation::new(Duration::from_millis(1400)).repeat().with_easing(pulsating_between(0.3, 1.0)),
                        |d, t| d.opacity(t),
                    )
                    .into_any_element()
                } else {
                    dot.into_any_element()
                })
            })
            .when(marked, |d| d.child(div().absolute().left(px(13.)).top(px(9.)).child(icon("bookmark", px(12.), rgb(ACCENT())))))
            // User prompts sit on the right (CHAT-007).
            .when(user, |d| d.flex().justify_end())
            .child(if user { div().max_w(relative(0.85)).child(body).into_any_element() } else { body })
            .into_any_element()
    }

    fn render_popover(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let s = self.selection?;
        if s.is_empty() || self.dragging || self.popover_hidden {
            return None;
        }
        let start = s.start();
        let (p, _) = self.registry.position_of(FragKey { row: start.row, frag: start.frag }, start.offset)?;
        let viewport = self.list.viewport_bounds();
        // Above the selection, or below it when within 40 px of the top (CHAT-021).
        let y = if p.y - viewport.top() < px(40.) { p.y + px(22.) } else { p.y - px(30.) };
        Some(
            deferred(
                anchored().position(point(p.x, y)).snap_to_window().child(
                    div()
                        .id("sel-popover")
                        .flex()
                        .gap_1()
                        .p_1()
                        .rounded_md()
                        .bg(rgb(PANEL()))
                        .border_1()
                        .border_color(rgb(BORDER()))
                        .shadow_md()
                        .child(
                            crate::workspace::button("sel-copy", "Copy", TEXT())
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.copy(&CopySelection, window, cx);
                                    this.popover_hidden = true;
                                    cx.notify();
                                })),
                        )
                        .child(
                            crate::workspace::button("sel-mention", "@ Mention", TEXT())
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(|this, _, _, cx| this.mention_selection(cx))),
                        ),
                ),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}

/// Word boundaries around `ix` (double-click).
fn word_at(text: &str, ix: usize) -> (usize, usize) {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    // A hit-test index: snap it to a char boundary before slicing.
    let ix = floor_boundary(text, ix);
    let a = text[..ix].char_indices().rev().take_while(|(_, c)| is_word(*c)).last().map_or(ix, |(i, _)| i);
    let b = text[ix..].char_indices().find(|(_, c)| !is_word(*c)).map_or(text.len(), |(i, _)| ix + i);
    (a, b)
}

impl Render for ThreadView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The popover is placed from last frame's text positions; then start a fresh registry.
        let popover = self.render_popover(cx);
        let lightbox = self.render_lightbox(window, cx);
        self.list_width = f32::from(self.list.viewport_bounds().size.width);
        self.registry.clear();
        let weak = cx.entity().downgrade();
        let following = self.following();
        let float = self.render_bookmark_float(cx);
        let link_menu = self.link_menu.as_ref().map(|m| m.render());

        // Window-level mouse handling (so a drag can leave the thread).
        let mouse_layer = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let w = weak.clone();
                window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
                    if phase.bubble() && ev.button == MouseButton::Left && bounds.contains(&ev.position) {
                        let _ = w.update(cx, |this, cx| this.mouse_down(ev, window, cx));
                    }
                });
                let w = weak.clone();
                window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
                    if phase.bubble() && ev.button == MouseButton::Right && bounds.contains(&ev.position) {
                        let _ = w.update(cx, |this, cx| this.right_click(ev, window, cx));
                    }
                });
                let w = weak.clone();
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _window, cx| {
                    if phase.bubble() {
                        let _ = w.update(cx, |this, cx| this.mouse_move(ev, bounds, cx));
                    }
                });
                let w = weak.clone();
                window.on_mouse_event(move |ev: &MouseUpEvent, phase, _window, cx| {
                    if phase.bubble() && ev.button == MouseButton::Left {
                        let _ = w.update(cx, |this, cx| this.mouse_up(ev, cx));
                    }
                });
            },
        )
        .absolute()
        .size_full();
        // Load timing: painted after the list, so it sees the rows' frame.
        let trace_layer = {
            let (trace, done) = (self.trace.clone(), self.last_load.clone());
            let (highlights, images) = (self.highlights.clone(), self.images.clone());
            canvas(|_, _, _| {}, move |_, (), _window, cx| Self::trace_paint(&trace, &done, &highlights, &images, cx)).absolute().size_0()
        };

        div()
            .id("chat-thread")
            .key_context("ChatThread")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::clear_selection))
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .cursor_text()
            .child(mouse_layer)
            .child(list(self.list.clone(), cx.processor(|this, ix: usize, window, cx| this.render_row(ix, window, cx))).flex_1())
            .child(trace_layer)
            // CHAT-014: not while the live thought already says "Thinking…".
            .when(self.live.show_working, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .pl(px(34.))
                        .py_1()
                        .text_size(px(12.))
                        .text_color(rgb(ACCENT()))
                        .child(icon("sparkle", px(12.), rgb(ACCENT())).with_animation(
                            "working-sparkle",
                            Animation::new(Duration::from_millis(1400)).repeat().with_easing(pulsating_between(0.3, 1.0)),
                            |d, t| d.opacity(t),
                        ))
                        .child("Working…"),
                )
            })
            // CHAT-019: jump to bottom when scrolled up.
            .when(!following, |d| {
                d.child(
                    div().absolute().bottom_3().right_5().child(
                        div()
                            .id("jump-bottom")
                            .size(px(32.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(rgb(SURFACE()))
                            .border_1()
                            .border_color(rgb(BORDER()))
                            .cursor_pointer()
                            .child("↓")
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|this, _, _, cx| this.stick_to_bottom(cx))),
                    ),
                )
            })
            .children(float)
            .children(popover)
            .children(lightbox)
            .children(link_menu)
    }
}

#[cfg(test)]
mod tests {
    use super::word_at;
    use studio_core::text::TRICKY;

    #[test]
    fn word_at_snaps_hit_test_offsets() {
        let t = "xin chào ⌘K Tiếng";
        let w = |ix| {
            let (a, b) = word_at(t, ix);
            &t[a..b]
        };
        assert_eq!(w(5), "chào");
        // Byte 12 is inside "⌘" (10..13): snapped to 10, which is not a word char.
        assert_eq!(w(12), "");
        assert_eq!(w(t.len() - 1), "Tiếng");
        for s in TRICKY {
            for ix in 0..=s.len() + 1 {
                let (a, b) = word_at(s, ix);
                assert!(a <= b && s.is_char_boundary(a) && s.is_char_boundary(b));
            }
        }
    }
}
