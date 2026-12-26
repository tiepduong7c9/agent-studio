//! The chat thread: a virtual list of thread items fed by `Delta`s from the
//! incremental thread model (only the changed rows are rebuilt and
//! re-measured), selectable markdown, copy, the selection popover and
//! auto-scroll.
//!
//! Selection is kept in model coordinates (row, fragment, offset), so it
//! survives rows scrolling out of the list. Mouse handling is done at the
//! window level while a drag is in progress, so dragging outside the thread
//! (or the window) keeps extending the selection.

use gpui::{
    anchored, canvas, deferred, div, list, point, prelude::*, px, rgb, AnyElement, App, ClipboardItem, Context, EventEmitter, FocusHandle,
    FollowMode, FontWeight, KeyBinding, ListAlignment, ListState, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    SharedString, Window,
};
use serde_json::Value;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Instant;
use studio_core::file_refs::{FileMatch, FileMatcher};
use studio_core::markdown::{self, Block, Fragment, Link};
use studio_core::selection::{SelPos, Selection};
use studio_core::thread::{Delta, ThreadItem};
use ui::markdown_view::{self, MdContext, MONO};
use ui::selectable_text::{FragKey, SelectableText, TextRegistry};
use ui::theme::*;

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
}

pub enum ThreadEvent {
    Answer {
        request_id: String,
        option: Option<String>,
    },
    OpenFile(FileMatch),
    /// CHAT-021: quote the selected text into the composer.
    Mention(String),
}

impl EventEmitter<ThreadEvent> for ThreadView {}

struct Row {
    item: ThreadItem,
    blocks: Option<Rc<Vec<Block>>>,
}

/// The project file index used to link file paths (CHAT-011/012).
pub struct FileIndex {
    pub root: String,
    pub files: HashSet<String>,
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
    debug: bool,
}

/// Resolves file paths against the index; unindexed file-shaped paths are
/// checked on disk (CHAT-012; local sessions only until Phase 3).
fn matcher_for<'a>(index: &'a FileIndex, cwd: Option<&'a str>) -> FileMatcher<'a> {
    FileMatcher::new(&index.files, &index.root, cwd).with_exists(|abs| std::path::Path::new(abs).is_file())
}

fn plain(t: &str) -> Fragment<'_> {
    Fragment::plain(t)
}

