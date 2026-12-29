//! P2-M1: the sessions roster down the right (ROSTER-001, ROSTER-003…013),
//! the running strip under the title bar (WIN-010…012), the roster toggle
//! (WIN-007), seen tracking (NAV-018), last viewed (PREF-003), avatars with
//! motion (CHAR-001/002/005/006) and opening a not-running agent (AGENT-006).
//! The logic is `studio_core::{attention, roster, recent, characters, motion,
//! view_prefs}`; this file keeps the state and draws it.

use crate::chrome::{rename_field, RenameAt};
use crate::workspace::{bg_spawn, Msg, Workspace};
use engine_client::api::AgentInfo;
use gpui::{
    canvas, div, prelude::*, px, rgb, rgba, AnyElement, Context, CursorStyle, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent,
    SharedString, StyledText, Window,
};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use studio_core::attention::{statuses, Attention, Viewing};
use studio_core::characters::{interim_agent_characters, AgentFace, Character, CharacterStore};
use studio_core::motion::{frame, loops, Frame, STILL};
use studio_core::roster::{
    clamp_roster_width, recent_cards_shown, roster_model, roster_toggle, running_bar, Card, CardLane, GroupView, HeadView, Motion, Row,
    StatusClass, Tone,
};
use studio_core::session::now_ms;
use studio_core::view_prefs::ViewPrefs;
use ui::assets::icon;
use ui::avatar::{avatar, status_dot};
use ui::theme::*;

/// Avatar frames per second while something on screen moves (a GPUI window
/// redraws whole, so not every display frame).
const ANIM_FPS: u64 = 15;

pub struct Roster {
    pub attention: Attention,
    prev: HashMap<String, Option<String>>,
    /// The characters store as saved (Electron shape).
    pub store: CharacterStore,
    store_path: Option<PathBuf>,
    pub agents: Vec<AgentInfo>,
    agents_key: Vec<String>,
    /// What the views use: the store + interim agent faces (PLAN D10) + adoption.
    pub chars: CharacterStore,
    pub prefs: ViewPrefs,
    prefs_path: Option<PathBuf>,
    prefs_gen: u64,
    /// The window has focus.
    pub focused: bool,
    pub reduced_motion: bool,
    /// The P2-M1 behaviour (keep moving in the background), for the CPU
    /// comparison (`AGENT_STUDIO_ANIMATE_UNFOCUSED=1`, probes only).
    pub animate_unfocused: bool,
    motion_start: HashMap<String, (Motion, Instant)>,
    ticking: bool,
    /// Something animated was drawn in the last frame.
    animating: bool,
    t0: Instant,
    /// The room the strip's lanes leave for Recent (WIN-012), measured at paint.
    pub recent_width: Rc<Cell<f32>>,
    /// Sash drag: (mouse x at start, width at start).
    drag: Option<(f32, f64)>,
    /// The engine reported its sessions at least once (prune guard).
    pub listed: bool,
    /// Frames drawn while animating (probe: animation cost).
    pub anim_frames: u64,
    /// Recent cards drawn on the strip in the last frame (WIN-012).
    pub recent_shown: usize,
    /// Probe: where each roster element was painted.
    #[cfg(feature = "screenshot")]
    pub hits: Hits,
    /// Probe: the window's focus as the probe set it, ahead of the OS's
    /// activation events (whether a background test window really comes to
    /// the front varies).
    #[cfg(feature = "screenshot")]
    pub probe_focus: Option<bool>,
}

