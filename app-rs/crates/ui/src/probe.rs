//! Scripted interaction checks for a chat list, used by the `--bench` mode
//! and the M1 bake-off so both renderers get the exact same test: drag-select
//! from one message to another with synthetic mouse events, copy with the
//! keyboard, scroll the selected rows out of view and back, copy again.
//! The system clipboard is saved first and restored afterwards.

use gpui::{
    point, px, AnyWindowHandle, AsyncApp, ClipboardItem, Keystroke, ListOffset, ListState, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point,
};
use std::time::Duration;

#[derive(Debug, Default)]
pub struct ProbeReport {
    /// Copied right after the drag.
    pub copied: String,
    /// Copied while the selected rows are scrolled out of view.
    pub copied_scrolled_away: String,
    /// Copied after scrolling back.
    pub copied_after_return: String,
}

impl ProbeReport {
    pub fn print(&self, label: &str) {
        let short = |s: &str| {
            let one = s.replace('\n', "⏎");
            let n = one.chars().count();
            if n > 90 {
                format!("{}… ({} chars)", one.chars().take(90).collect::<String>(), n)
            } else {
                format!("{one:?}")
            }
        };
        eprintln!("[probe {label}] copied after drag:          {}", short(&self.copied));
        eprintln!("[probe {label}] copied while scrolled away: {}", short(&self.copied_scrolled_away));
        eprintln!("[probe {label}] copied after scrolling back: {}", short(&self.copied_after_return));
    }
}

/// Draw one frame now and return its CPU time (render + layout + paint) in ms.
pub fn draw_timed(win: AnyWindowHandle, cx: &mut AsyncApp) -> f64 {
    let t = std::time::Instant::now();
    let _ = win.update(cx, |_, window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    t.elapsed().as_secs_f64() * 1000.0
}

/// "p50 …, p95 …, max …" of millisecond samples.
pub fn stats(v: &mut [f64]) -> String {
    if v.is_empty() {
        return "no samples".into();
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let p = |q: f64| v[((v.len() as f64 - 1.0) * q).round() as usize];
    format!("p50 {:.2} ms, p95 {:.2} ms, max {:.2} ms (n={})", p(0.5), p(0.95), p(1.0), v.len())
}

async fn frame(win: AnyWindowHandle, cx: &mut AsyncApp) {
    let _ = win.update(cx, |_, window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    cx.background_executor().timer(Duration::from_millis(40)).await;
}

async fn send(win: AnyWindowHandle, ev: PlatformInput, cx: &mut AsyncApp) {
    let _ = win.update(cx, |_, window, cx| {
        window.dispatch_event(ev, cx);
    });
    frame(win, cx).await;
}

async fn copy(win: AnyWindowHandle, cx: &mut AsyncApp) -> String {
    cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(String::new())));
    let mods = if cfg!(target_os = "macos") { "cmd-c" } else { "ctrl-c" };
    let _ = win.update(cx, |_, window, cx| {
        if let Ok(k) = Keystroke::parse(mods) {
            window.dispatch_keystroke(k, cx);
        }
    });
    frame(win, cx).await;
    cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text())).unwrap_or_default()
}

fn text_point(list: &ListState, ix: usize, dx: f32) -> Option<Point<Pixels>> {
    let b = list.bounds_for_item(ix)?;
    Some(point(b.left() + px(dx), b.top() + px(18.)))
}

/// Select from item `from` to item `to` (both must be visible after
/// scrolling `from` to the top) and copy, then scroll away and back.
pub async fn drag_select_and_copy(win: AnyWindowHandle, list: ListState, from: usize, to: usize, cx: &mut AsyncApp) -> ProbeReport {
    let saved = cx.update(|cx| cx.read_from_clipboard());
    let mut r = ProbeReport::default();
    list.scroll_to(ListOffset { item_ix: from, offset_in_item: px(0.) });
    frame(win, cx).await;
    frame(win, cx).await;
    let (Some(a), Some(b)) = (text_point(&list, from, 40.), text_point(&list, to, 80.)) else {
        eprintln!("[probe] items {from}/{to} not laid out");
        return r;
    };
    let m = Modifiers::default();
    send(win, PlatformInput::MouseMove(MouseMoveEvent { position: a, pressed_button: None, modifiers: m }), cx).await;
    send(
        win,
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: a,
            modifiers: m,
            click_count: 1,
            first_mouse: false,
        }),
        cx,
    )
    .await;
    for i in 1..=8 {
        let t = i as f32 / 8.0;
        let p = point(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
        send(win, PlatformInput::MouseMove(MouseMoveEvent { position: p, pressed_button: Some(MouseButton::Left), modifiers: m }), cx)
            .await;
    }
    send(win, PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: b, modifiers: m, click_count: 1 }), cx).await;
    r.copied = copy(win, cx).await;

    list.scroll_to(ListOffset { item_ix: from + 300, offset_in_item: px(0.) });
    frame(win, cx).await;
    frame(win, cx).await;
    r.copied_scrolled_away = copy(win, cx).await;

    list.scroll_to(ListOffset { item_ix: from, offset_in_item: px(0.) });
    frame(win, cx).await;
    frame(win, cx).await;
    r.copied_after_return = copy(win, cx).await;

    cx.update(|cx| cx.write_to_clipboard(saved.unwrap_or_else(|| ClipboardItem::new_string(String::new()))));
    r
}
