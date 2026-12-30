//! The frameless title bar (WIN-001…003, a Phase 0 item done with P2-M4):
//! the window draws its own 44 px bar. macOS keeps its traffic lights (the
//! system title bar is transparent, the lights sit inside ours); an empty
//! part of the bar drags the window and a double click zooms it as the
//! system setting says. Linux keeps the system frame until client-side
//! resize edges exist (Differences). Three modes: the board (WIN-008:
//! breadcrumb, search, filters, "+ New"), a session (WIN-005/006: the pill
//! opening the switcher with its PR / ticket badges, links, Pin, the roster
//! toggle, "…"), or none (WIN-004).

use crate::chrome::{rename_field, RenameAt};
use crate::workspace::Workspace;
use gpui::{div, prelude::*, px, rgb, AnyElement, Context, FontWeight, MouseButton, Window, WindowControlArea};
use studio_core::session::{host_label, pill_status, project_label, Lane};
use ui::assets::icon;
use ui::theme::*;

pub const TITLE_H: f32 = 44.;
/// Room for the macOS traffic lights.
const LIGHTS_W: f32 = if cfg!(target_os = "macos") { 78. } else { 0. };

/// Where the traffic lights sit, centred in the bar.
pub fn traffic_lights() -> Option<gpui::Point<gpui::Pixels>> {
    cfg!(target_os = "macos").then(|| gpui::point(px(14.), px((TITLE_H - 14.) / 2.)))
}

fn tip(text: String) -> impl Fn(&mut Window, &mut gpui::App) -> gpui::AnyView {
    move |_, cx| cx.new(|_| crate::chrome::Tip(text.clone().into())).into()
}

