//! `--bench`: a 5 000-item synthetic thread (no engine), then a long reply
//! streamed into it at 60 chunks/s. Prints load time, per-chunk update time
//! (model apply + row rebuild) and per-frame CPU time (render → paint), then
//! quits. Run it in release: `cargo run --release -p agent-studio-gpui -- --bench`.

use crate::thread_view::ThreadView;
use gpui::{div, prelude::*, rgb, Context, Entity, Window};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use studio_core::thread::ThreadModel;
use ui::theme::*;

pub const ITEMS: usize = 5_000;
const CHUNKS: usize = 300;

const SAMPLES: [&str; 6] = [
    "Here is **bold**, *italic* and `code`, with a link to https://example.com.",
    "## Plan\n\n1. Read the file\n2. Change it\n   - carefully\n3. Test\n\n- [x] done\n- [ ] todo",
    "| a | b |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |",
    "```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n\nThat prints hi.",
    "> A quote with `code`\n\nand a paragraph after it that is a little longer so that it wraps onto a second line in a normal window.",
    "Short answer.",
];

fn chunk(text: &str) -> Value {
    json!({"type":"acp_update","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}})
}

/// Events producing exactly `n` items (user/assistant pairs, some thoughts and tools).
pub fn synthetic_events(n: usize) -> Vec<Value> {
    let mut ev = Vec::new();
    let mut items = 0;
    let mut seq = 1;
    while items < n {
        let k = items / 2;
        ev.push(json!({"type":"acp_user","seq":seq,"blocks":[{"type":"text","text":format!("Question {k}: what about {}?", SAMPLES[k % 6].len())}]}));
        seq += 1;
        items += 1;
        if items >= n {
            break;
        }
        match k % 10 {
            3 => ev.push(json!({"type":"acp_update","seq":seq,"rxAt":1000,"update":{"sessionUpdate":"agent_thought_chunk","content":{"text":"Thinking about it…"}}})),
            7 => ev.push(json!({"type":"acp_update","seq":seq,"update":{"sessionUpdate":"tool_call","toolCallId":format!("t{k}"),"title":"Read src/main.rs","status":"completed"}})),
            _ => {
                let mut e = chunk(SAMPLES[k % 6]);
                e["seq"] = json!(seq);
                ev.push(e)
            }
        }
        seq += 1;
        items += 1;
    }
    ev
}

/// The streamed reply: a long markdown text cut into word-sized chunks.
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

pub struct Bench {
    view: Entity<ThreadView>,
}

impl Bench {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let win = window.window_handle();
        let view = cx.new(ThreadView::new);
        let t0 = Instant::now();
        let events = synthetic_events(ITEMS);
        let mut model = ThreadModel::new();
        let mut delta = studio_core::thread::Delta::NONE;
        for e in &events {
            delta = delta.then(&model.apply(e));
        }
        let t_model = t0.elapsed();
        view.update(cx, |tv, cx| tv.apply(&model.items, &delta, cx));
        let t_load = t0.elapsed();
        eprintln!(
            "[bench] {} items from {} events: model {:?}, + rows/markdown {:?}",
            model.items.len(),
            events.len(),
            t_model,
            t_load - t_model
        );
        let v = view.clone();
        let list = view.read(cx).list_state();
        cx.spawn(async move |_, cx| {
            // Let the first frames settle.
            cx.background_executor().timer(Duration::from_millis(800)).await;
            let mut model = model;
            let mut updates = Vec::new();
            let mut frames = Vec::new();
            let started = Instant::now();
            for c in reply_chunks() {
                let t = Instant::now();
                let d = model.apply(&chunk(&c));
                v.update(cx, |tv, cx| tv.apply(&model.items, &d, cx));
                updates.push(t.elapsed().as_secs_f64() * 1000.0);
                // Draw every chunk explicitly (macOS skips frames for hidden windows).
                frames.push(ui::probe::draw_timed(win, cx));
                cx.background_executor().timer(Duration::from_millis(16)).await;
            }
            let elapsed = started.elapsed().as_secs_f64();
            eprintln!("[bench] own renderer: streamed {} chunks into {} items in {:.2}s", updates.len(), model.items.len(), elapsed);
            eprintln!("[bench] per-chunk update (apply + tail re-parse + splice): {}", ui::probe::stats(&mut updates));
            eprintln!("[bench] frame CPU (window.draw: render + layout + paint): {}", ui::probe::stats(&mut frames));
            // Selection across messages, also while they are scrolled out of view.
            let r = ui::probe::drag_select_and_copy(win, list, 1000, 1002, cx).await;
            r.print("own renderer");
            cx.update(|cx| cx.quit());
        })
        .detach();
        Bench { view }
    }
}

impl Render for Bench {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().flex().flex_col().size_full().bg(rgb(BG())).text_color(rgb(TEXT())).text_size(gpui::px(13.5)).child(self.view.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthetic_thread_has_the_requested_size() {
        assert_eq!(studio_core::thread::build_thread(&synthetic_events(ITEMS)).len(), ITEMS);
        assert!((CHUNKS * 8 / 10..=CHUNKS).contains(&reply_chunks().len()));
    }

    /// The model side of the bench without a window:
    /// `cargo test --release -p agent-studio-gpui -- --ignored --nocapture bench_model`.
    #[test]
    #[ignore]
    fn bench_model() {
        use studio_core::markdown;
        use studio_core::thread::ThreadItem;
        let events = synthetic_events(ITEMS);
        let t = Instant::now();
        let mut model = ThreadModel::new();
        for e in &events {
            model.apply(e);
        }
        let t_apply = t.elapsed();
        let t = Instant::now();
        let blocks: usize = model
            .items
            .iter()
            .map(|i| match i {
                ThreadItem::Assistant { text, .. } => markdown::parse(text).len(),
                _ => 0,
            })
            .sum();
        let t_parse = t.elapsed();
        let mut updates = Vec::new();
        let mut prev = Vec::new();
        let mut text = String::new();
        for c in reply_chunks() {
            let t = Instant::now();
            model.apply(&chunk(&c));
            text.push_str(&c);
            prev = markdown::reparse_tail(&prev, &text);
            updates.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        eprintln!("[bench_model] apply {} events: {t_apply:?}; parse all replies ({blocks} blocks): {t_parse:?}", events.len());
        eprintln!("[bench_model] streaming chunk (apply + reparse_tail): {}", ui::probe::stats(&mut updates));
    }
}
