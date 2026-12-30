//! P2-M4: the sessions board (BOARD-001…013) drawn over the chat and the
//! roster, its title-bar search and filters (WIN-008, BOARD-008/009), the
//! pinned strip with offline pins (BOARD-011/012, PREF-002), the unread flag
//! (BOARD-013, COMP-008) and the activity bar (NAV-002: board button + badge,
//! the theme placeholder, the gear). The logic is `studio_core::board`; this
//! file keeps the state and draws it.

use crate::chrome::{rename_field, RenameAt};
use crate::workspace::Workspace;
use gpui::{
    canvas, div, prelude::*, px, rgb, rgba, AnyElement, Context, Entity, FontWeight, MouseButton, MouseDownEvent, Pixels, SharedString,
    Subscription, Window,
};
use gpui_component::input::{Escape, InputEvent, Textarea, TextareaState};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;
use studio_core::board::{
    board_button_title, board_filters, board_model, fit_count, idle_split, pinned_metas, pins_limit, BoardInput, Capture, CardView, Column,
    Filter, HostMenuItem, OfflinePin, PinView, PIN_GAP, PIN_W,
};
use studio_core::session::{now_ms, Lane};
use ui::assets::icon;
use ui::menu::{MenuEvent, MenuItem, OpenMenu};
use ui::theme::*;

/// The activity bar's width (NAV-001: 48 px).
pub const ACTIVITY_W: f32 = 48.;
const COL_MIN: f32 = 200.;
const COL_MAX: f32 = 320.;
const COL_GAP: f32 = 14.;
const BOARD_PAD: f32 = 20.;
/// The "Connect host…" button at the end of the columns.
const CONNECT_W: f32 = 130.;

#[derive(Default)]
pub struct Board {
    pub open: bool,
    /// Kept while the app runs (BOARD-008/009).
    pub filter: Filter,
    pub query: String,
    pub search: Option<Entity<TextareaState>>,
    _search_sub: Option<Subscription>,
    /// Columns showing all their idle cards (by host key), until the board closes.
    pub show_all_idle: HashSet<String>,
    pub pins_expanded: bool,
    /// The pinned row's width, measured at paint (BOARD-011).
    pub pins_width: Rc<Cell<f32>>,
    tick_gen: u64,
    /// What the last frame drew (probe).
    pub last: Option<studio_core::board::BoardModel>,
    /// Cards drawn per column / pins drawn in the last frame (probe).
    pub drawn: HashMap<String, Vec<String>>,
    pub pins_drawn: usize,
    /// Capture badges drawn / captured per card in the last frame (probe, BOARD-005).
    pub fit: HashMap<String, (usize, usize)>,
}

fn host_key(h: Option<&str>) -> String {
    h.unwrap_or("local").to_string()
}

fn tip(text: String) -> impl Fn(&mut Window, &mut gpui::App) -> gpui::AnyView {
    move |_, cx| cx.new(|_| crate::chrome::Tip(text.clone().into())).into()
}

fn status_color(cls: &str) -> u32 {
    match cls {
        "needs" => mix(LANE_NEEDS, TEXT(), 0.72),
        "running" => mix(LANE_RUNNING, TEXT(), 0.85),
        "done" => mix(LANE_DONE, TEXT(), 0.8),
        "scheduled" => mix(LANE_SCHEDULED, TEXT(), 0.8),
        "snoozed" => mix(LANE_NEEDS, DIM(), 0.35),
        _ => DIM(),
    }
}

fn lane_color(l: Lane) -> u32 {
    match l {
        Lane::Needs => LANE_NEEDS,
        Lane::Running => LANE_RUNNING,
        Lane::Scheduled => LANE_SCHEDULED,
        Lane::Idle => FAINT(),
    }
}

/// A text's width as laid out (badge "fit", BOARD-005).
fn text_width(window: &Window, text: &str, size: f32, mono: bool) -> f64 {
    let mut font = window.text_style().font();
    if mono {
        font.family = ui::markdown_view::MONO.into();
    }
    let run = gpui::TextRun { len: text.len(), font, color: gpui::black(), background_color: None, underline: None, strikethrough: None };
    f64::from(f32::from(window.text_system().layout_line(text, px(size), &[run], None).width))
}

impl Workspace {
    // ── state ────────────────────────────────────────────────────────────────

    /// NAV-009 / BOARD-001: Ctrl/Cmd+Space, the activity bar, the roster row,
    /// the palette.
    pub(crate) fn toggle_board(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.board.open {
            self.close_board(window, cx);
        } else {
            self.open_board(window, cx);
        }
    }

