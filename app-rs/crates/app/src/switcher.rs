//! NAV-013: the session switcher (Ctrl/Cmd+E, the title-bar pill, the
//! palette's "Go to Session"): live sessions most recently active first,
//! filtered by title, project, host or a captured PR / ticket. The ranking is
//! `studio_core::navigation::switcher`.

use crate::palette::highlighted;
use gpui::{div, prelude::*, px, rgb, Context, Entity, EventEmitter, MouseButton, SharedString, Subscription, Window};
use gpui_component::input::{Enter, Escape, InputEvent, MoveDown, MoveUp, Textarea, TextareaState};
use std::collections::HashMap;
use studio_core::board::Capture;
use studio_core::characters::{display_title, CharacterStore};
use studio_core::navigation::{switcher, Switcher};
use studio_core::session::SessionMeta;
use ui::theme::*;

pub enum SwitcherEvent {
    Open(String),
    Close,
}

impl EventEmitter<SwitcherEvent> for SessionSwitcher {}

pub struct SessionSwitcher {
    input: Entity<TextareaState>,
    sessions: Vec<SessionMeta>,
    captures: HashMap<String, Vec<Capture>>,
    chars: CharacterStore,
    active: usize,
    _subs: Vec<Subscription>,
}

impl SessionSwitcher {
    pub fn new(
        sessions: Vec<SessionMeta>,
        captures: HashMap<String, Vec<Capture>>,
        chars: CharacterStore,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx
            .new(|cx| TextareaState::new(window, cx).auto_grow(1, 1).placeholder("Go to session by name, project, host, or #PR / ticket"));
        let subs = vec![cx.subscribe(&input, |this: &mut Self, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                this.active = 0;
                cx.notify();
            }
        })];
        input.update(cx, |s, cx| s.focus(window, cx));
        SessionSwitcher { input, sessions, captures, chars, active: 0, _subs: subs }
    }

    pub fn model(&self, cx: &gpui::App) -> Switcher {
        switcher(&self.sessions, &self.captures, &self.input.read(cx).value())
    }

    fn choose(&mut self, ix: usize, cx: &mut Context<Self>) {
        if let Some(r) = self.model(cx).results.get(ix) {
            cx.emit(SwitcherEvent::Open(r.id.clone()));
        }
    }
}

impl Render for SessionSwitcher {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let m = self.model(cx);
        let n = m.results.len();
        let active = self.active.min(n.saturating_sub(1));
        let rows = m.results.iter().enumerate().map(|(row, r)| {
            let s = self.sessions.iter().find(|s| s.id == r.id);
            let name = s.map(|s| s.name.clone()).unwrap_or_default();
            let c = self.chars.session_character(&r.id);
            let d = display_title(&c.name, &name);
            // Positions index the full name; the shown title starts at `offset`
            // (UTF-16 units, so map through chars).
            let skip = name.chars().scan(0usize, |u, ch| {
                let at = *u;
                *u += ch.len_utf16();
                Some(at)
            });
            let skipped = skip.take_while(|u| *u < d.offset).count();
            let pos: Vec<usize> = r.positions.iter().filter_map(|p| p.checked_sub(skipped)).collect();
            div()
                .id(SharedString::from(format!("sw-{row}")))
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py(px(5.))
                .cursor_pointer()
                .when(row == active, |d| d.bg(rgb(SURFACE())))
                .child(ui::avatar::still(c.animal(), 18.))
                .when(!d.name.is_empty(), |el| {
                    el.child(
                        div()
                            .flex_none()
                            .px(px(6.))
                            .rounded_sm()
                            .bg(rgb(BG()))
                            .text_size(px(11.))
                            .text_color(rgb(DIM()))
                            .child(d.name.clone()),
                    )
                })
                .child(highlighted(&d.title, &pos).flex_none().max_w(px(330.)).overflow_hidden())
                .children(r.hits.iter().map(|h| {
                    div()
                        .flex_none()
                        .px(px(5.))
                        .rounded_sm()
                        .border_1()
                        .border_color(rgb(mix(GREEN(), BG(), 0.35)))
                        .font_family(ui::markdown_view::MONO)
                        .text_size(px(10.5))
                        .text_color(rgb(GREEN()))
                        .child(h.clone())
                }))
                .child(div().flex_1().min_w_0().truncate().text_size(px(11.5)).text_color(rgb(FAINT())).child(r.project.clone()))
                .child(div().flex_none().px_1().rounded_sm().bg(rgb(BG())).text_size(px(10.5)).text_color(rgb(DIM())).child(r.host.clone()))
                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                    if this.active != row {
                        this.active = row;
                        cx.notify();
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.choose(row, cx);
                    }),
                )
        });
        div()
            .id("switcher")
            .key_context("Switcher")
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                let n = this.model(cx).results.len();
                this.active = (this.active + 1).min(n.saturating_sub(1));
                cx.stop_propagation();
                cx.notify();
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                this.active = this.active.saturating_sub(1);
                cx.stop_propagation();
                cx.notify();
            }))
            .capture_action(cx.listener(|this, _: &Enter, _, cx| {
                cx.stop_propagation();
                let a = this.active;
                this.choose(a, cx);
            }))
            .capture_action(cx.listener(|_, _: &Escape, _, cx| {
                cx.stop_propagation();
                cx.emit(SwitcherEvent::Close);
            }))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(SwitcherEvent::Close)))
            .w(px(620.))
            .flex()
            .flex_col()
            .rounded_lg()
            .bg(rgb(PANEL()))
            .border_1()
            .border_color(rgb(BORDER()))
            .shadow_lg()
            .text_size(px(13.))
            .child(
                div()
                    .mx_2()
                    .mt_2()
                    .mb_1()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(SURFACE()))
                    .child(Textarea::new(&self.input).appearance(false)),
            )
            .child(match m.status {
                Some(t) => div().px_3().py_2().text_color(rgb(DIM())).child(t).into_any_element(),
                None => div().id("switcher-list").flex().flex_col().max_h(px(400.)).overflow_y_scroll().children(rows).into_any_element(),
            })
            .child(div().h(px(6.)))
    }
}