impl ThreadView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let list = ListState::new(0, ListAlignment::Top, px(600.));
        list.set_follow_mode(FollowMode::Tail);
        let weak = cx.entity().downgrade();
        list.set_scroll_handler(move |ev, _window, cx| {
            if ev.is_scrolled {
                let _ = weak.update(cx, |this, cx| {
                    this.popover_hidden = true;
                    cx.notify();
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
            debug: std::env::var_os("AGENT_STUDIO_DEBUG").is_some(),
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

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        let n = self.rows.len();
        self.rows.clear();
        self.list.splice(0..n, 0);
        self.selection = None;
        self.expanded_tools.clear();
        self.collapsed_thoughts.clear();
        self.files = None;
        self.list.set_follow_mode(FollowMode::Tail);
        cx.notify();
    }

    pub fn set_working(&mut self, working: bool, cx: &mut Context<Self>) {
        if self.working != working {
            self.working = working;
            cx.notify();
        }
    }

    pub fn set_cwd(&mut self, cwd: Option<String>) {
        self.cwd = cwd;
    }

    /// Install the project file index and link file paths in all rows.
    pub fn set_files(&mut self, index: FileIndex, cx: &mut Context<Self>) {
        let index = Rc::new(index);
        self.files = Some(index.clone());
        let matcher = matcher_for(&index, self.cwd.as_deref());
        for row in self.rows.iter_mut() {
            if let Some(b) = row.blocks.as_mut() {
                markdown::link_files(Rc::make_mut(b).as_mut_slice(), &matcher);
            }
        }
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
        let t0 = Instant::now();
        let old_total = self.rows.len();
        let old: Vec<Row> = self.rows.splice(d.removed.clone(), std::iter::empty()).collect();
        let files = self.files.clone();
        let cwd = self.cwd.clone();
        let matcher = files.as_deref().map(|f| matcher_for(f, cwd.as_deref()));
        let mut reparsed = 0;
        let new_rows: Vec<Row> = items[d.inserted_range()]
            .iter()
            .enumerate()
            .map(|(k, item)| {
                let blocks = match item {
                    ThreadItem::Assistant { id, text } => {
                        let prev = old.get(k).filter(|r| r.item.id() == id).and_then(|r| r.blocks.clone());
                        let mut b = match prev {
                            Some(p) => markdown::reparse_tail(&p, text),
                            None => markdown::parse(text),
                        };
                        reparsed += 1;
                        if let Some(m) = &matcher {
                            markdown::link_files(&mut b, m);
                        }
                        Some(Rc::new(b))
                    }
                    _ => None,
                };
                Row { item: item.clone(), blocks }
            })
            .collect();
        drop(matcher);
        let start = d.removed.start;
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
            ThreadItem::User { text, .. } => vec![plain(text)],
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
            ThreadItem::Tool { title, .. } => vec![plain(title)],
            _ => Vec::new(),
        }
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
        let Some(row) = self.rows.get(ix) else { return div().into_any_element() };
        let is_last = ix + 1 == self.rows.len();
        let body: AnyElement = match &row.item {
            ThreadItem::User { text, images, .. } => div()
                .flex()
                .flex_col()
                .gap_1()
                .bg(rgb(SURFACE))
                .rounded_lg()
                .px_3()
                .py_2()
                .when_some(images.as_ref(), |d, imgs| {
                    // Thumbnails come with the media work (M4).
                    d.child(div().text_size(px(11.)).text_color(rgb(DIM)).child(format!("🖼 {} image(s) attached", imgs.len())))
                })
                .child(self.text(ix, text))
                .into_any_element(),
            ThreadItem::Assistant { id, .. } => {
                let blocks = row.blocks.clone().unwrap_or_default();
                let ctx = MdContext { row: ix, id, selection: self.selection, registry: &self.registry };
                markdown_view::render(&blocks, &ctx, window, cx)
            }
            ThreadItem::Thought { id, text, started_at, ended_at } => {
                let collapsed = self.collapsed_thoughts.contains(id);
                let empty = text.trim().is_empty();
                let live = is_last && self.working;
                let label = if live {
                    "Thinking…".to_string()
                } else {
                    match (started_at.as_ref().and_then(|n| n.as_f64()), ended_at.as_ref().and_then(|n| n.as_f64())) {
                        (Some(a), Some(b)) => format!("Thought for {}s", (((b - a) / 1000.0).round() as i64).max(1)),
                        _ => "Thinking".to_string(),
                    }
                };
                let key = id.clone();
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .id(SharedString::from(format!("thought-{id}")))
                            .flex()
                            .gap_2()
                            .text_color(rgb(DIM))
                            .when(!empty, |d| d.cursor_pointer())
                            .child(if empty {
                                "·"
                            } else if collapsed {
                                "▸"
                            } else {
                                "▾"
                            })
                            .child(div().when(live, |d| d.text_color(rgb(ACCENT))).child(format!("✦ {label}")))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .when(!empty, |d| {
                                d.on_click(cx.listener(move |this, _, _, cx| {
                                    if !this.collapsed_thoughts.remove(&key) {
                                        this.collapsed_thoughts.insert(key.clone());
                                    }
                                    this.selection = None;
                                    this.list.remeasure_items(ix..ix + 1);
                                    cx.notify();
                                }))
                            }),
                    )
                    .when(!collapsed && !empty, |d| {
                        d.child(
                            div().pl_4().border_l_2().border_color(rgb(SURFACE)).italic().text_color(rgb(DIM)).child(self.text(ix, text)),
                        )
                    })
                    .into_any_element()
            }
            ThreadItem::Tool { id, title, status, content, .. } => {
                let open = self.expanded_tools.contains(id);
                let key = id.clone();
                let color = match status.as_str() {
                    "completed" => GREEN,
                    "failed" => RED,
                    "cancelled" => FAINT,
                    _ => ACCENT,
                };
                let mark = match status.as_str() {
                    "completed" => "✓",
                    "failed" | "cancelled" => "×",
                    _ => "…",
                };
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .text_color(rgb(DIM))
                            .child(
                                div()
                                    .id(SharedString::from(format!("tool-{id}")))
                                    .cursor_pointer()
                                    .child(if open { "▾" } else { "▸" })
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if !this.expanded_tools.remove(&key) {
                                            this.expanded_tools.insert(key.clone());
                                        }
                                        this.list.remeasure_items(ix..ix + 1);
                                        cx.notify();
                                    })),
                            )
                            .child(div().text_color(rgb(TEXT)).child(self.text(ix, title)))
                            .child(div().text_color(rgb(color)).child(mark)),
                    )
                    .when(open, |d| {
                        d.child(
                            div().mt_1().p_2().bg(rgb(PANEL)).rounded_md().font_family(MONO).text_size(px(12.)).child(tool_text(content)),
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
                    .border_color(rgb(ORANGE))
                    .child(div().font_weight(FontWeight::BOLD).child(format!("Permission: {title}")));
                match resolved {
                    Some(r) => {
                        let label = if r == "__cancelled__" { "Cancelled".to_string() } else { format!("Answered: {r}") };
                        card = card.child(div().text_color(rgb(DIM)).child(label));
                    }
                    None => {
                        let mut bar = div().flex().gap_2();
                        for o in request["options"].as_array().cloned().unwrap_or_default() {
                            let oid = o["optionId"].as_str().unwrap_or("").to_string();
                            let name = o["name"].as_str().unwrap_or(&oid).to_string();
                            let color = if o["kind"].as_str().is_some_and(|k| k.starts_with("allow")) { GREEN } else { RED };
                            let rid = request_id.clone();
                            bar = bar.child(
                                crate::workspace::button(SharedString::from(format!("{request_id}-{oid}")), name, color)
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        cx.emit(ThreadEvent::Answer { request_id: rid.clone(), option: Some(oid.clone()) })
                                    })),
                            );
                        }
                        card = card.child(bar);
                    }
                }
                card.into_any_element()
            }
            ThreadItem::Elicitation { request, .. } => div()
                .text_color(rgb(DIM))
                .child(format!("Form: {} (forms come in M3)", request["message"].as_str().unwrap_or("")))
                .into_any_element(),
            // CHAT-017: quiet inline notice.
            ThreadItem::Notice { text, notice, .. } => div()
                .flex()
                .gap_2()
                .text_size(px(12.))
                .text_color(rgb(DIM))
                .child(match notice.as_deref() {
                    Some("model") => "◆",
                    Some("effort") => "◔",
                    _ => "ⓘ",
                })
                .child(self.text(ix, text))
                .into_any_element(),
            // CHAT-015
            ThreadItem::Interrupted { .. } => {
                div().text_size(px(12.)).text_color(rgb(DIM)).child("⏹ Interrupted by user").into_any_element()
            }
            // CHAT-016
            ThreadItem::Error { message, .. } => div()
                .flex()
                .gap_2()
                .px_3()
                .py_2()
                .rounded_md()
                .bg(rgb(0x3a2a1e))
                .border_1()
                .border_color(rgb(ORANGE))
                .text_color(rgb(YELLOW))
                .child("⚠")
                .child(self.text(ix, message))
                .into_any_element(),
        };
        div().w_full().px_5().py_2().child(body).into_any_element()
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
                        .bg(rgb(PANEL))
                        .border_1()
                        .border_color(rgb(BORDER))
                        .shadow_md()
                        .child(
                            crate::workspace::button("sel-copy", "Copy", TEXT)
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.copy(&CopySelection, window, cx);
                                    this.popover_hidden = true;
                                    cx.notify();
                                })),
                        )
                        .child(
                            crate::workspace::button("sel-mention", "@ Mention", TEXT)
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
    let ix = ix.min(text.len());
    let a = text[..ix].char_indices().rev().take_while(|(_, c)| is_word(*c)).last().map_or(ix, |(i, _)| i);
    let b = text[ix..].char_indices().find(|(_, c)| !is_word(*c)).map_or(text.len(), |(i, _)| ix + i);
    (a, b)
}

fn tool_text(content: &[Value]) -> String {
    let mut s = String::new();
    for c in content {
        match c["type"].as_str() {
            Some("content") => s.push_str(c["content"]["text"].as_str().unwrap_or("")),
            Some("diff") => s.push_str(&format!(
                "diff {}\n- {}\n+ {}",
                c["path"].as_str().unwrap_or(""),
                c["oldText"].as_str().unwrap_or(""),
                c["newText"].as_str().unwrap_or("")
            )),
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

impl Render for ThreadView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The popover is placed from last frame's text positions; then start a fresh registry.
        let popover = self.render_popover(cx);
        self.registry.clear();
        let weak = cx.entity().downgrade();
        let following = self.list.is_following_tail() || self.list.is_scrolled_to_end() != Some(false);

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
            .when(self.working, |d| d.child(div().px_5().py_1().text_size(px(12.)).text_color(rgb(ACCENT)).child("✦ Working…")))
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
                            .bg(rgb(SURFACE))
                            .border_1()
                            .border_color(rgb(BORDER))
                            .cursor_pointer()
                            .child("↓")
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|this, _, _, cx| this.stick_to_bottom(cx))),
                    ),
                )
            })
            .children(popover)
    }
}