    pub(crate) fn open_board(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.board.open {
            return;
        }
        self.board.open = true;
        self.chrome.menu = None;
        self.chrome.renaming = None;
        // The chat on screen stops being viewed (NAV-018): stamp it leaving.
        if let Some(s) = self.selected.clone() {
            self.roster.prefs.stamp_viewed(&s, now_ms() as i64);
            self.save_prefs_soon(cx);
        }
        let query = self.board.query.clone();
        let input = self
            .board
            .search
            .get_or_insert_with(|| {
                cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 1).placeholder("Search sessions, projects, hosts"))
            })
            .clone();
        input.update(cx, |s, cx| {
            if s.value() != query.as_str() {
                s.set_value(query.clone(), window, cx);
            }
            s.focus(window, cx);
        });
        self.board._search_sub = Some(cx.subscribe(&input, |this: &mut Self, inp, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                this.board.query = inp.read(cx).value().to_string();
                cx.notify();
            }
        }));
        self.start_board_tick(cx);
        // GIT-011: the cards' worktree chips (probed now, then every minute).
        self.start_git_refresh(cx);
        cx.notify();
    }

    pub(crate) fn close_board(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.board.open {
            return;
        }
        self.board.open = false;
        self.board.show_all_idle.clear();
        self.board.pins_expanded = false;
        self.board.tick_gen += 1;
        self.board._search_sub = None;
        // Back on the chat: it is viewed again (NAV-018).
        self.roster_on_view(None, cx);
        self.composer_focus(window, cx);
        cx.notify();
    }

    /// Escape on the board: clear the search first, then close (BOARD-001).
    pub(crate) fn board_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.board.query.is_empty() {
            self.board.query.clear();
            if let Some(s) = self.board.search.clone() {
                s.update(cx, |s, cx| s.set_value(String::new(), window, cx));
            }
            cx.notify();
        } else {
            self.close_board(window, cx);
        }
    }

    /// Relative times age while the board stays open (every 30 s).
    fn start_board_tick(&mut self, cx: &mut Context<Self>) {
        self.board.tick_gen += 1;
        let gen = self.board.tick_gen;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(30)).await;
            let go = this.update(cx, |this, cx| {
                let on = this.board.open && this.board.tick_gen == gen;
                if on {
                    cx.notify();
                }
                on
            });
            if !matches!(go, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    pub(crate) fn set_board_filter(&mut self, f: Filter, cx: &mut Context<Self>) {
        self.board.filter = f;
        cx.notify();
    }

    /// BOARD-012: Pin / Unpin (session menu, title bar button, pin tile menu).
    pub(crate) fn toggle_pin(&mut self, sid: &str, cx: &mut Context<Self>) {
        self.roster.prefs.toggle_pin(sid);
        self.remember_pinned();
        self.save_prefs_soon(cx);
        cx.notify();
    }

    /// BOARD-013: Mark as unread / Mark as read.
    pub(crate) fn toggle_unread(&mut self, sid: &str, cx: &mut Context<Self>) {
        self.roster.prefs.toggle_unread(sid);
        self.save_prefs_soon(cx);
        cx.notify();
    }

    /// COMP-008: sending a prompt clears the session's unread flag.
    pub(crate) fn clear_unread_on_send(&mut self, sid: &str, cx: &mut Context<Self>) {
        if self.roster.prefs.is_unread(sid) {
            self.toggle_unread(sid, cx);
        }
    }

    /// PREF-002: cache name / cwd / host of the pinned live sessions; true when changed.
    pub(crate) fn remember_pinned(&mut self) -> bool {
        let metas = pinned_metas(&self.sessions, &self.roster.prefs.pinned());
        self.roster.prefs.remember_pinned(&metas)
    }

    /// The remote hosts the board knows: the SSH hosts of the Hub (P3-M2; not
    /// the ones disconnected on purpose) with their transport status, plus the
    /// hosts of pins cached on one (offline when not connected). The columns'
    /// host actions come with P3-M3.
    fn board_hosts(&self) -> (Vec<String>, HashMap<String, String>) {
        let mut hosts: Vec<String> =
            self.roster.prefs.pinned_meta().values().filter_map(|m| m.host.clone()).filter(|h| !h.is_empty()).collect();
        let live: Vec<(&String, studio_core::remote::RemoteState)> = self
            .hosts
            .remotes
            .iter()
            .filter(|(_, r)| r.state != studio_core::remote::RemoteState::Off)
            .map(|(id, r)| (id, r.state))
            .collect();
        hosts.extend(live.iter().map(|(id, _)| (*id).clone()));
        hosts.sort();
        hosts.dedup();
        let status = hosts
            .iter()
            .map(|h| {
                let s = live.iter().find(|(id, _)| *id == h).map_or("lost", |(_, st)| studio_core::remote::gate_status(*st));
                (format!("ssh:{h}"), s.to_string())
            })
            .collect();
        (hosts, status)
    }

    pub(crate) fn board_input(&self) -> BoardInput {
        let (remote_hosts, engine_status) = self.board_hosts();
        BoardInput {
            sessions: self.sessions.clone(),
            attention: self.roster.attention.clone(),
            chars: self.roster.chars.clone(),
            pinned: self.roster.prefs.pinned(),
            pinned_meta: self.roster.prefs.pinned_meta(),
            unread: self.roster.prefs.unread(),
            remote_hosts,
            engine_status,
            filter: self.board.filter,
            query: self.board.query.clone(),
            captures: self.links.captures(),
            current: self.selected.clone(),
            busy: self.chrome.busy.iter().map(|(k, v)| (k.clone(), v.to_string())).collect(),
        }
    }

    /// ROSTER-014 / NAV-002: sessions needing you (snoozed left out).
    pub(crate) fn needs_count(&self) -> usize {
        self.roster.attention.needs_you_list(&self.sessions).len()
    }

    /// BOARD-007 "Later".
    fn snooze(&mut self, sid: &str, cx: &mut Context<Self>) {
        self.roster.attention.snooze(sid);
        cx.notify();
    }

    /// BOARD-010: New session on a host (the palette's targets, scoped).
    fn new_session_on(&mut self, host: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_palette_targets(Some(host), window, cx);
    }

    fn open_host_menu(&mut self, col: &Column, at: gpui::Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let items = col
            .menu
            .iter()
            .map(|m| match m {
                HostMenuItem::Separator { .. } => MenuItem::Separator,
                HostMenuItem::Item { label, enabled } => {
                    let item = MenuItem::action(label.to_string(), label.to_string()).enabled(enabled.unwrap_or(true));
                    // Disconnect / Reconnect / Forget host need SSH (Phase 3).
                    if *label == "New session here" {
                        item
                    } else {
                        item.enabled(false).description(Some("SSH hosts: Phase 3"))
                    }
                }
            })
            .collect();
        let tag = format!("host:{}", host_key(col.host.as_deref()));
        self.chrome.menu = Some(OpenMenu::new(items, at, tag, window, cx, |this: &mut Self, tag, ev, window, cx| {
            this.chrome.menu = None;
            if let MenuEvent::Chose(id) = ev {
                if id == "New session here" {
                    let h = tag.strip_prefix("host:").filter(|h| *h != "local").map(str::to_string);
                    this.new_session_on(h, window, cx);
                }
            }
            cx.notify();
        }));
        cx.notify();
    }

    /// An offline pin tile's menu: Unpin only.
    fn open_offline_pin_menu(&mut self, sid: String, at: gpui::Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let items = vec![MenuItem::action("unpin", "Unpin")];
        self.chrome.menu = Some(OpenMenu::new(items, at, format!("offline-pin:{sid}"), window, cx, |this: &mut Self, tag, ev, _, cx| {
            this.chrome.menu = None;
            if let (MenuEvent::Chose(_), Some(sid)) = (ev, tag.strip_prefix("offline-pin:")) {
                this.toggle_pin(sid, cx);
            }
            cx.notify();
        }));
        cx.notify();
    }

    // ── rendering ────────────────────────────────────────────────────────────

    /// NAV-002: the activity bar — board button with its badge, the theme
    /// button (THEME-001), the gear (NAV-004).
    pub(crate) fn render_activity_bar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let n = self.needs_count();
        let open = self.board.open;
        let item =
            |id: &'static str| div().id(id).relative().w(px(ACTIVITY_W)).h(px(44.)).flex().items_center().justify_center().cursor_pointer();
        let board = item("board-button")
            .children(self.roster.hit("board-button".into()))
            .when(open, |d| d.border_l_2().border_color(rgb(TEXT())))
            .tooltip(tip(board_button_title(open, n)))
            .child(icon("square-kanban", px(22.), rgb(if open { TEXT() } else { DIM() })))
            .when(n > 0, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(5.))
                        .right(px(6.))
                        .min_w(px(16.))
                        .h(px(16.))
                        .px(px(4.))
                        .rounded_full()
                        .bg(rgb(LANE_NEEDS))
                        .text_color(rgb(ON_ACCENT()))
                        .text_size(px(10.))
                        .font_weight(FontWeight::BOLD)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(n.to_string()),
                )
            })
            .on_click(cx.listener(|this, _, window, cx| this.toggle_board(window, cx)));
        let gear_open = self.chrome.menu.as_ref().is_some_and(|m| m.tag == "gear");
        // THEME-001: the theme menu opens beside the button.
        let theme_open = self.chrome.menu.as_ref().is_some_and(|m| m.tag == "theme");
        let theme = item("theme-button")
            .children(self.roster.hit("theme-button".into()))
            .tooltip(tip("Select Color Theme".into()))
            .child(icon("palette", px(22.), rgb(if theme_open { TEXT() } else { DIM() })))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_theme_menu(gpui::point(px(ACTIVITY_W + 4.), ev.position.y - px(16.)), window, cx);
                }),
            );
        let gear = item("gear")
            .children(self.roster.hit("gear".into()))
            .tooltip(tip("Manage".into()))
            .child(icon("settings", px(22.), rgb(if gear_open { TEXT() } else { DIM() })))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    // Beside the gear, bottom-aligned with it.
                    this.open_gear_menu(gpui::point(px(ACTIVITY_W + 4.), ev.position.y + px(16.)), window, cx);
                }),
            );
        div()
            .id("activity-bar")
            .flex()
            .flex_col()
            .flex_none()
            .w(px(ACTIVITY_W))
            .h_full()
            .bg(rgb(PANEL()))
            .border_r_1()
            .border_color(rgb(SURFACE()))
            .child(board)
            .child(div().mx_3().my_1().h(px(1.)).bg(rgb(SURFACE())))
            .child(div().flex_1())
            .child(theme)
            .child(gear)
            .child(div().h(px(6.)))
            .into_any_element()
    }

    /// WIN-008: the board's title-bar search box.
    pub(crate) fn render_board_search(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(input) = self.board.search.clone() else { return div().into_any_element() };
        let has = !self.board.query.is_empty();
        div()
            .id("board-search")
            .relative()
            .children(self.roster.hit("board-search".into()))
            .key_context("BoardSearch")
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                cx.stop_propagation();
                this.board_escape(window, cx);
            }))
            .flex()
            .items_center()
            .gap_2()
            .w(px(420.))
            .max_w_full()
            .px_2()
            .py(px(3.))
            .rounded_md()
            .bg(rgb(SURFACE()))
            .border_1()
            .border_color(rgb(BORDER()))
            .child(icon("search", px(13.), rgb(DIM())))
            .child(div().flex_1().min_w_0().child(Textarea::new(&input).appearance(false)))
            .when(has, |d| {
                d.child(
                    div()
                        .id("board-search-clear")
                        .cursor_pointer()
                        .tooltip(tip("Clear".into()))
                        .child(icon("x", px(12.), rgb(DIM())))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.board.query.clear();
                            if let Some(s) = this.board.search.clone() {
                                s.update(cx, |s, cx| {
                                    s.set_value(String::new(), window, cx);
                                    s.focus(window, cx);
                                });
                            }
                            cx.notify();
                        })),
                )
            })
            .into_any_element()
    }

    /// BOARD-008: All / Active only / Needs me with live counts.
    pub(crate) fn render_board_filters(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let tabs = board_filters(&self.sessions, &self.roster.attention);
        let mut row = div().flex().items_center().gap(px(2.)).p(px(2.)).rounded_md().bg(rgb(SURFACE()));
        for t in tabs {
            let on = t.key == self.board.filter;
            let key = match t.key {
                Filter::All => "all",
                Filter::Active => "active",
                Filter::Needs => "needs",
            };
            let f = t.key;
            row = row.child(
                div()
                    .id(SharedString::from(format!("board-filter-{key}")))
                    .relative()
                    .children(self.roster.hit(format!("board-filter-{key}")))
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py(px(2.))
                    .rounded_sm()
                    .cursor_pointer()
                    .text_size(px(12.))
                    .when(on, |d| d.bg(rgb(BG())).text_color(rgb(TEXT())))
                    .when(!on, |d| d.text_color(rgb(DIM())).hover(|d| d.text_color(rgb(TEXT()))))
                    .child(t.label)
                    .when_some(t.count, |d, n| {
                        let c = if f == Filter::Needs { LANE_NEEDS } else { LANE_RUNNING };
                        d.child(
                            div()
                                .px(px(5.))
                                .rounded(px(8.))
                                .text_size(px(10.5))
                                .bg(rgba((c << 8) | 0x33))
                                .text_color(rgb(mix(c, TEXT(), 0.7)))
                                .child(n.to_string()),
                        )
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.set_board_filter(f, cx))),
            );
        }
        row.into_any_element()
    }

    /// BOARD-001…013: the board over the chat and the roster.
    pub(crate) fn render_board(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let model = board_model(&self.board_input(), now_ms());
        self.board.drawn.clear();
        self.board.pins_drawn = 0;
        let vw = f32::from(window.viewport_size().width) - ACTIVITY_W - 2. * BOARD_PAD;
        let n = model.columns.len() as f32;
        let col_w = ((vw - CONNECT_W - COL_GAP * n) / n).clamp(COL_MIN, COL_MAX);
        let pins = (model.pin_total > 0).then(|| self.render_pins(&model.pins, &model.offline_pins, model.pin_total, window, cx));
        let mut cols =
            div().id("board-columns").flex().items_start().gap(px(COL_GAP)).flex_1().min_h_0().px(px(BOARD_PAD)).py_4().overflow_x_scroll();
        for col in &model.columns {
            cols = cols.child(self.render_column(col, model.searching, col_w, window, cx));
        }
        cols = cols.child(
            div()
                .id("board-connect")
                .flex_none()
                .w(px(CONNECT_W))
                .flex()
                .items_center()
                .justify_center()
                .gap_1()
                .py_2()
                .rounded_md()
                .border_1()
                .border_color(rgb(SURFACE()))
                .text_size(px(12.))
                .text_color(rgb(FAINT()))
                .tooltip(tip("SSH hosts come with Phase 3".into()))
                .child(icon("plus", px(12.), rgb(FAINT())))
                .child("Connect host…"),
        );
        self.board.last = Some(model);
        div()
            .id("board")
            .key_context("Board")
            .on_action(cx.listener(|this, _: &crate::BoardEscape, window, cx| this.board_escape(window, cx)))
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(rgb(if ui::theme::palette().dark { mix(0x000000, BG(), 0.22) } else { PANEL() }))
            .children(pins)
            .child(cols)
            .into_any_element()
    }

    fn render_column(&mut self, col: &Column, searching: bool, col_w: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let hk = host_key(col.host.as_deref());
        let active = col.cards.iter().filter(|c| c.lane != Lane::Idle).count();
        let idle = col.cards.len() - active;
        let split = idle_split(active, idle, searching, self.board.show_all_idle.contains(&hk));
        let offline = col.state == "offline";
        let dot = match col.state {
            "offline" => FAINT(),
            "reconnecting" => YELLOW(),
            _ => LANE_DONE,
        };
        let col_menu = col.clone();
        let head = div()
            .flex()
            .items_center()
            .gap(px(7.))
            .px_1()
            .child(icon(if col.host.is_some() { "server" } else { "monitor" }, px(14.), rgb(DIM())))
            .child(
                div()
                    .id(SharedString::from(format!("col-name-{hk}")))
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .tooltip(tip(col.tooltip.clone()))
                    .child(col.label.clone()),
            )
            .child(
                div()
                    .id(SharedString::from(format!("col-dot-{hk}")))
                    .size(px(7.))
                    .rounded_full()
                    .bg(rgb(dot))
                    .tooltip(tip(col.dot_title.to_string())),
            )
            .child(div().text_size(px(11.5)).text_color(rgb(DIM())).child(col.total.to_string()))
            .child(div().flex_1())
            .child(
                div()
                    .id(SharedString::from(format!("col-menu-{hk}")))
                    .relative()
                    .children(self.roster.hit(format!("col-menu-{hk}")))
                    .size(px(22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(SURFACE())))
                    .tooltip(tip("Host actions".into()))
                    .child(icon("ellipsis", px(15.), rgb(DIM())))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.open_host_menu(&col_menu, gpui::point(ev.position.x - px(10.), ev.position.y + px(12.)), window, cx);
                        }),
                    ),
            );
        let mut cards =
            div().id(SharedString::from(format!("col-cards-{hk}"))).flex().flex_col().gap(px(8.)).min_h_0().overflow_y_scroll().pb_2();
        let mut drawn = Vec::new();
        let shown: Vec<&CardView> = col
            .cards
            .iter()
            .filter(|c| c.lane != Lane::Idle)
            .chain(col.cards.iter().filter(|c| c.lane == Lane::Idle).take(split.shown))
            .collect();
        for c in shown {
            drawn.push(c.id.clone());
            cards = cards.child(self.render_board_card(c, col_w, window, cx));
        }
        self.board.drawn.insert(hk.clone(), drawn);
        if let Some(t) = col.empty_text {
            cards = cards.child(div().px_1().py_2().text_size(px(12.)).text_color(rgb(DIM())).child(t));
        }
        let more_btn = |id: String, text: String| {
            div()
                .id(SharedString::from(id.clone()))
                .relative()
                .children(self.roster.hit(id))
                .px_1()
                .py(px(2.))
                .text_size(px(12.))
                .text_color(rgb(ACCENT()))
                .cursor_pointer()
                .hover(|d| d.text_color(rgb(TEXT())))
                .child(text)
        };
        if split.hidden > 0 {
            let k = hk.clone();
            cards = cards.child(more_btn(format!("col-more-{hk}"), format!("Show {} more idle", split.hidden)).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.board.show_all_idle.insert(k.clone());
                    cx.notify();
                },
            )));
        }
        if split.show_less {
            let k = hk.clone();
            cards = cards.child(more_btn(format!("col-less-{hk}"), "Show less".into()).on_click(cx.listener(move |this, _, _, cx| {
                this.board.show_all_idle.remove(&k);
                cx.notify();
            })));
        }
        let footer = if col.footer.kind == "reconnect" {
            div()
                .id(SharedString::from(format!("col-reconnect-{hk}")))
                .px_2()
                .py_1()
                .rounded_md()
                .border_1()
                .border_color(rgb(SURFACE()))
                .text_size(px(12.))
                .text_color(rgb(FAINT()))
                .tooltip(tip("SSH hosts come with Phase 3".into()))
                .child(col.footer.text.clone())
        } else {
            let enabled = col.footer.enabled.unwrap_or(true);
            let h = col.host.clone();
            div()
                .id(SharedString::from(format!("col-new-{hk}")))
                .relative()
                .children(self.roster.hit(format!("col-new-{hk}")))
                .px_2()
                .py_1()
                .rounded_md()
                .text_size(px(12.))
                .text_color(rgb(if enabled { DIM() } else { FAINT() }))
                .when(enabled, |d| {
                    d.cursor_pointer()
                        .hover(|d| d.bg(rgb(SURFACE())).text_color(rgb(TEXT())))
                        .on_click(cx.listener(move |this, _, window, cx| this.new_session_on(h.clone(), window, cx)))
                })
                .child(col.footer.text.clone())
        };
        div()
            .id(SharedString::from(format!("col-{hk}")))
            .flex()
            .flex_col()
            .gap(px(6.))
            .flex_none()
            .w(px(col_w))
            .max_h_full()
            .min_h_0()
            .when(offline, |d| d.opacity(0.7))
            .child(head)
            .child(div().px_1().text_size(px(11.5)).text_color(rgb(DIM())).child(col.summary.clone()))
            .child(cards)
            .child(footer)
            .into_any_element()
    }

    fn render_board_card(&mut self, c: &CardView, col_w: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let character = self.roster.chars.session_character(&c.id);
        let asking_bg = mix(LANE_NEEDS, BG(), 0.1);
        let border = if c.current {
            ACCENT()
        } else if c.asking {
            mix(LANE_NEEDS, BG(), 0.55)
        } else {
            mix(TEXT(), BG(), 0.13)
        };
        let renaming = self.chrome.renaming.as_ref().filter(|r| r.sid == c.id && r.origin == RenameAt::Board);
        let title: AnyElement = match renaming {
            Some(r) => rename_field(r, px(col_w - 90.), cx),
            None => div()
                .id(SharedString::from(format!("bcard-title-{}", c.id)))
                .flex_1()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .tooltip(tip(c.tooltip.clone()))
                .child(crate::roster::title_text(&c.title, window))
                .into_any_element(),
        };
        let mut line = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(ui::avatar::still(character.animal(), 22.))
            .when(c.unread, |d| {
                d.child(div().id(SharedString::from(format!("bcard-unread-{}", c.id))).tooltip(tip("Marked unread".into())).child(icon(
                    "mail",
                    px(12.),
                    rgb(ACCENT()),
                )))
            })
            .when(c.pinned, |d| {
                d.child(div().id(SharedString::from(format!("bcard-pin-{}", c.id))).tooltip(tip("Pinned".into())).child(icon(
                    "pin",
                    px(12.),
                    rgb(DIM()),
                )))
            })
            .child(title);
        if c.controller {
            line = line.child(crate::tasks::controller_badge(format!("bcard-ctl-{}", c.id)));
        }
        if let Some(s) = &c.schedule {
            line = line.child(div().id(SharedString::from(format!("bcard-alarm-{}", c.id))).tooltip(tip(s.clone())).child(icon(
                "alarm-clock",
                px(13.),
                rgb(LANE_SCHEDULED),
            )));
        }
        // The chip and as many capture badges as fit, then "+N" (BOARD-005).
        let badges = (!c.chip.is_empty() || !c.captures.is_empty()).then(|| {
            let chip_w = if c.chip.is_empty() { 0. } else { text_width(window, &c.chip, 11., false) + 12. + 5. };
            let widths: Vec<f64> = c.captures.iter().map(|l| text_width(window, l, 10.5, true) + 12.).collect();
            let more_w = text_width(window, &format!("+{}", c.captures.len()), 10.5, true) + 12.;
            let avail = f64::from(col_w) - 26. - chip_w;
            let k = fit_count(&widths, 5., more_w, avail);
            let mut row = div().flex().items_center().gap(px(5.)).overflow_hidden();
            if !c.chip.is_empty() {
                row = row.child(
                    div()
                        .flex_none()
                        .px(px(6.))
                        .rounded_sm()
                        .bg(rgb(SURFACE()))
                        .text_size(px(11.))
                        .text_color(rgb(DIM()))
                        .child(c.chip.clone()),
                );
            }
            let caps: Vec<Capture> = self.links.store.captures_by_sid.get(&c.id).cloned().unwrap_or_default();
            self.board.fit.insert(c.id.clone(), (k.min(caps.len()), caps.len()));
            // TAG-006: a badge opens its URL in a new browser window (the card stays shut).
            for (i, cap) in caps.iter().take(k).enumerate() {
                let (key, url) = (format!("bcard-badge-{}-{i}", c.id), cap.url.clone());
                row = row.child(
                    crate::links::badge_el(SharedString::from(key.clone()), &cap.label, &cap.kind)
                        .children(self.roster.hit(key))
                        .tooltip(tip(cap.url.clone()))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_link("window", &url, cx);
                        })),
                );
            }
            if k < caps.len() {
                let rest: Vec<String> = caps[k..].iter().map(|c| c.label.clone()).collect();
                row = row.child(crate::links::more_el(
                    SharedString::from(format!("bcard-more-{}", c.id)),
                    &format!("+{}", caps.len() - k),
                    rest.join(", "),
                ));
            }
            row
        });
        // GIT-011: a linked worktree's repo, braced after the folder.
        let host = self.sessions.iter().find(|m| m.id == c.id).and_then(|m| m.host.clone());
        let chip = self.worktree_chip_for(&c.cwd, host.as_deref()).map(|w| {
            div()
                .id(SharedString::from(format!("bcard-wt-{}", c.id)))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(2.))
                .text_color(rgb(FAINT()))
                .tooltip(tip(w.title.clone()))
                .child("(")
                .child(icon("git-branch", px(11.), rgb(FAINT())))
                .child(div().max_w(px(110.)).truncate().text_color(rgb(DIM())).child(w.repo.clone()))
                .child(")")
        });
        let project = div()
            .flex()
            .items_center()
            .gap_1()
            .min_w_0()
            .child(
                div()
                    .id(SharedString::from(format!("bcard-proj-{}", c.id)))
                    .flex()
                    .items_center()
                    .gap_1()
                    .min_w_0()
                    .tooltip(tip(c.cwd.clone()))
                    .child(icon("folder", px(12.), rgb(DIM())))
                    .child(div().min_w_0().truncate().child(c.project.clone())),
            )
            .children(chip);
        let pulse = (c.status.as_ref().is_some_and(|s| s.cls == "running")).then(|| self.roster_pulse()).flatten();
        let meta: Vec<AnyElement> = match (&c.status, &c.idle_text) {
            (Some(s), _) => vec![
                div().flex().text_size(px(11.5)).text_color(rgb(DIM())).child(project).into_any_element(),
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(11.5))
                    .child(ui::avatar::status_dot(7., if s.cls == "busy" { DIM() } else { status_color(s.cls) }, pulse, None))
                    .child(div().flex_1().min_w_0().truncate().text_color(rgb(status_color(s.cls))).child(s.text.clone()))
                    .child(div().flex_none().text_color(rgb(FAINT())).child(c.time.clone()))
                    .into_any_element(),
            ],
            (None, Some(t)) => vec![div()
                .flex()
                .items_center()
                .gap_2()
                .text_size(px(11.5))
                .text_color(rgb(DIM()))
                .child(div().flex_1().min_w_0().child(project))
                .child(div().flex_none().text_color(rgb(FAINT())).child(t.clone()))
                .into_any_element()],
            _ => Vec::new(),
        };
        let (sid, sid_menu, sid_later, sid_review) = (c.id.clone(), c.id.clone(), c.id.clone(), c.id.clone());
        let actions = c.asking.then(|| {
            div()
                .flex()
                .gap(px(6.))
                .pt_1()
                .child(
                    div()
                        .id(SharedString::from(format!("review-{}", c.id)))
                        .relative()
                        .children(self.roster.hit(format!("review-{}", c.id)))
                        .px_2()
                        .py(px(1.))
                        .rounded_md()
                        .bg(rgb(BUTTON()))
                        .text_color(rgb(ON_ACCENT()))
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .cursor_pointer()
                        .child("Review")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.select(sid_review.clone(), window, cx);
                        })),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("later-{}", c.id)))
                        .relative()
                        .children(self.roster.hit(format!("later-{}", c.id)))
                        .px_2()
                        .py(px(1.))
                        .rounded_md()
                        .border_1()
                        .border_color(rgb(BORDER()))
                        .text_size(px(12.))
                        .cursor_pointer()
                        .tooltip(tip("Snooze — drop it from Needs me until it asks again".into()))
                        .child("Later")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.snooze(&sid_later, cx);
                        })),
                )
        });
        // The card's body opens the session; Review / Later sit beside it (not
        // inside its click target), in the same frame.
        let body = div()
            .id(SharedString::from(format!("bcard-body-{}", c.id)))
            .flex()
            .flex_col()
            .gap(px(5.))
            .cursor_pointer()
            .child(line)
            .children(badges)
            .children(meta)
            .on_click(cx.listener(move |this, _, window, cx| {
                if this.chrome.renaming.is_none() {
                    this.select(sid.clone(), window, cx);
                }
            }));
        div()
            .id(SharedString::from(format!("bcard-{}", c.id)))
            .relative()
            .children(self.roster.hit(format!("bcard-{}", c.id)))
            .flex()
            .flex_col()
            .gap(px(5.))
            .flex_none()
            .px(px(12.))
            .py(px(10.))
            .rounded(px(7.))
            .border_1()
            .border_color(rgb(border))
            .bg(rgb(if c.asking { asking_bg } else { BG() }))
            .when(c.suspended, |d| d.opacity(0.8))
            .hover(|d| d.border_color(rgb(mix(TEXT(), BG(), 0.3))))
            .child(body)
            .children(actions)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_session_menu_at(sid_menu.clone(), ev.position, RenameAt::Board, window, cx);
                }),
            )
            .into_any_element()
    }

    fn render_pins(
        &mut self,
        pins: &[PinView],
        offline: &[OfflinePin],
        total: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = pins.len() + offline.len();
        let lim = pins_limit(f64::from(self.board.pins_width.get()), count, self.board.pins_expanded);
        let expanded = self.board.pins_expanded;
        let mut row = div().flex().gap(px(PIN_GAP as f32)).when(expanded, |d| d.flex_wrap()).when(!expanded, |d| d.overflow_hidden());
        let mut shown = 0;
        for p in pins.iter().take(lim.limit) {
            row = row.child(self.render_pin(p, window, cx));
            shown += 1;
        }
        for o in offline.iter().take(lim.limit.saturating_sub(pins.len())) {
            row = row.child(self.render_offline_pin(o, cx));
            shown += 1;
        }
        self.board.pins_drawn = shown;
        if lim.hidden > 0 {
            row = row.child(
                div()
                    .id("pins-more")
                    .relative()
                    .children(self.roster.hit("pins-more".into()))
                    .flex_none()
                    .w(px(studio_core::board::PIN_MORE_W as f32))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(7.))
                    .border_1()
                    .border_color(rgb(SURFACE()))
                    .text_size(px(12.))
                    .text_color(rgb(DIM()))
                    .cursor_pointer()
                    .hover(|d| d.text_color(rgb(TEXT())))
                    .child(format!("+{} more", lim.hidden))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.board.pins_expanded = true;
                        cx.notify();
                    })),
            );
        }
        if count == 0 {
            row = row.child(div().py_2().text_size(px(12.)).text_color(rgb(DIM())).child("No pinned sessions match"));
        }
        let width = self.board.pins_width.clone();
        div()
            .id("board-pins")
            .flex()
            .flex_col()
            .flex_none()
            .px(px(BOARD_PAD))
            .pt(px(14.))
            .pb_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .mb_2()
                    .text_size(px(11.))
                    .text_color(rgb(DIM()))
                    .child(icon("pin", px(12.), rgb(DIM())))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("PINNED"))
                    .child(total.to_string())
                    .child(div().flex_1())
                    .when(lim.toggle, |d| {
                        d.child(
                            div()
                                .id("pins-toggle")
                                .relative()
                                .children(self.roster.hit("pins-toggle".into()))
                                .text_color(rgb(ACCENT()))
                                .cursor_pointer()
                                .child(if expanded { "Show less" } else { "Show all pinned" })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.board.pins_expanded = !this.board.pins_expanded;
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .when(expanded, |d| d.max_h(px(320.)))
                    .child(
                        canvas(
                            move |b, window, _| {
                                let w = f32::from(b.size.width);
                                if (width.get() - w).abs() > 0.5 {
                                    width.set(w);
                                    window.refresh();
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .child(row),
            )
            .into_any_element()
    }

    fn render_pin(&mut self, p: &PinView, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let character = self.roster.chars.session_character(&p.id);
        // Electron shows no title when there's no character name; the Rust app
        // shows the session name then (Differences).
        let title = p.title.clone().or_else(|| p.char_name.is_empty().then(|| p.tooltip.clone()));
        let (sid, sid_menu) = (p.id.clone(), p.id.clone());
        let border = if p.current {
            ACCENT()
        } else if p.asking {
            mix(LANE_NEEDS, BG(), 0.55)
        } else {
            mix(TEXT(), BG(), 0.13)
        };
        div()
            .id(SharedString::from(format!("pin-{}", p.id)))
            .relative()
            .children(self.roster.hit(format!("pin-{}", p.id)))
            .flex()
            .flex_col()
            .gap(px(6.))
            .flex_none()
            .w(px(PIN_W as f32))
            .px(px(10.))
            .py(px(8.))
            .rounded(px(7.))
            .border_1()
            .border_color(rgb(border))
            .bg(rgb(if p.asking { mix(LANE_NEEDS, BG(), 0.1) } else { BG() }))
            .cursor_pointer()
            .tooltip(tip(p.tooltip.clone()))
            .hover(|d| d.border_color(rgb(mix(TEXT(), BG(), 0.3))))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .child(ui::avatar::still(character.animal(), 26.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .when(!p.char_name.is_empty(), |d| {
                                d.child(
                                    div()
                                        .truncate()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(p.char_name.clone())
                                        .when(!p.char_role.is_empty(), |d| {
                                            d.child(div().text_color(rgb(DIM())).child(format!(" · {}", p.char_role))).flex()
                                        }),
                                )
                            })
                            .when_some(title, |d, t| {
                                d.child(div().truncate().text_size(px(12.)).child(crate::roster::title_text(&t, window)))
                            }),
                    )
                    .child(div().size(px(7.)).rounded_full().bg(rgb(lane_color(p.lane))))
                    .when(p.controller, |d| d.child(crate::tasks::controller_badge(format!("pin-ctl-{}", p.id)))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(11.))
                    .child(div().text_color(rgb(DIM())).child(p.host.clone()))
                    .child(div().text_color(rgb(status_color(p.status.cls))).child(p.status.text.clone()))
                    .child(div().flex_1())
                    .child(div().text_color(rgb(FAINT())).child(p.time.clone())),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.select(sid.clone(), window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_session_menu_at(sid_menu.clone(), ev.position, RenameAt::Board, window, cx);
                }),
            )
            .into_any_element()
    }

    fn render_offline_pin(&mut self, o: &OfflinePin, cx: &mut Context<Self>) -> AnyElement {
        let sid = o.id.clone();
        div()
            .id(SharedString::from(format!("pin-{}", o.id)))
            .relative()
            .children(self.roster.hit(format!("pin-{}", o.id)))
            .flex()
            .flex_col()
            .gap(px(6.))
            .flex_none()
            .w(px(PIN_W as f32))
            .px(px(10.))
            .py(px(8.))
            .rounded(px(7.))
            .border_1()
            .border_color(rgb(SURFACE()))
            .opacity(0.6)
            .cursor_pointer()
            .tooltip(tip("Host disconnected — click to reconnect".into()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .child(div().size(px(7.)).rounded_full().bg(rgb(FAINT())))
                    .child(div().truncate().text_size(px(12.)).child(o.name.clone())),
            )
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .text_size(px(11.))
                    .child(div().text_color(rgb(DIM())).child(o.host_label.clone()))
                    .child(div().text_color(rgb(DIM())).child("Offline")),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.chrome.toast(crate::chrome::ToastKind::Info, "Reconnecting SSH hosts comes with Phase 3.".into(), None, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_offline_pin_menu(sid.clone(), ev.position, window, cx);
                }),
            )
            .into_any_element()
    }
}
