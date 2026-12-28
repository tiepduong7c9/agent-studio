//! `AGENT_STUDIO_PROBE=stress`: the real-shape demo (many sessions, a thread
//! of ~1,100 rows with long outputs, images and non-ASCII text) driven the way
//! a person uses it — mouse-wheel scrolling up and down while a reply streams,
//! a drag-selection past the thread's edge, the ↓ button, the lightbox,
//! rapid session switches and window resizes — all through the real window
//! event dispatch. It guards the GPUI list re-entrancy crash ("RefCell already
//! mutably borrowed", list.rs) the M5 scroll handler caused: any such panic
//! aborts the process, so the probe passing means none happened.

use super::P;
use crate::workspace::{REAL_SHAPE_ROUNDS, REAL_SHAPE_SESSION};
use gpui::{
    point, px, size, AsyncApp, Bounds, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point,
    ScrollDelta, ScrollEvent,
};

impl P {
    pub(super) fn dispatch(&self, cx: &mut AsyncApp, ev: PlatformInput) {
        cx.update(|cx| {
            let _ = self.w.update(cx, |_, window, cx| {
                window.dispatch_event(ev, cx);
            });
        });
    }

    pub(super) fn mouse_move(&self, cx: &mut AsyncApp, at: Point<Pixels>, pressed: Option<MouseButton>) {
        self.dispatch(
            cx,
            PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: pressed, modifiers: Modifiers::default() }),
        );
    }

    /// One wheel notch at `at`: positive `dy` scrolls up (towards older rows).
    pub(super) async fn wheel(&self, cx: &mut AsyncApp, at: Point<Pixels>, dy: f32) {
        self.mouse_move(cx, at, None);
        self.dispatch(
            cx,
            PlatformInput::Scroll(ScrollEvent { position: at, delta: ScrollDelta::Pixels(point(px(0.), px(dy))), ..Default::default() }),
        );
        // A frame between notches, as with a real wheel (the list scrolls from its last layout).
        self.wait(cx, 8).await;
    }

    pub(super) fn click_at(&self, cx: &mut AsyncApp, at: Point<Pixels>) {
        let m = Modifiers::default();
        self.mouse_move(cx, at, None);
        self.dispatch(
            cx,
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: m,
                click_count: 1,
                first_mouse: false,
            }),
        );
        self.dispatch(cx, PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: at, modifiers: m, click_count: 1 }));
    }

    fn viewport(&self, cx: &mut AsyncApp) -> Bounds<Pixels> {
        cx.update(|cx| self.ws.read(cx).probe_thread_view().read(cx).list_state().viewport_bounds())
    }

    /// (following, top row, rows, working, lightbox)
    fn scroll_state(&self, cx: &mut AsyncApp) -> (bool, usize, usize, bool, bool) {
        cx.update(|cx| self.ws.read(cx).probe_thread_view().read(cx).probe_scroll())
    }
}

fn center(b: Bounds<Pixels>) -> Point<Pixels> {
    point(b.left() + b.size.width / 2., b.top() + b.size.height / 2.)
}