impl Roster {
    pub fn new(data_dir: Option<PathBuf>) -> Roster {
        let store_path = data_dir.as_ref().map(|d| d.join("agent-studio.characters.json"));
        let prefs_path = data_dir.as_ref().map(|d| d.join("agent-studio.view-prefs.json"));
        let store =
            store_path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| CharacterStore::from_json(&t)).unwrap_or_default();
        let prefs = prefs_path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| ViewPrefs::from_json(&t)).unwrap_or_default();
        Roster {
            attention: Attention::default(),
            prev: HashMap::new(),
            chars: store.clone(),
            store,
            store_path,
            agents: Vec::new(),
            agents_key: Vec::new(),
            prefs,
            prefs_path,
            prefs_gen: 0,
            focused: true,
            reduced_motion: host::motion::reduced_motion(),
            animate_unfocused: std::env::var_os("AGENT_STUDIO_ANIMATE_UNFOCUSED").is_some(),
            motion_start: HashMap::new(),
            ticking: false,
            animating: false,
            t0: Instant::now(),
            recent_width: Rc::new(Cell::new(0.0)),
            drag: None,
            listed: false,
            anim_frames: 0,
            recent_shown: 0,
            #[cfg(feature = "screenshot")]
            hits: Default::default(),
            #[cfg(feature = "screenshot")]
            probe_focus: None,
        }
    }

    /// Avatars move only with the window focused (D12: paused in the
    /// background — GPUI has no occlusion signal, and a hidden, minimized or
    /// covered window isn't the active one) and without reduced motion.
    pub fn moving(&self) -> bool {
        !self.reduced_motion && (self.focused || self.animate_unfocused)
    }

    /// The face's transform for `sid` doing `motion` now (still under reduced
    /// motion and while the window is in the background).
    pub fn frame_for(&mut self, sid: &str, motion: Option<Motion>) -> Frame {
        let Some(m) = motion else {
            self.motion_start.remove(sid);
            return STILL;
        };
        if !self.moving() {
            return STILL;
        }
        let start = match self.motion_start.get(sid) {
            Some((was, t)) if *was == m => *t,
            _ => {
                let t = Instant::now();
                self.motion_start.insert(sid.to_string(), (m, t));
                t
            }
        };
        let el = start.elapsed().as_millis() as u64;
        if loops(m) || el < studio_core::motion::period_ms(m) {
            self.animating = true;
        }
        frame(m, el)
    }

    fn pulse(&mut self) -> Option<u64> {
        if !self.moving() {
            return None;
        }
        self.animating = true;
        Some(self.t0.elapsed().as_millis() as u64)
    }

    /// Rebuild the effective characters: saved + interim agent faces, adoption.
    pub(crate) fn rebuild_chars(&mut self, sessions: &[engine_client::SessionMeta]) {
        let faces: Vec<AgentFace> = self.agents.iter().map(|a| AgentFace { id: &a.id, name: &a.name, role: &a.role, host: None }).collect();
        let mut chars = self.store.clone();
        chars.characters.extend(interim_agent_characters(&self.store, &faces));
        chars.adopt_agent_sessions(sessions.iter().map(|s| (s.id.as_str(), s.agent_id.as_deref(), s.host.as_deref())));
        self.chars = chars;
    }

    /// Probe: an invisible child that records the parent's painted bounds.
    #[cfg(feature = "screenshot")]
    pub fn hit(&self, key: String) -> Option<AnyElement> {
        hit_el(Some(&self.hits), key)
    }

    #[cfg(not(feature = "screenshot"))]
    pub fn hit(&self, _key: String) -> Option<AnyElement> {
        None
    }

    /// The hit map for a dialog opening over the roster (probe builds only).
    #[cfg(feature = "screenshot")]
    pub fn hits_for_dialog(&self) -> Option<Hits> {
        Some(self.hits.clone())
    }

    #[cfg(not(feature = "screenshot"))]
    pub fn hits_for_dialog(&self) -> Option<Hits> {
        None
    }
}

/// Where probe-clickable elements were painted (the roster's map, shared with
/// dialogs that open over it).
pub type Hits = Rc<std::cell::RefCell<HashMap<String, gpui::Bounds<gpui::Pixels>>>>;

