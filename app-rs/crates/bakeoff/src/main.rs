//! M1 bake-off, gpui-component side: a 5 000-message list where every row is
//! `TextView::markdown(..).selectable(true)`, a long reply streamed into the
//! last row at 60 chunks/s, then the same selection probe as the app's
//! `--bench` (`ui::probe`). Run in release:
//! `cargo run --release -p bakeoff`. Results: docs/m1-bakeoff.md.

use gpui::{
    div, list, prelude::*, px, rgb, App, Bounds, Context, ListAlignment, ListState, SharedString, Window, WindowBounds, WindowOptions,
};
use gpui_component::text::TextView;
use gpui_component::Root;
use gpui_platform::application;
use std::time::{Duration, Instant};

const ITEMS: usize = 5_000;
const CHUNKS: usize = 300;

// Same content as the app's bench (crates/app/src/bench.rs).
const SAMPLES: [&str; 6] = [
    "Here is **bold**, *italic* and `code`, with a link to https://example.com.",
    "## Plan\n\n1. Read the file\n2. Change it\n   - carefully\n3. Test\n\n- [x] done\n- [ ] todo",
    "| a | b |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |",
    "```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n\nThat prints hi.",
    "> A quote with `code`\n\nand a paragraph after it that is a little longer so that it wraps onto a second line in a normal window.",
    "Short answer.",
];

fn messages() -> Vec<SharedString> {
    (0..ITEMS)
        .map(|i| {
            let k = i / 2;
            if i % 2 == 0 {
                format!("Question {k}: what about {}?", SAMPLES[k % 6].len()).into()
            } else {
                SAMPLES[k % 6].into()
            }
        })
        .collect()
}

fn reply_chunks() -> Vec<String> {
    let mut text = String::new();
    for i in 0..40 {
        text.push_str(SAMPLES[i % 6]);
        text.push_str("\n\n");
    }
    let per = text.len().div_ceil(CHUNKS);
    let mut out = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let mut end = (start + per).min(text.len());
        while !text.is_char_boundary(end) {
            end += 1;
        }
        out.push(text[start..end].to_string());
        start = end;
    }
    out
}

struct Thread {
    msgs: Vec<SharedString>,
    list: ListState,
}

impl Render for Thread {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(rgb(0x1e1e2e)).text_color(rgb(0xcdd6f4)).text_size(px(13.5)).child(
            list(
                self.list.clone(),
                cx.processor(|this, ix: usize, _window, _cx| {
                    div()
                        .w_full()
                        .px_5()
                        .py_2()
                        .child(TextView::markdown(("msg", ix), this.msgs[ix].clone()).selectable(true))
                        .into_any_element()
                }),
            )
            .size_full(),
        )
    }
}

fn main() {
    application().run(|cx: &mut App| {
        gpui_component::init(cx);
        let bounds = Bounds::new(gpui::point(px(80.), px(80.)), gpui::size(px(900.), px(800.)));
        let open = cx.open_window(
            WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), focus: true, ..Default::default() },
            |window, cx| {
                let t0 = Instant::now();
                let msgs = messages();
                let list = ListState::new(msgs.len(), ListAlignment::Top, px(600.));
                list.set_follow_mode(gpui::FollowMode::Tail);
                let view = cx.new(|_| Thread { msgs, list });
                eprintln!("[bakeoff] {ITEMS} messages set up in {:?}", t0.elapsed());
                cx.new(|cx| Root::new(view, window, cx))
            },
        );
        cx.activate(true);
        cx.spawn(async move |cx| {
            let Ok(window) = open.await else { return };
            let win: gpui::AnyWindowHandle = window.into();
            let first = ui::probe::draw_timed(win, cx);
            eprintln!("[bakeoff] first frame {first:.2} ms");
            cx.background_executor().timer(Duration::from_millis(800)).await;
            let Some(view) = window.update(cx, |root, _, _| root.view().clone()).ok().and_then(|v| v.downcast::<Thread>().ok()) else {
                eprintln!("[bakeoff] no view");
                return;
            };
            let list = view.update(cx, |t, _| t.list.clone());
            let (mut updates, mut frames) = (Vec::new(), Vec::new());
            let mut reply = String::new();
            let started = Instant::now();
            for c in reply_chunks() {
                let t = Instant::now();
                reply.push_str(&c);
                let text: SharedString = reply.clone().into();
                view.update(cx, |th, cx| {
                    let last = th.msgs.len() - 1;
                    th.msgs[last] = text;
                    th.list.splice(last..last + 1, 1);
                    cx.notify();
                });
                updates.push(t.elapsed().as_secs_f64() * 1000.0);
                frames.push(ui::probe::draw_timed(win, cx));
                cx.background_executor().timer(Duration::from_millis(16)).await;
            }
            eprintln!(
                "[bakeoff] gpui-component: streamed {} chunks into {ITEMS} items in {:.2}s",
                updates.len(),
                started.elapsed().as_secs_f64()
            );
            eprintln!("[bakeoff] per-chunk update: {}", ui::probe::stats(&mut updates));
            eprintln!("[bakeoff] frame CPU (window.draw: render + layout + paint): {}", ui::probe::stats(&mut frames));
            // Give the background parser time to settle, then the same probe as the app.
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let r = ui::probe::drag_select_and_copy(win, list, 1000, 1002, cx).await;
            r.print("gpui-component");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
