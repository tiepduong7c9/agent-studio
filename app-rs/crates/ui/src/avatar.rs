//! A character's avatar (CHAR-001/002): its animal face on a round white
//! disc with a faint hairline, the face inset 8 %, optionally moving
//! (`studio_core::motion`). The status dot on its corner (ROSTER-009) and the
//! strip's dot with the running pulse are here too.

use crate::assets::animal_path;
use gpui::{div, img, prelude::*, px, rgb, rgba, Div, ObjectFit, StyledImage};
use studio_core::motion::{dot_pulse, Frame, STILL};

/// The avatar `size` px wide, face transformed by `frame` (STILL for none).
/// `dim` greys it out (Recent cards: opacity 0.6, grayscale).
pub fn avatar(animal: &str, size: f32, frame: Frame, dim: bool) -> Div {
    let face = size * 0.84;
    let (w, h) = (face * frame.sx, face * frame.sy);
    // Scale about the chin (transform-origin 50% 90%), then translate.
    let left = (size - w) / 2.0 + frame.dx * face;
    let top = size * 0.08 + (face - h) * 0.9 + frame.dy * face;
    div()
        .relative()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .bg(rgb(0xffffff))
        .border_1()
        .border_color(rgba(0x00000014))
        .when(dim, |d| d.opacity(0.6))
        .child(
            img(animal_path(animal))
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(w))
                .h(px(h))
                .object_fit(ObjectFit::Fill)
                .grayscale(dim),
        )
}

/// A still avatar.
pub fn still(animal: &str, size: f32) -> Div {
    avatar(animal, size, STILL, false)
}

/// A status dot of `size` px in `color`; `pulse_ms` (Some for running) adds
/// the expanding ring at that point of its 1.4 s cycle. `ring` draws a border
/// in the background colour around it (the roster's dot on the avatar corner).
pub fn status_dot(size: f32, color: u32, pulse_ms: Option<u64>, ring: Option<u32>) -> Div {
    let mut d = div().relative().flex_none().size(px(size)).rounded_full().bg(rgb(color));
    if let Some(bg) = ring {
        d = d.border_2().border_color(rgb(bg));
    }
    if let Some(t) = pulse_ms {
        let (spread, alpha) = dot_pulse(t);
        if alpha > 0.0 {
            let a = (alpha * 255.0) as u32;
            d = d.child(
                div()
                    .absolute()
                    .left(px(-spread))
                    .top(px(-spread))
                    .size(px(size + spread * 2.0))
                    .rounded_full()
                    .border_2()
                    .border_color(rgba((color << 8) | a)),
            );
        }
    }
    d
}
