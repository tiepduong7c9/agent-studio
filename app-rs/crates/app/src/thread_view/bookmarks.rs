//! CHAT-020 reading bookmarks and the CHAT-010 / WIN-014 link menu.
//! Which bookmarks show, their labels, the reading spot and "previous" are
//! `studio_core::bookmarks`; the store lives in the workspace (persisted).

use super::{ThreadEvent, ThreadView};
use gpui::{div, prelude::*, px, rgb, AnyElement, ClipboardItem, Context, ListOffset, MouseButton, Pixels, Point, SharedString, Window};
use std::time::Duration;
use studio_core::bookmarks::{bookmark_label, previous_bookmark, reading_spot, visible_bookmarks, Bookmark, RowBounds, Spot};
use studio_core::session::{now_ms, rel_time};
use studio_core::thread::ThreadItem;
use ui::assets::icon;
use ui::menu::{MenuEvent, MenuItem, OpenMenu};
use ui::theme::*;

/// Pause before offering "Bookmark this spot" (Electron: 0.9 s).
pub const OFFER_DELAY_MS: u64 = 900;

#[derive(Default)]
pub struct BookmarkUi {
    /// The session's stored bookmarks (all), and the ones still matching their message.
    pub stored: Vec<Bookmark>,
    pub visible: Vec<Bookmark>,
    pub offer: Option<Spot>,
    pub offer_gen: u64,
    pub list_open: bool,
}

impl ThreadView {
    /// The workspace's store for this session changed (or a new snapshot).
    pub fn set_bookmarks(&mut self, stored: Vec<Bookmark>, items: &[ThreadItem], cx: &mut Context<Self>) {
        self.marks.stored = stored;
        self.refresh_visible_bookmarks(items);
        cx.notify();
    }

    pub(super) fn refresh_visible_bookmarks(&mut self, items: &[ThreadItem]) {
        self.marks.visible = if self.marks.stored.is_empty() {
            Vec::new()
        } else {
            visible_bookmarks(&self.marks.stored, items).into_iter().cloned().collect()
        };
        if self.marks.visible.is_empty() {
            self.marks.list_open = false;
        }
    }

    pub(super) fn is_bookmarked(&self, id: &str) -> bool {
        self.marks.visible.iter().any(|b| b.item_id == id)
    }

    /// At the bottom (no ↓ button, no bookmark offer): following the tail, or
    /// scrolled to the end. GPUI's `is_scrolled_to_end` is `None` both when
    /// everything fits and when some rows were never measured — always the
    /// case in a big thread — so then the last row's laid-out bounds decide:
    /// never laid out means it isn't on screen.
    pub(super) fn following(&self) -> bool {
        if self.list.is_following_tail() {
            return true;
        }
        if let Some(end) = self.list.is_scrolled_to_end() {
            return end;
        }
        let Some(last) = self.rows.len().checked_sub(1) else { return true };
        let viewport = self.list.viewport_bounds();
        self.list.bounds_for_item(last).is_some_and(|b| b.bottom() <= viewport.bottom() + gpui::px(1.))
    }

    /// The item at the top of the viewport and how far into it (`readingSpot`).
    pub fn reading_spot(&self) -> Option<Spot> {
        let top = self.list.logical_scroll_top();
        let mut rows = Vec::new();
        let mut y = -f64::from(f32::from(top.offset_in_item));
        for ix in top.item_ix..(top.item_ix + 3).min(self.rows.len()) {
            let h = self.list.bounds_for_item(ix).map_or(10_000.0, |b| f64::from(f32::from(b.size.height)));
            rows.push(RowBounds { id: self.rows[ix].item.id().to_string(), top: y, bottom: y + h });
            y += h;
        }
        reading_spot(&rows, 0.0)
    }

