//! The full-window message shown instead of the workspace when the app can't
//! (or mustn't) connect: no installed Agent Studio, another engine build
//! running (PLAN §2.8), or any other startup failure. Texts come from
//! `studio_core::engine_guard`; a Finder-launched app has no visible stderr.

use gpui::{div, prelude::*, px, rgb, Context, IntoElement, Render, Window};
use studio_core::engine_guard::{self, Screen};
use ui::assets::icon;
use ui::theme::*;

pub struct StartupError {
    screen: Screen,
}

impl StartupError {
    pub fn new(screen: Screen) -> StartupError {
        StartupError { screen }
    }
}

/// What to show for a startup error.
pub fn screen_for(e: &anyhow::Error) -> Screen {
    use engine_client::guard::{GuardError, NoEngine};
    if let Some(g) = e.downcast_ref::<GuardError>() {
        return match g {
            GuardError::Conflict(c) => engine_guard::conflict_screen(c),
            GuardError::CannotCheck(why) => engine_guard::cannot_check_screen(why),
        };
    }
    if let Some(n) = e.downcast_ref::<NoEngine>() {
        return engine_guard::no_engine_screen(&n.looked);
    }
    engine_guard::startup_error_screen(&format!("{e:#}"))
}

impl Render for StartupError {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let paragraphs = self.screen.paragraphs.iter().enumerate().map(|(i, p)| {
            div()
                .id(("startup-p", i))
                .text_size(px(13.))
                .line_height(px(19.))
                .text_color(rgb(if i == 0 { TEXT() } else { QUOTE() }))
                .child(p.clone())
        });
        div().size_full().bg(rgb(BG())).flex().items_center().justify_center().child(
            div()
                .w(px(620.))
                .p_6()
                .gap_3()
                .flex()
                .flex_col()
                .rounded_lg()
                .border_1()
                .border_color(rgb(BORDER()))
                .bg(rgb(PANEL()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_size(px(16.))
                        .text_color(rgb(YELLOW()))
                        .child(icon("triangle-alert", px(17.), rgb(YELLOW())))
                        .child(self.screen.title.clone()),
                )
                .children(paragraphs)
                .child(
                    div()
                        .pt_2()
                        .flex()
                        .justify_end()
                        .child(crate::workspace::button("startup-quit", "Quit", ACCENT()).on_click(cx.listener(|_, _, _, cx| cx.quit()))),
                ),
        )
    }
}