/// Probe: an invisible child recording its parent's painted bounds under
/// `key` (nothing without the `screenshot` feature or a map).
#[cfg(feature = "screenshot")]
pub fn hit_el(hits: Option<&Hits>, key: String) -> Option<AnyElement> {
    let hits = hits?.clone();
    Some(
        canvas(
            move |b, _, _| {
                hits.borrow_mut().insert(key.clone(), b);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element(),
    )
}

#[cfg(not(feature = "screenshot"))]
pub fn hit_el(_hits: Option<&Hits>, _key: String) -> Option<AnyElement> {
    None
}

impl Roster {
    pub(crate) fn save_store(&self) {
        if let Some(p) = &self.store_path {
            write_atomic(p, &self.store.to_json());
        }
    }

    /// Write the view prefs now (cancels a pending debounced write).
    pub(crate) fn save_prefs_now(&mut self) {
        self.prefs_gen += 1;
        if let Some(p) = &self.prefs_path {
            write_atomic(p, &self.prefs.to_json());
        }
    }
}

pub fn write_atomic(p: &std::path::Path, text: &str) {
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = p.with_extension("json.tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, p);
    }
}

/// A session title with `#123` in the mono face (`renderTitle`).
pub fn title_text(text: &str, _window: &Window) -> StyledText {
    let mut mono = Vec::new();
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'#' && b.get(i + 1).is_some_and(u8::is_ascii_digit) {
            let s = i;
            i += 1;
            while b.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
            mono.push((s..i, SharedString::from(ui::markdown_view::MONO)));
        } else {
            i += 1;
        }
    }
    let t = StyledText::new(SharedString::from(text.to_string()));
    if mono.is_empty() {
        t
    } else {
        t.with_font_family_overrides(mono)
    }
}

fn status_color(cls: StatusClass) -> u32 {
    match cls {
        StatusClass::Needs => mix(LANE_NEEDS, TEXT(), 0.72),
        StatusClass::Running => mix(LANE_RUNNING, TEXT(), 0.85),
        StatusClass::Done => mix(LANE_DONE, TEXT(), 0.8),
        StatusClass::Scheduled => mix(LANE_SCHEDULED, TEXT(), 0.8),
        StatusClass::Idle => DIM(),
    }
}

fn dot_color(cls: StatusClass) -> Option<u32> {
    match cls {
        StatusClass::Needs => Some(LANE_NEEDS),
        StatusClass::Running => Some(LANE_RUNNING),
        StatusClass::Done => Some(LANE_DONE),
        StatusClass::Scheduled => Some(LANE_SCHEDULED),
        StatusClass::Idle => None,
    }
}

pub(crate) fn tip(text: String) -> impl Fn(&mut Window, &mut gpui::App) -> gpui::AnyView {
    move |_, cx| cx.new(|_| crate::chrome::Tip(text.clone().into())).into()
}

impl Workspace {
    // ── state ────────────────────────────────────────────────────────────────

    /// A new session list: needs-you state, adoption, pruning, agents.
    pub(crate) fn roster_on_sessions(&mut self, cx: &mut Context<Self>) {
        // NOTIF-001/002 (the watcher keeps its own previous statuses, as App.tsx).
        self.notify_on_sessions(cx);
        let now = now_ms() as i64;
        // Watching: the chat in front, the board not over it, the window focused (NAV-018).
        let watched = self.selected.as_deref().filter(|_| !self.board.open);
        let viewing = Viewing { sid: watched, focused: self.roster.focused };
        let prev = std::mem::take(&mut self.roster.prev);
        self.roster.attention.apply_sessions(&prev, &self.sessions, viewing, now);
        self.roster.prev = prev;
        self.roster.prev.extend(statuses(&self.sessions));
        if self.roster.store.adopt_agent_sessions(self.sessions.iter().map(|s| (s.id.as_str(), s.agent_id.as_deref(), s.host.as_deref()))) {
            self.roster.save_store();
        }
        // SESS-013 / PREF-004 (the prune gate).
        if self.may_prune() {
            self.roster.listed = true;
            let live: HashSet<String> = self.sessions.iter().map(|s| s.id.clone()).collect();
            self.roster.attention.prune(&live);
            self.roster.prev.retain(|k, _| live.contains(k));
            self.roster.motion_start.retain(|k, _| live.contains(k));
            if self.roster.store.prune_assignments(&live) {
                self.roster.save_store();
            }
            if self.roster.prefs.prune_sessions(&live, true) {
                self.save_prefs_soon(cx);
            }
        }
        // PREF-002: keep the pinned sessions' cached metadata fresh.
        if self.remember_pinned() {
            self.save_prefs_soon(cx);
        }
        // Agents: re-list when the agent sessions change (a front chat opened
        // or closed, a task started).
        let mut key: Vec<String> = self.sessions.iter().filter_map(|s| s.agent_id.as_ref().map(|a| format!("{a}:{}", s.id))).collect();
        key.sort();
        if key != self.roster.agents_key || self.roster.agents.is_empty() {
            self.roster.agents_key = key;
            self.refresh_agents(cx);
        }
        self.roster.rebuild_chars(&self.sessions);
    }

    pub(crate) fn refresh_agents(&mut self, cx: &mut Context<Self>) {
        let (c, t) = (self.client.clone(), self.tx.clone());
        bg_spawn(cx, move || {
            if let Ok(list) = c.list_agents() {
                let _ = t.unbounded_send(Msg::Agents(list));
            }
        });
    }

    /// The running dot's pulse clock (None when still).
    pub(crate) fn roster_pulse(&mut self) -> Option<u64> {
        self.roster.pulse()
    }

    pub(crate) fn roster_set_agents(&mut self, list: Vec<AgentInfo>) {
        self.roster.agents = list;
        self.roster.rebuild_chars(&self.sessions);
    }

    /// NAV-018 / PREF-003: the chat on screen changed from `old` to `new`.
    pub(crate) fn roster_on_view(&mut self, old: Option<&str>, cx: &mut Context<Self>) {
        let now = now_ms() as i64;
        if let Some(o) = old {
            self.roster.prefs.stamp_viewed(o, now);
        }
        if let Some(n) = self.selected.clone() {
            self.roster.prefs.stamp_viewed(&n, now);
            if self.roster.focused && !self.board.open {
                self.roster.attention.mark_viewed(&n, &self.sessions);
            }
        }
        self.save_prefs_soon(cx);
    }

    /// The window gained or lost focus: coming back counts as viewing.
    pub(crate) fn roster_on_focus(&mut self, focused: bool, cx: &mut Context<Self>) {
        #[cfg(feature = "screenshot")]
        let focused = self.roster.probe_focus.unwrap_or(focused);
        self.roster.focused = focused;
        // NOTIF-004: back in the window by any route — notifications go.
        if focused {
            self.dismiss_notifications(cx);
        }
        if focused && !self.board.open {
            if let Some(s) = self.selected.clone() {
                self.roster.attention.mark_viewed(&s, &self.sessions);
            }
        }
        cx.notify();
    }

    /// Write the view prefs 250 ms after the last change (PLAN §2.4).
    pub(crate) fn save_prefs_soon(&mut self, cx: &mut Context<Self>) {
        self.roster.prefs_gen += 1;
        let gen = self.roster.prefs_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            let _ = this.update(cx, |this, _| {
                if this.roster.prefs_gen == gen {
                    if let Some(p) = &this.roster.prefs_path {
                        write_atomic(p, &this.roster.prefs.to_json());
                    }
                }
            });
        })
        .detach();
    }

    /// AGENT-006: start (or find) a not-running agent's front chat and open it.
    pub(crate) fn open_agent(&mut self, c: &Character, cx: &mut Context<Self>) {
        let Some(agent) = c.agent.clone() else { return };
        let cid = c.id.clone();
        let saved = self.roster.store.get(&cid).is_some();
        let (client, t) = (self.client.clone(), self.tx.clone());
        bg_spawn(cx, move || match client.open_agent(&agent.id) {
            Ok(m) => {
                let _ = t.unbounded_send(Msg::AgentOpened(m.id, saved.then_some(cid)));
            }
            Err(e) => {
                let _ = t.unbounded_send(Msg::Error(e.message));
            }
        });
    }

    pub(crate) fn agent_opened(&mut self, sid: String, character: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(cid) = character {
            self.roster.store.assign(&sid, Some(&cid));
            self.roster.save_store();
            self.roster.rebuild_chars(&self.sessions);
        }
        self.refresh_agents(cx);
        self.named = true;
        self.select(sid, window, cx);
    }

    /// The characters store changed (a dialog, the Character submenu, an import):
    /// save it and rebuild what the views use.
    pub(crate) fn roster_store_changed(&mut self, cx: &mut Context<Self>) {
        self.roster.save_store();
        self.roster.rebuild_chars(&self.sessions);
        cx.notify();
    }

    pub(crate) fn flush_prefs_now(&mut self) {
        self.roster.save_prefs_now();
    }

    pub(crate) fn toggle_roster(&mut self, cx: &mut Context<Self>) {
        self.roster.prefs.roster_visible = !self.roster.prefs.roster_visible;
        self.save_prefs_soon(cx);
        cx.notify();
    }

    /// Keep redrawing at `ANIM_FPS` while an animated avatar or dot was drawn.
    fn ensure_ticking(&mut self, cx: &mut Context<Self>) {
        if self.roster.ticking || !self.roster.animating {
            return;
        }
        self.roster.ticking = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1000 / ANIM_FPS)).await;
            let go = this.update(cx, |this, cx| {
                if this.roster.animating {
                    this.roster.anim_frames += 1;
                    cx.notify();
                    true
                } else {
                    this.roster.ticking = false;
                    false
                }
            });
            if !matches!(go, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    // ── rendering ────────────────────────────────────────────────────────────

    /// Call before rendering the roster / strip / pill: animation bookkeeping.
    pub(crate) fn roster_begin_frame(&mut self) {
        self.roster.animating = false;
        self.roster.recent_shown = 0;
        #[cfg(feature = "screenshot")]
        self.roster.hits.borrow_mut().clear();
    }

    pub(crate) fn roster_end_frame(&mut self, cx: &mut Context<Self>) {
        self.ensure_ticking(cx);
    }

    /// WIN-007: the panel-right button, highlighted while the roster shows; a
    /// badge counts the other sessions needing you while it's hidden.
    pub(crate) fn render_roster_toggle(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = roster_toggle(&self.sessions, &self.roster.attention, self.selected.as_deref(), self.roster.prefs.roster_visible);
        div()
            .id("roster-toggle")
            .children(self.roster.hit("roster-toggle".into()))
            .relative()
            .size(px(26.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .cursor_pointer()
            .when(t.active, |d| d.bg(rgb(SURFACE())))
            .hover(|d| d.bg(rgb(SURFACE())))
            .tooltip(tip(t.tooltip.clone()))
            .child(icon("panel-right", px(16.), rgb(if t.active { TEXT() } else { DIM() })))
            .when(t.badge > 0, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(-3.))
                        .right(px(-4.))
                        .min_w(px(15.))
                        .h(px(15.))
                        .px(px(3.))
                        .rounded_full()
                        .bg(rgb(LANE_NEEDS))
                        .text_color(rgb(ON_ACCENT()))
                        .text_size(px(10.))
                        .font_weight(FontWeight::BOLD)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(t.badge.to_string()),
                )
            })
            .on_click(cx.listener(|this, _, _, cx| this.toggle_roster(cx)))
            .into_any_element()
    }

    /// WIN-010…012: the strip under the title bar (None when hidden).
    pub(crate) fn render_strip(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let bar = running_bar(
            &self.sessions,
            &self.roster.attention,
            &self.roster.chars,
            &self.roster.prefs.last_viewed,
            self.selected.as_deref(),
            self.board.open,
            now_ms(),
        )?;
        self.roster.recent_shown = 0;
        let (bg, border_b) = match bar.tone {
            Tone::Needs => (mix(LANE_NEEDS, BG(), 0.16), mix(LANE_NEEDS, BG(), 0.55)),
            Tone::Running => (mix(LANE_RUNNING, PANEL(), 0.08), mix(LANE_RUNNING, SURFACE(), 0.35)),
            Tone::Recent => (PANEL(), SURFACE()),
        };
        let label = |text: &str, n: Option<usize>, color: u32| {
            div()
                .flex_none()
                .mr_1()
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(color))
                .child(text.to_uppercase())
                .when_some(n, |d, n| d.child(div().ml_1().opacity(0.7).child(n.to_string())).flex())
        };
        let mut lanes = div().id("strip-lanes").flex().items_center().gap(px(6.)).flex_shrink(1.).h_full().overflow_x_scroll();
        if !bar.needs.is_empty() {
            lanes = lanes.child(label("Needs you", Some(bar.needs.len()), mix(LANE_NEEDS, TEXT(), 0.72)));
            for c in &bar.needs {
                lanes = lanes.child(self.render_card(c, window, cx));
            }
        }
        if !bar.running.is_empty() {
            if !bar.needs.is_empty() {
                lanes = lanes.child(div().flex_none().w(px(1.)).h(px(20.)).mx_1().bg(rgb(BORDER())));
            }
            lanes = lanes.child(label("Running", Some(bar.running.len()), mix(LANE_RUNNING, TEXT(), 0.85)));
            for c in &bar.running {
                lanes = lanes.child(self.render_card(c, window, cx));
            }
        }
        let lanes_empty = bar.needs.is_empty() && bar.running.is_empty();
        let mut recent = None;
        if !bar.recent.is_empty() {
            let shown = recent_cards_shown(self.roster.recent_width.get() as f64, bar.recent.len());
            self.roster.recent_shown = shown;
            let width = self.roster.recent_width.clone();
            let mut row = div().flex().items_center().justify_end().gap(px(6.)).size_full();
            if shown > 0 {
                row = row.child(label("Recent", None, DIM()));
                for c in bar.recent.iter().take(shown) {
                    row = row.child(self.render_card(c, window, cx));
                }
            }
            recent = Some(
                div()
                    .id("strip-recent")
                    .relative()
                    .flex_1()
                    .flex_basis(px(0.))
                    .min_w_0()
                    .h(px(30.))
                    .when(!lanes_empty, |d| d.ml_3())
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
            );
        }
        Some(
            div()
                .id("running-strip")
                .flex()
                .items_center()
                .h(px(44.))
                .pl_3()
                .pr_2()
                .flex_none()
                .overflow_hidden()
                .bg(rgb(bg))
                .border_b_1()
                .border_color(rgb(border_b))
                .when(bar.tone == Tone::Needs, |d| d.border_l(px(3.)).border_color(rgb(LANE_NEEDS)))
                .child(lanes)
                .children(recent)
                .into_any_element(),
        )
    }

    fn render_card(&mut self, c: &Card, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let character = self.roster.chars.session_character(&c.id);
        let f = self.roster.frame_for(&c.id, c.motion);
        let (border, bg) = match c.lane {
            CardLane::Running => (mix(LANE_RUNNING, BG(), 0.45), mix(LANE_RUNNING, BG(), 0.08)),
            CardLane::Needs => (mix(LANE_NEEDS, BG(), 0.5), mix(LANE_NEEDS, BG(), 0.11)),
            CardLane::Recent => (SURFACE(), mix(TEXT(), BG(), 0.03)),
        };
        let lane_color = if c.lane == CardLane::Needs { LANE_NEEDS } else { LANE_RUNNING };
        let pulse = (c.lane == CardLane::Running).then(|| self.roster.pulse()).flatten();
        let sid = c.id.clone();
        let sid_menu = c.id.clone();
        let busy = self.chrome.busy.get(&c.id).map(|b| format!(" {b}…"));
        let renaming = self.chrome.renaming.as_ref().filter(|r| r.sid == c.id && r.origin == RenameAt::Strip);
        let recent = c.lane == CardLane::Recent;
        let name_line: AnyElement = match renaming {
            Some(r) => rename_field(r, px(150.), cx),
            None => {
                let mut line = div().flex().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().gap(px(4.)).child(
                    div()
                        .flex_none()
                        .max_w_full()
                        .truncate()
                        .font_weight(if recent { FontWeight::MEDIUM } else { FontWeight::SEMIBOLD })
                        .child(title_text(&c.name, window)),
                );
                if let Some(b) = busy {
                    line = line.child(div().text_color(rgb(DIM())).child(b));
                } else if let Some(r) = &c.reason {
                    line = line.child(
                        div()
                            .flex()
                            .min_w_0()
                            .truncate()
                            .child(
                                div()
                                    .flex_none()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(mix(LANE_NEEDS, TEXT(), 0.72)))
                                    .child(r.clone()),
                            )
                            .when_some(c.sub.clone(), |d, s| {
                                d.child(div().ml_1().text_color(rgb(DIM())).truncate().child(format!("· {s}")))
                            }),
                    );
                } else if let Some(s) = &c.sub {
                    line = line.child(div().min_w_0().truncate().text_color(rgb(DIM())).child(s.clone()));
                }
                line.into_any_element()
            }
        };
        div()
            .id(SharedString::from(format!("card-{}", c.id)))
            .relative()
            .children(self.roster.hit(format!("card-{}", c.id)))
            .flex()
            .items_center()
            .gap(px(7.))
            .h(px(30.))
            .px(px(10.))
            .rounded(px(6.))
            .border_1()
            .border_color(rgb(border))
            .bg(rgb(bg))
            .text_size(px(12.))
            .cursor_pointer()
            .map(|d| {
                if recent {
                    d.flex_1().flex_basis(px(0.)).min_w_0().max_w(px(200.)).text_color(rgb(DIM()))
                } else {
                    d.flex_none().min_w(px(150.)).max_w(px(230.))
                }
            })
            .when(c.current, |d| d.border_color(rgb(lane_color)))
            .hover(|d| d.border_color(rgb(BORDER())))
            .tooltip(tip(c.tooltip.clone()))
            .when(c.dot, |d| d.child(status_dot(7., lane_color, pulse, None)))
            .child(avatar(character.animal(), 18., f, recent))
            .child(name_line)
            // SESS-010
            .when(self.is_controller(&c.id), |d| d.child(crate::tasks::controller_badge(format!("card-ctl-{}", c.id))))
            .on_click(cx.listener(move |this, _, window, cx| {
                if this.chrome.renaming.is_none() {
                    this.select(sid.clone(), window, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_session_menu_at(sid_menu.clone(), ev.position, RenameAt::Strip, window, cx);
                }),
            )
            .into_any_element()
    }

    /// NAV-007 (roster part): the 4 px sash left of the roster.
    pub(crate) fn render_sash(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let dragging = self.roster.drag.is_some();
        div()
            .id("roster-sash")
            .relative()
            .children(self.roster.hit("roster-sash".into()))
            .w(px(4.))
            .h_full()
            .flex_none()
            .cursor(CursorStyle::ResizeLeftRight)
            .when(dragging, |d| d.bg(rgb(ACCENT())))
            .hover(|d| d.bg(rgb(ACCENT())))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                    this.roster.drag = Some((f32::from(ev.position.x), this.roster.prefs.roster_width));
                    cx.notify();
                }),
            )
            .into_any_element()
    }

    /// Root-level mouse handlers for the sash drag.
    pub(crate) fn sash_move(&mut self, ev: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some((x0, w0)) = self.roster.drag else { return };
        if !ev.dragging() {
            return self.sash_up(cx);
        }
        let ww = f64::from(f32::from(window.viewport_size().width));
        let w = clamp_roster_width(w0 + f64::from(x0 - f32::from(ev.position.x)), ww);
        if w != self.roster.prefs.roster_width {
            self.roster.prefs.roster_width = w;
            cx.notify();
        }
    }

    pub(crate) fn sash_up(&mut self, cx: &mut Context<Self>) {
        if self.roster.drag.take().is_some() {
            self.save_prefs_soon(cx);
            cx.notify();
        }
    }

    pub(crate) fn sash_dragging(&self) -> bool {
        self.roster.drag.is_some()
    }

    /// ROSTER-001…013: the roster panel.
    pub(crate) fn render_roster(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let ww = f64::from(f32::from(window.viewport_size().width));
        let width = clamp_roster_width(self.roster.prefs.roster_width, ww);
        let model = roster_model(&self.sessions, &self.roster.attention, &self.roster.chars, self.selected.as_deref(), now_ms());
        let group_head = |text: &str, n: Option<usize>, color: u32, top: f32| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .mx(px(6.))
                .mt(px(top))
                .mb_1()
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(color))
                .child(text.to_string())
                .when_some(n.filter(|n| *n > 0), |d, n| {
                    d.child(
                        div()
                            .min_w(px(16.))
                            .px(px(5.))
                            .rounded(px(8.))
                            .text_size(px(10.5))
                            .bg(rgba((color << 8) | 0x29))
                            .flex()
                            .justify_center()
                            .child(n.to_string()),
                    )
                })
        };
        let mut list = div().id("roster-list").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().px(px(6.)).pb(px(10.));
        // ROSTER-002: the first row opens the board.
        list = list.child(
            row_shell("roster-open-board".into(), false)
                .children(self.roster.hit("roster-open-board".into()))
                .py(px(5.))
                .child(div().w(px(36.)).flex().justify_center().child(icon("square-kanban", px(18.), rgb(DIM()))))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).child("Open the board"))
                        .child(div().truncate().text_size(px(11.)).text_color(rgb(DIM())).child("Every session at a glance")),
                )
                .on_click(cx.listener(|this, _, window, cx| this.open_board(window, cx))),
        );
        if !model.needs.is_empty() {
            list = list.child(group_head("Needs you", Some(model.needs.len()), mix(LANE_NEEDS, TEXT(), 0.72), 8.));
            for r in &model.needs {
                list = list.child(self.render_row(r, window, cx));
            }
        }
        if !model.scheduled.is_empty() {
            list = list.child(group_head("Scheduled", Some(model.scheduled.len()), mix(LANE_SCHEDULED, TEXT(), 0.8), 8.));
            for r in &model.scheduled {
                list = list.child(self.render_row(r, window, cx));
            }
        }
        if model.empty {
            list = list.child(div().px_2().py(px(10.)).text_size(px(12.)).text_color(rgb(DIM())).child("Nothing waiting on you."));
        }
        // ROSTER-005 / AGENT-009: "…" (New agent… / Import agent…) on the Team header.
        let team_more = div()
            .id("team-more")
            .relative()
            .children(self.roster.hit("team-more".into()))
            .ml_auto()
            .size(px(18.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .cursor_pointer()
            .hover(|d| d.bg(rgb(SURFACE())))
            .tooltip(tip("More".into()))
            .child(icon("ellipsis", px(13.), rgb(DIM())))
            .on_click(cx.listener(|this, ev: &gpui::ClickEvent, window, cx| {
                let p = ev.position();
                this.open_team_menu(gpui::point(p.x - px(20.), p.y + px(12.)), window, cx);
            }));
        // ROSTER-005: "+" on the Team header starts New agent (AGENT-001).
        let add_agent = div()
            .id("team-add")
            .relative()
            .children(self.roster.hit("team-add".into()))
            .mr_1()
            .size(px(18.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .cursor_pointer()
            .hover(|d| d.bg(rgb(SURFACE())))
            .tooltip(tip("New agent".into()))
            .child(icon("plus", px(13.), rgb(DIM())))
            .on_click(cx.listener(|this, _, window, cx| this.open_new_agent(window, cx)));
        list = list.child(group_head("Team", Some(model.team_count), DIM(), 14.).child(team_more).child(add_agent));
        for (i, g) in model.team.iter().enumerate() {
            list = list.child(self.render_group(g, i > 0, window, cx));
        }
        if !model.recent.is_empty() {
            list = list.child(group_head("Recent", None, DIM(), 14.));
            for r in &model.recent {
                list = list.child(self.render_row(r, window, cx));
            }
        }
        div()
            .id("roster")
            .flex()
            .flex_col()
            .flex_none()
            .w(px(width as f32))
            .h_full()
            .min_h_0()
            .bg(rgb(PANEL()))
            .border_l_1()
            .border_color(rgb(SURFACE()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(32.))
                    .pl_3()
                    .pr(px(6.))
                    .flex_none()
                    .child(div().flex_1().text_size(px(11.)).font_weight(FontWeight::BOLD).text_color(rgb(DIM())).child("SESSIONS"))
                    // D13: Phase 1's "+ New" stays (the palette and the board are the other ways in).
                    .child(
                        div()
                            .id("new-session")
                            .flex()
                            .items_center()
                            .gap_1()
                            .px_1()
                            .rounded_md()
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .text_color(rgb(DIM()))
                            .hover(|d| d.bg(rgb(SURFACE())).text_color(rgb(TEXT())))
                            .tooltip(tip("New session".into()))
                            .child(icon("plus", px(13.), rgb(DIM())))
                            .child("New")
                            .on_click(cx.listener(|this, _, window, cx| this.new_session(window, cx))),
                    ),
            )
            .child(list)
            .child(div().px_3().py_1().flex_none().text_size(px(10.)).text_color(rgb(FAINT())).child(format!("engine {}", self.engine_id)))
            .into_any_element()
    }

    fn render_group(&mut self, g: &GroupView, sep: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let c = self.roster.chars.get(&g.character_id).cloned().unwrap_or_else(Character::generic);
        let mut d = div().flex().flex_col().when(sep, |d| d.mt_1().pt_1().border_t_1().border_color(rgb(SURFACE())));
        match &g.head {
            HeadView::Sessions { rows } => {
                for r in rows {
                    d = d.child(self.render_row(r, window, cx));
                }
            }
            HeadView::Elsewhere { session, name, text, lane, tooltip } => {
                let sid = session.clone();
                let color = match lane {
                    studio_core::roster::ActiveLane::Needs => mix(LANE_NEEDS, TEXT(), 0.72),
                    studio_core::roster::ActiveLane::Scheduled => mix(LANE_SCHEDULED, TEXT(), 0.8),
                };
                d = d.child(
                    row_shell(SharedString::from(format!("head-{}", g.character_id)), false)
                        .py_1()
                        .tooltip(tip(tooltip.clone()))
                        .child(div().w(px(36.)).flex().justify_center().opacity(0.75).child(ui::avatar::still(c.animal(), 24.)))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(DIM()))
                                        .child(name.clone()),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .text_size(px(11.))
                                        .text_color(rgb(color))
                                        .child(icon("arrow-up", px(11.), rgb(color)))
                                        .child(text.clone()),
                                ),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| this.select(sid.clone(), window, cx))),
                );
            }
            HeadView::Agent { name, text, tooltip } => {
                let ch = c.clone();
                let agent_id = c.agent.as_ref().map(|a| a.id.clone());
                d = d.child(
                    row_shell(SharedString::from(format!("agent-{}", g.character_id)), false)
                        .children(self.roster.hit(format!("agent-{}", g.character_id)))
                        .tooltip(tip(tooltip.clone()))
                        .child(ui::avatar::still(c.animal(), 36.))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .child(div().truncate().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).child(name.clone()))
                                .child(div().text_size(px(11.)).text_color(rgb(DIM())).child(text.clone())),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.open_agent(&ch, cx)))
                        // AGENT-004 / AGENT-005 from a not-running agent's row (ROSTER-007's menu, P2-M2 part).
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                if let Some(id) = agent_id.clone() {
                                    this.open_agent_row_menu(id, ev.position, window, cx);
                                }
                            }),
                        ),
                );
            }
            HeadView::Label { name, text } => {
                d = d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .p(px(6.))
                        .py_1()
                        .child(div().w(px(36.)).flex().justify_center().opacity(0.75).child(ui::avatar::still(c.animal(), 24.)))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(DIM()))
                                        .child(name.clone()),
                                )
                                .child(div().text_size(px(11.)).text_color(rgb(DIM())).child(text.clone())),
                        ),
                );
            }
        }
        if !g.tasks.is_empty() {
            let mut tasks = div().flex().flex_col().ml(px(23.)).pl(px(5.)).border_l_1().border_color(rgb(BORDER()));
            for r in &g.tasks {
                tasks = tasks.child(self.render_row(r, window, cx));
            }
            d = d.child(tasks);
        }
        d.into_any_element()
    }

    fn render_row(&mut self, r: &Row, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let character = self.roster.chars.session_character(&r.id);
        let f = self.roster.frame_for(&r.id, r.status.motion);
        let pulse = (r.status.cls == StatusClass::Running).then(|| self.roster.pulse()).flatten();
        let size = r.avatar as f32;
        let sid = r.id.clone();
        let sid_menu = r.id.clone();
        let busy = self.chrome.busy.get(&r.id).map(|b| format!("{b}…"));
        let renaming = self.chrome.renaming.as_ref().filter(|x| x.sid == r.id && x.origin == RenameAt::Roster);
        let controller = self.is_controller(&r.id);
        let name: AnyElement = match renaming {
            Some(x) => rename_field(x, px(150.), cx),
            None => div()
                .flex()
                .items_center()
                .gap(px(5.))
                .min_w_0()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(if r.nested { 12. } else { 12.5 }))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title_text(&r.name, window)),
                )
                // SESS-010 (the Electron roster has none; its old session list had it).
                .when(controller, |d| d.child(crate::tasks::controller_badge(format!("row-ctl-{}", r.id))))
                .into_any_element(),
        };
        let dot = dot_color(r.status.cls)
            .map(|c| div().absolute().right(px(-1.)).bottom(px(-1.)).child(status_dot(10., c, pulse, Some(PANEL()))).into_any_element());
        row_shell(SharedString::from(format!("s-{}", r.id)), r.current)
            .children(self.roster.hit(format!("s-{}", r.id)))
            .when(r.nested, |d| d.py(px(3.)))
            .tooltip(tip(r.tooltip.clone()))
            .child(div().relative().flex_none().child(avatar(character.animal(), size, f, false)).children(dot))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(name)
                    .when_some(r.sub.clone(), |d, s| {
                        d.child(div().truncate().text_size(px(11.5)).text_color(rgb(DIM())).child(title_text(&s, window)))
                    })
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(rgb(status_color(r.status.cls)))
                            .child(busy.unwrap_or_else(|| r.status.text.clone())),
                    ),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                if this.chrome.renaming.is_none() {
                    this.select(sid.clone(), window, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_session_menu_at(sid_menu.clone(), ev.position, RenameAt::Roster, window, cx);
                }),
            )
            .into_any_element()
    }
}

fn row_shell(id: SharedString, current: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .relative()
        .flex()
        .items_center()
        .gap(px(10.))
        .p(px(6.))
        .rounded(px(8.))
        .cursor_pointer()
        .when(current, |d| d.bg(rgb(SURFACE())))
        .hover(|d| d.bg(rgb(HOVER())))
}