    /// Scrolled: hide the offer, and offer again after a pause while scrolled up.
    pub(super) fn on_scrolled(&mut self, cx: &mut Context<Self>) {
        self.marks.offer = None;
        self.marks.offer_gen += 1;
        if self.following() {
            cx.notify();
            return;
        }
        let gen = self.marks.offer_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(OFFER_DELAY_MS)).await;
            let _ = this.update(cx, |this, cx| {
                if this.marks.offer_gen == gen && !this.following() {
                    this.marks.offer = this.reading_spot();
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub fn add_bookmark(&mut self, spot: Spot, cx: &mut Context<Self>) {
        let Some(row) = self.rows.iter().find(|r| r.item.id() == spot.item_id) else { return };
        let label = bookmark_label(&row.item);
        cx.emit(ThreadEvent::AddBookmark(Bookmark { item_id: spot.item_id, offset: spot.offset, label, created_at: now_ms() as i64 }));
    }

    pub fn jump_to(&mut self, b: &Bookmark, cx: &mut Context<Self>) {
        let Some(ix) = self.rows.iter().position(|r| r.item.id() == b.item_id) else { return };
        self.marks.list_open = false;
        self.list.pause_following_tail();
        self.list.set_follow_mode(gpui::FollowMode::Normal);
        self.list.scroll_to(ListOffset { item_ix: ix, offset_in_item: px(b.offset as f32) });
        cx.notify();
    }

    /// The nearest bookmark above the reading position; past the first, the last.
    pub fn jump_to_previous(&mut self, cx: &mut Context<Self>) {
        let spot = self.reading_spot();
        let ids: Vec<&str> = self.rows.iter().map(|r| r.item.id()).collect();
        if let Some(b) = previous_bookmark(&self.marks.visible, &ids, spot.as_ref()).cloned() {
            self.jump_to(&b, cx);
        }
    }

    /// Probe: (offer shown, visible bookmark ids, list open).
    #[cfg(feature = "screenshot")]
    pub fn probe_bookmarks(&self) -> (Option<Spot>, Vec<String>, bool) {
        (self.marks.offer.clone(), self.marks.visible.iter().map(|b| b.item_id.clone()).collect(), self.marks.list_open)
    }

    /// Probe/screenshot: scroll up `px` from the end and fire the offer now.
    #[cfg(feature = "screenshot")]
    pub fn probe_scroll_up(&mut self, by: f32, cx: &mut Context<Self>) {
        self.list.set_follow_mode(gpui::FollowMode::Normal);
        self.list.scroll_by(px(-by));
        self.marks.offer = self.reading_spot();
        cx.notify();
    }

    #[cfg(feature = "screenshot")]
    pub fn probe_open_marks(&mut self, cx: &mut Context<Self>) {
        self.marks.list_open = true;
        cx.notify();
    }

    // ── link menu ──────────────────────────────────────────────────────────

    /// CHAT-010 / WIN-014: right-click on a web link.
    pub(super) fn open_link_menu(&mut self, url: String, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let items = vec![
            MenuItem::action("system", "Open in System Browser").icon("globe"),
            MenuItem::action("window", "Open in New Window").icon("square-arrow-out-up-right"),
            MenuItem::action("copy", "Copy Link").icon("copy"),
        ];
        self.link_menu = Some(OpenMenu::new(items, at, url, window, cx, |this: &mut Self, url, ev, _, cx| {
            this.link_menu = None;
            if let MenuEvent::Chose(id) = ev {
                match id.as_ref() {
                    "system" => cx.open_url(url),
                    "window" => match host::opener::open_in_new_window(url) {
                        Ok(host::opener::NewWindow::Spawned(_)) => {}
                        Ok(host::opener::NewWindow::Fallback) => cx.open_url(url),
                        Err(e) => eprintln!("[thread] {e}"),
                    },
                    "copy" => cx.write_to_clipboard(ClipboardItem::new_string(url.to_string())),
                    _ => {}
                }
                cx.emit(ThreadEvent::LinkAction(id.to_string(), url.to_string()));
            }
            cx.notify();
        }));
        cx.notify();
    }

    /// Probe: the link menu's rows, and choose one.
    #[cfg(feature = "screenshot")]
    pub fn probe_link_menu(&self, cx: &gpui::App) -> Option<(String, Vec<String>)> {
        self.link_menu.as_ref().map(|m| (m.tag.clone(), m.menu.read(cx).labels()))
    }

    #[cfg(feature = "screenshot")]
    pub fn probe_link_choose(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        let Some(m) = self.link_menu.as_ref().map(|m| m.menu.clone()) else { return false };
        m.update(cx, |m, cx| m.choose(id, cx))
    }

    /// Probe: right-click the first web link of the last assistant reply that has one.
    #[cfg(feature = "screenshot")]
    pub fn probe_right_click_link(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<String> {
        use studio_core::markdown::Link;
        for row in (0..self.rows.len()).rev() {
            for (fi, f) in self.fragments(row).iter().enumerate() {
                let url = f.text.char_indices().find_map(|(i, _)| match f.link_at(i) {
                    Some(Link::Url(u)) if u.starts_with("http") => Some((i, u)),
                    _ => None,
                });
                if let Some((off, u)) = url {
                    let p = self
                        .registry
                        .position_of(ui::FragKey { row, frag: fi }, off)
                        .map(|(p, _)| p)
                        .unwrap_or(gpui::point(px(780.), px(160.)));
                    self.open_link_menu(u.clone(), p, window, cx);
                    return Some(u);
                }
            }
        }
        None
    }

    // ── rendering ──────────────────────────────────────────────────────────

    /// The floating pills above the composer: "Bookmark this spot" /
    /// "Bookmarked", and the count pill with its list.
    pub(super) fn render_bookmark_float(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let following = self.following();
        let offer = self.marks.offer.clone().filter(|_| !following);
        if offer.is_none() && self.marks.visible.is_empty() {
            return None;
        }
        let pill = |id: &'static str| {
            div()
                .id(id)
                .flex()
                .items_center()
                .gap_1()
                .px_2()
                .py(px(3.))
                .rounded_full()
                .bg(rgb(SURFACE()))
                .border_1()
                .border_color(rgb(BORDER()))
                .text_size(px(12.))
                .cursor_pointer()
                .hover(|d| d.border_color(rgb(ACCENT())))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        let mut row = div().flex().items_center().gap_2();
        if let Some(spot) = offer {
            let marked = self.is_bookmarked(&spot.item_id);
            let id = spot.item_id.clone();
            row = row.child(if marked {
                pill("bm-offer")
                    .text_color(rgb(ACCENT()))
                    .child(icon("bookmark-check", px(13.), rgb(ACCENT())))
                    .child("Bookmarked")
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(ThreadEvent::RemoveBookmark(id.clone()))))
            } else {
                pill("bm-offer")
                    .child(icon("bookmark-plus", px(13.), rgb(TEXT())))
                    .child("Bookmark this spot")
                    .on_click(cx.listener(move |this, _, _, cx| this.add_bookmark(spot.clone(), cx)))
            });
        }
        if !self.marks.visible.is_empty() {
            let n = self.marks.visible.len();
            let list = self.marks.list_open.then(|| self.render_bookmark_list(cx));
            row = row.child(
                div()
                    .relative()
                    .flex()
                    .child(
                        pill("bm-prev")
                            .rounded_r_none()
                            .child(icon("bookmark", px(13.), rgb(TEXT())))
                            .child(n.to_string())
                            .on_click(cx.listener(|this, _, _, cx| this.jump_to_previous(cx))),
                    )
                    .child(
                        pill("bm-more")
                            .rounded_l_none()
                            .when(self.marks.list_open, |d| d.bg(rgb(BORDER())))
                            .child(icon("chevron-down", px(13.), rgb(TEXT())))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.marks.list_open = !this.marks.list_open;
                                cx.notify();
                            })),
                    )
                    .children(list),
            );
        }
        Some(div().absolute().bottom_3().left_0().right_0().flex().justify_center().child(row).into_any_element())
    }

    fn render_bookmark_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let now = now_ms();
        let rows = self.marks.visible.clone().into_iter().enumerate().map(|(i, b)| {
            let (b2, id) = (b.clone(), b.item_id.clone());
            div()
                .id(SharedString::from(format!("bm-row-{i}")))
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py(px(4.))
                .rounded_sm()
                .cursor_pointer()
                .hover(|d| d.bg(rgb(SURFACE())))
                .child(icon("bookmark", px(12.), rgb(DIM())))
                .child(div().flex_1().min_w_0().truncate().child(b.label.clone()))
                .child(div().flex_none().text_size(px(11.)).text_color(rgb(FAINT())).child(rel_time(Some(b.created_at as f64), now)))
                .child(
                    div()
                        .id(SharedString::from(format!("bm-x-{i}")))
                        .flex_none()
                        .child(icon("x", px(12.), rgb(DIM())))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(ThreadEvent::RemoveBookmark(id.clone())))),
                )
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| this.jump_to(&b2, cx)))
        });
        div()
            .id("bm-list")
            .absolute()
            .bottom(px(30.))
            .right_0()
            .w(px(340.))
            .p_1()
            .flex()
            .flex_col()
            .rounded_md()
            .bg(rgb(PANEL()))
            .border_1()
            .border_color(rgb(BORDER()))
            .shadow_lg()
            .text_size(px(12.5))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.marks.list_open = false;
                cx.notify();
            }))
            .child(div().px_2().py_1().text_size(px(11.)).text_color(rgb(FAINT())).child("Bookmarks"))
            .children(rows)
            .into_any_element()
    }
}