fn icon_button(id: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .relative()
        .size(px(26.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .cursor_pointer()
        .hover(|d| d.bg(rgb(SURFACE())))
}

impl Workspace {
    pub(crate) fn render_title_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (left, center, right) = if self.board.open {
            self.title_board(cx)
        } else if self.selected_meta_pub().is_some() {
            self.title_session(window, cx)
        } else {
            let toggle = self.render_roster_toggle(cx);
            (None, div().text_color(rgb(DIM())).child("Agent Studio").into_any_element(), vec![toggle])
        };
        // The drag layer: below the content, so buttons get their own clicks;
        // an empty part of the bar drags the window, a double click zooms.
        let drag =
            div().id("titlebar-drag").absolute().top_0().left_0().size_full().window_control_area(WindowControlArea::Drag).on_mouse_down(
                MouseButton::Left,
                |ev, window, _| {
                    if ev.click_count == 2 {
                        if cfg!(target_os = "macos") {
                            window.titlebar_double_click();
                        } else {
                            window.zoom_window();
                        }
                    }
                },
            );
        div()
            .id("titlebar")
            .relative()
            .flex_none()
            .h(px(TITLE_H))
            .border_b_1()
            .border_color(rgb(SURFACE()))
            .bg(rgb(PANEL()))
            .child(drag)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl(px(LIGHTS_W + 12.))
                    .pr_3()
                    .child(div().flex_1().flex().items_center().gap_2().min_w_0().children(left))
                    .child(div().flex_none().flex().items_center().justify_center().min_w_0().max_w(px(760.)).child(center))
                    .child(div().flex_1().flex().items_center().justify_end().gap_1().min_w_0().children(right)),
            )
            .into_any_element()
    }

    /// WIN-008: "Agent Studio › Sessions", the search, the filters and "+ New".
    fn title_board(&mut self, cx: &mut Context<Self>) -> (Option<AnyElement>, AnyElement, Vec<AnyElement>) {
        let crumbs = div()
            .flex()
            .items_center()
            .gap_1()
            .text_size(px(12.5))
            .text_color(rgb(DIM()))
            .child("Agent Studio")
            .child(div().text_color(rgb(FAINT())).child("›"))
            .child(div().text_color(rgb(TEXT())).font_weight(FontWeight::SEMIBOLD).child("Sessions"))
            .into_any_element();
        let search = self.render_board_search(cx);
        let filters = self.render_board_filters(cx);
        let new = div()
            .id("board-new")
            .relative()
            .children(self.roster.hit("board-new".into()))
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .py(px(3.))
            .rounded_md()
            .bg(rgb(BUTTON()))
            .text_color(rgb(ON_ACCENT()))
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .child(icon("plus", px(13.), rgb(BG())))
            .child("New")
            .on_click(cx.listener(|this, _, window, cx| this.open_palette_targets(None, window, cx)))
            .into_any_element();
        (Some(crumbs), search, vec![filters, new])
    }

    /// WIN-005 / WIN-006: the pill (dot, host › project › avatar, character
    /// name and title, controller badge, mail icon, status, chevron) and its
    /// actions (Pin, the roster toggle, "…").
    fn title_session(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (Option<AnyElement>, AnyElement, Vec<AnyElement>) {
        let toggle = self.render_roster_toggle(cx);
        let m = self.selected_meta_pub().cloned().expect("a session");
        let busy = self.chrome.busy.get(&m.id).copied();
        let now = studio_core::session::now_ms();
        let done = self.roster.attention.is_done(&m.id);
        let status = pill_status(&m, done, busy, now);
        let lane = self.roster.attention.lane(&m);
        let dot = match lane {
            Lane::Needs => LANE_NEEDS,
            Lane::Running => LANE_RUNNING,
            Lane::Scheduled => LANE_SCHEDULED,
            Lane::Idle => FAINT(),
        };
        let status_color = match status.cls {
            "needs" => mix(LANE_NEEDS, TEXT(), 0.72),
            "running" => mix(LANE_RUNNING, TEXT(), 0.85),
            "scheduled" => mix(LANE_SCHEDULED, TEXT(), 0.8),
            _ => DIM(),
        };
        let character = self.roster.chars.session_character(&m.id);
        let shown = studio_core::characters::display_title(&character.name, &m.name);
        let (sid, sid2, sid3) = (m.id.clone(), m.id.clone(), m.id.clone());
        let renaming = self.chrome.renaming.as_ref().is_some_and(|r| r.sid == m.id && r.origin == RenameAt::Pill);
        let title: AnyElement = match &self.chrome.renaming {
            Some(r) if renaming => rename_field(r, px(240.), cx),
            _ => div()
                .flex()
                .items_center()
                .gap(px(6.))
                .min_w_0()
                .when(!shown.name.is_empty(), |d| {
                    d.child(div().flex_none().font_weight(FontWeight::BOLD).text_color(rgb(DIM())).child(shown.name.clone()))
                        .child(div().flex_none().text_color(rgb(FAINT())).child("·"))
                })
                .child(div().min_w_0().font_weight(FontWeight::SEMIBOLD).truncate().child(crate::roster::title_text(&shown.title, window)))
                .into_any_element(),
        };
        let mut tip_text = String::new();
        if !character.named().is_empty() {
            tip_text += &format!("{}\n", character.title());
        }
        tip_text += &format!("{}\n{} — switch session (Ctrl+E)", m.name, m.cwd);
        let frame = self.roster.frame_for(&m.id, None);
        let unread = self.roster.prefs.is_unread(&m.id);
        let pinned = self.roster.prefs.is_pinned(&m.id);
        let badges = self.render_pill_badges(&m.id, cx);
        let pill = div()
            .id("session-pill")
            .relative()
            .children(self.roster.hit("session-pill".into()))
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .min_w_0()
            .rounded_lg()
            .bg(rgb(BG()))
            .border_1()
            .border_color(rgb(SURFACE()))
            .cursor_pointer()
            .hover(|d| d.border_color(rgb(BORDER())))
            .tooltip(tip(tip_text))
            .child(div().size(px(8.)).rounded_full().bg(rgb(dot)).flex_none())
            .child(div().flex_none().text_size(px(12.)).text_color(rgb(DIM())).child(format!(
                "{} › {} ›",
                host_label(m.host.as_deref()),
                project_label(&m.cwd)
            )))
            .child(ui::avatar::avatar(character.animal(), 18., frame, false))
            .child(title)
            // SESS-010
            .when(m.controller == Some(true), |d| d.child(crate::tasks::controller_badge("pill-controller")))
            // BOARD-013
            .when(unread, |d| {
                d.child(
                    div()
                        .id("pill-unread")
                        .relative()
                        .children(self.roster.hit("pill-unread".into()))
                        .flex_none()
                        .tooltip(tip("Marked unread".into()))
                        .child(icon("mail", px(12.), rgb(ACCENT()))),
                )
            })
            // TAG-006: PR / ticket badges (2, then "+N").
            .children(badges)
            .child(div().flex_none().text_size(px(11.5)).text_color(rgb(status_color)).child(status.text.clone()))
            .child(icon("chevron-down", px(12.), rgb(FAINT())))
            // Click (not while renaming) opens the switcher (NAV-013).
            .on_click(cx.listener(|this, _, window, cx| {
                if this.chrome.renaming.is_none() {
                    this.open_switcher(window, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_session_menu(sid.clone(), ev.position, window, cx);
                }),
            )
            .into_any_element();
        // WIN-006 / BOARD-012: Pin (filled while pinned).
        let pin = icon_button("pin-toggle")
            .children(self.roster.hit("pin-toggle".into()))
            .when(pinned, |d| d.bg(rgb(SURFACE())))
            .tooltip(tip(if pinned { "Unpin".into() } else { "Pin".into() }))
            .child(icon(if pinned { "pin-filled" } else { "pin" }, px(15.), rgb(if pinned { TEXT() } else { DIM() })))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_pin(&sid3, cx)))
            .into_any_element();
        let more = icon_button("session-more")
            .tooltip(tip("More actions".into()))
            .child(icon("ellipsis", px(15.), rgb(DIM())))
            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
                // Below the button, like Electron's "…" (opens the same menu).
                let p = ev.position();
                this.open_session_menu(sid2.clone(), gpui::point(p.x - px(150.), p.y + px(14.)), window, cx);
            }))
            .into_any_element();
        // LINK-001: the links button leads (no tag button: tags are dropped, D21).
        let links = self.render_links_button(cx);
        (None, pill, vec![links, pin, toggle, more])
    }
}