pub async fn steps(p: &mut P, cx: &mut AsyncApp) {
    p.until_long(cx, "M1 demo session open", |p, cx| p.ws.read(cx).probe_thread().1 >= 8).await;

    // The big session: seeded after the small demo, its "demo-big" turn runs on.
    p.open(cx, REAL_SHAPE_SESSION).await;
    let want = REAL_SHAPE_ROUNDS * 5;
    for _ in 0..4 {
        if cx.update(|cx| p.ws.read(cx).probe_thread().1) >= want {
            break;
        }
        p.until_long(cx, "(waiting for the big thread)", |p, cx| p.ws.read(cx).probe_thread().1 >= want).await;
    }
    p.until_long(cx, "real-shape turn finished", |p, cx| p.ws.read(cx).probe_status().as_deref() == Some("idle")).await;
    let rows = p.scroll_state(cx).2;
    p.check(&format!("real-shape thread has ≥{want} rows ({rows})"), rows >= want, "");
    let names = cx.update(|cx| p.ws.read(cx).probe_sessions().1);
    p.check(&format!("real-shape demo seeded many sessions ({})", names.len()), names.len() >= 30, &format!("{names:?}"));

    // 1. Mouse-wheel up through the thread: the M5 crash (the list's scroll
    //    handler asked the list whether it follows the tail mid-scroll).
    let vp = p.viewport(cx);
    let mid = center(vp);
    for _ in 0..40 {
        p.wheel(cx, mid, 240.).await;
    }
    p.wait(cx, 60).await;
    let (following, top, rows, _, _) = p.scroll_state(cx);
    p.check("wheel up: no crash, stopped following", !following && top + 20 < rows, &format!("top={top} rows={rows}"));
    // The bookmark offer appears after a pause while scrolled up.
    p.wait(cx, 1300).await;
    for _ in 0..40 {
        p.wheel(cx, mid, -240.).await;
    }
    p.wait(cx, 60).await;
    p.check("wheel down: no crash", true, "");

    // 2. Stream a long reply while wheeling up and down.
    let before = p.scroll_state(cx).2;
    p.ws_do(cx, |ws, _, cx| ws.probe_prompt("demo-live 80", cx));
    p.until(cx, "live turn streaming", |p, cx| p.ws.read(cx).probe_status().as_deref() == Some("working")).await;
    for round in 0..12 {
        let dy = if round % 2 == 0 { 300. } else { -200. };
        for _ in 0..8 {
            p.wheel(cx, mid, dy).await;
        }
        p.wait(cx, 50).await;
    }
    let (following, _, rows, working, _) = p.scroll_state(cx);
    p.check(
        "stream + wheel: no crash, rows grow",
        rows > before,
        &format!("rows {before} → {rows} working={working} following={following}"),
    );

    // 3. The ↓ button (bottom right of the thread, over the list) re-follows.
    for _ in 0..10 {
        p.wheel(cx, mid, 400.).await;
    }
    p.wait(cx, 60).await;
    let vp = p.viewport(cx);
    let (following, top, rows, working, _) = p.scroll_state(cx);
    p.check("scrolled up while streaming: ↓ button shown", !following, &format!("top={top} rows={rows}"));
    // The thread is the list plus the "Working…" line (~26 px) while working.
    let bottom = if working { vp.bottom() + px(26.) } else { vp.bottom() };
    p.click_at(cx, point(vp.right() - px(36.), bottom - px(28.)));
    p.wait(cx, 60).await;
    let (following, top, rows, _, _) = p.scroll_state(cx);
    p.check("↓ button re-follows the tail", following, &format!("top={top} rows={rows} working={working}"));

    // 4. Drag-select from a row past the bottom edge (auto-scroll) with a wheel notch mid-drag.
    for _ in 0..6 {
        p.wheel(cx, mid, 400.).await;
    }
    p.wait(cx, 60).await;
    let vp = p.viewport(cx);
    // Start on painted text: what sits at a fixed spot depends on how far the
    // stream has scrolled, and a tool header or an image starts no selection
    // (by design) — the old fixed point made this check flaky.
    let start = cx
        .update(|cx| p.ws.read(cx).probe_thread_view().read(cx).probe_text_point(vp))
        .unwrap_or(point(vp.left() + px(60.), vp.top() + px(30.)));
    let m = Modifiers::default();
    p.mouse_move(cx, start, None);
    p.dispatch(
        cx,
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: start,
            modifiers: m,
            click_count: 1,
            first_mouse: false,
        }),
    );
    for i in 0..16 {
        let y = vp.bottom() + px(10. + 4. * i as f32);
        p.mouse_move(cx, point(vp.left() + px(200.), y), Some(MouseButton::Left));
        if i == 8 {
            p.dispatch(
                cx,
                PlatformInput::Scroll(ScrollEvent {
                    position: mid,
                    delta: ScrollDelta::Pixels(point(px(0.), px(-120.))),
                    ..Default::default()
                }),
            );
        }
        p.wait(cx, 20).await;
    }
    let end = point(vp.left() + px(200.), vp.bottom() + px(70.));
    p.dispatch(cx, PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: end, modifiers: m, click_count: 1 }));
    p.wait(cx, 60).await;
    let sel = cx.update(|cx| p.ws.read(cx).probe_thread_view().read(cx).selected_text());
    let state = cx.update(|cx| p.ws.read(cx).probe_thread_view().read(cx).probe_selection());
    p.check(
        &format!("drag past the edge selects ({} chars)", sel.chars().count()),
        !sel.is_empty(),
        &format!("pressed at {start:?}; {state}"),
    );

    // 5. Resize while streaming and scrolled up.
    for (w, h) in [(700., 520.), (1300., 900.), (900., 640.), (1100., 820.)] {
        cx.update(|cx| {
            let _ = p.w.update(cx, |_, window, _| window.resize(size(px(w), px(h))));
        });
        p.wait(cx, 120).await;
        let mid = center(p.viewport(cx));
        p.wheel(cx, mid, 200.).await;
        p.wheel(cx, mid, -100.).await;
    }
    p.check("resize + wheel: no crash", true, "");

    // 6. Rapid session switches with wheel notches in between.
    let others = ["M1 thread demo", "M3 tool cards", "M4 images", "fix-login-bug"];
    for i in 0..12 {
        let name = if i % 2 == 0 { REAL_SHAPE_SESSION } else { others[(i / 2) % others.len()] };
        p.ws_do(cx, |ws, window, cx| ws.probe_select_name(name, window, cx));
        p.wait(cx, 30).await;
        let mid = center(p.viewport(cx));
        p.wheel(cx, mid, 300.).await;
        p.wheel(cx, mid, -150.).await;
    }
    p.open(cx, REAL_SHAPE_SESSION).await;
    p.until_long(cx, "big thread back after switching", |p, cx| p.ws.read(cx).probe_thread().1 >= want).await;

    // 7. The lightbox over the big thread: wheel and Escape.
    let opened = p.tv_do(cx, |tv, window, cx| tv.open_gallery_at(0, window, cx)).unwrap_or(false);
    p.wait(cx, 100).await;
    let mid = center(p.viewport(cx));
    p.wheel(cx, mid, 200.).await;
    p.key(cx, "escape");
    p.wait(cx, 100).await;
    let lightbox = p.scroll_state(cx).4;
    p.check("lightbox opens and closes over the big thread", opened && !lightbox, &format!("opened={opened} still open={lightbox}"));

    // 8. Back at the bottom; the live turn ends (cancel if it still runs).
    p.ws_do(cx, |ws, _, cx| ws.probe_composer_event(crate::composer::ComposerEvent::Cancel, cx));
    p.until_long(cx, "live turn over", |p, cx| p.ws.read(cx).probe_status().as_deref() == Some("idle")).await;
    p.tv_do(cx, |tv, _, cx| tv.stick_to_bottom(cx));
    p.wait(cx, 100).await;
    let (following, ..) = p.scroll_state(cx);
    p.check("follows the tail again at the end", following, "");
}
