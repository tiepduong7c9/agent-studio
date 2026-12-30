//! Renders the `studio_core::markdown` block model with selectable text
//! (CHAT-008/009/010/011). Every text block, code block and table cell is
//! one [`SelectableText`] fragment, numbered in `Block::fragments()` order so
//! the view's selection maps 1:1 onto what is drawn.

use crate::code::{self, HighlightCache};
use crate::selectable_text::{FragKey, SelectableText, TextColors, TextRegistry};
use crate::theme;
use gpui::{div, prelude::*, px, rgb, AnyElement, App, ClipboardItem, FontWeight, SharedString, Window};
use std::cell::RefCell;
use std::time::Duration;
use studio_core::markdown::{Align, Block, BlockKind, Body, Marker};
use studio_core::selection::Selection;

pub const MONO: &str = "Menlo";

/// What a markdown view needs from its owner.
pub struct MdContext<'a> {
    pub row: usize,
    /// Fragment number of the first block (when the row has text before the markdown).
    pub first_frag: usize,
    /// Prefix for element ids (unique per row, e.g. the item id).
    pub id: &'a str,
    pub selection: Option<Selection>,
    pub registry: &'a TextRegistry,
    pub highlights: &'a HighlightCache,
    /// The rendered images of these blocks, in `markdown::images` order
    /// (MEDIA-001; the owner loads and draws them). Taken as they're placed.
    pub images: Option<&'a RefCell<Vec<Option<AnyElement>>>>,
}

/// A code block's text: syntax-highlighted when the language is known.
pub fn code_text(key: FragKey, lang: &str, text: &str, ctx: &MdContext<'_>) -> SelectableText {
    let hl = ctx.highlights.get(lang, text).map(|h| code::styles(&h)).unwrap_or_default();
    let sel = ctx.selection.and_then(|s| s.frag_range(key.row, key.frag, text));
    SelectableText::highlighted(key, text.to_string(), hl, ctx.registry).selected(sel).selection_color(text_colors().selection)
}

/// `html` fences: until the in-app preview (Phase 5, MEDIA-007) the source is
/// shown and "Open in browser" writes it to a temp file for the system browser.
fn open_html_button(id: SharedString, source: String) -> AnyElement {
    div()
        .id(id)
        .px_2()
        .py(px(1.))
        .rounded_md()
        .text_size(px(11.))
        .text_color(rgb(theme::DIM()))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(theme::SURFACE())))
        .child("Open in browser")
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, _, cx| {
            let doc = studio_core::html::html_document(&source);
            let mut h = std::collections::hash_map::DefaultHasher::new();
            std::hash::Hash::hash(&doc, &mut h);
            let path = std::env::temp_dir().join(format!("agent-studio-html-{:016x}.html", std::hash::Hasher::finish(&h)));
            match std::fs::write(&path, doc) {
                Ok(()) => cx.open_url(&format!("file://{}", path.display())),
                Err(e) => eprintln!("[html] can't write {}: {e}", path.display()),
            }
        })
        .into_any_element()
}

pub fn text_colors() -> TextColors {
    TextColors {
        link: rgb(theme::ACCENT()).into(),
        code_fg: rgb(theme::CODE_FG()).into(),
        code_bg: rgb(theme::SURFACE()).into(),
        selection: gpui::rgba(theme::SELECTION()).into(),
    }
}

/// A small "Copy" button that copies `text` and shows "Copied" for 1.2 s (CHAT-009).
pub fn copy_button(id: SharedString, text: String, window: &mut Window, cx: &mut App) -> AnyElement {
    let copied = window.use_keyed_state(id.clone(), cx, |_, _| false);
    let is_copied = *copied.read(cx);
    div()
        .id(id)
        .px_2()
        .py(px(1.))
        .rounded_md()
        .text_size(px(11.))
        .text_color(rgb(if is_copied { theme::GREEN() } else { theme::DIM() }))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(theme::SURFACE())))
        .child(if is_copied { "✓ Copied" } else { "Copy" })
        // Don't start a text selection under the button.
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
            copied.update(cx, |c, cx| {
                *c = true;
                cx.notify();
            });
            let copied = copied.downgrade();
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_millis(1200)).await;
                let _ = copied.update(cx, |c, cx| {
                    *c = false;
                    cx.notify();
                });
            })
            .detach();
        })
        .into_any_element()
}

pub fn render(blocks: &[Block], ctx: &MdContext<'_>, window: &mut Window, cx: &mut App) -> AnyElement {
    let colors = text_colors();
    let mut frag = ctx.first_frag;
    let mut next = |len: usize| {
        let k = FragKey { row: ctx.row, frag };
        frag += 1;
        (k, len)
    };
    let sel = |k: FragKey, text: &str| ctx.selection.and_then(|s| s.frag_range(k.row, k.frag, text));
    let mut children: Vec<AnyElement> = Vec::with_capacity(blocks.len());
    let mut image_ix = 0;
    for (bi, b) in blocks.iter().enumerate() {
        let el: AnyElement = match &b.body {
            Body::Text { kind, inline } => {
                let (k, _) = next(inline.text.len());
                let text = SelectableText::inline(k, inline, MONO, &colors, ctx.registry).selected(sel(k, &inline.text));
                match kind {
                    BlockKind::Paragraph => div().child(text).into_any_element(),
                    BlockKind::Heading(h) => {
                        let size = match h {
                            1 => px(20.),
                            2 => px(17.),
                            3 => px(15.),
                            _ => px(14.),
                        };
                        div().pt_1().text_size(size).font_weight(FontWeight::BOLD).child(text).into_any_element()
                    }
                    BlockKind::Item { depth, marker } => {
                        let (m, color) = match marker {
                            Marker::Bullet => ("•".to_string(), theme::DIM()),
                            Marker::Ordered(n) => (format!("{n}."), theme::DIM()),
                            Marker::Task(true) => ("☑".to_string(), theme::GREEN()),
                            Marker::Task(false) => ("☐".to_string(), theme::DIM()),
                        };
                        div()
                            .flex()
                            .flex_row()
                            .gap_2()
                            .pl(px(22. * *depth as f32))
                            .child(div().flex_none().min_w(px(16.)).text_color(rgb(color)).child(m))
                            .child(div().flex_1().min_w_0().child(text))
                            .into_any_element()
                    }
                }
            }
            Body::Code { lang, text, file } => {
                let (k, _) = next(text.len());
                let st = if file.is_some() {
                    SelectableText::new(k, text.clone(), ctx.registry)
                        .selected(sel(k, text))
                        .selection_color(colors.selection)
                        .whole_link(true, text.len())
                } else {
                    code_text(k, lang, text, ctx)
                };
                let id = SharedString::from(format!("{}-code{bi}", ctx.id));
                let html = studio_core::html::is_html_lang(lang).then(|| open_html_button(format!("{id}-html").into(), text.clone()));
                div()
                    .flex()
                    .flex_col()
                    .rounded_md()
                    .bg(rgb(theme::PANEL()))
                    .border_1()
                    .border_color(rgb(theme::SURFACE()))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .px_2()
                            .pt_1()
                            .child(div().text_size(px(11.)).text_color(rgb(theme::DIM())).child(lang.clone()))
                            .child(div().flex().gap_1().children(html).child(copy_button(id, text.clone(), window, cx))),
                    )
                    .child(
                        div()
                            .px_3()
                            .pb_2()
                            .font_family(MONO)
                            .text_size(px(12.5))
                            .when(file.is_some(), |d| d.text_color(rgb(theme::ACCENT())))
                            .child(st),
                    )
                    .into_any_element()
            }
            Body::Table { aligns, header, rows } => {
                let ncols = aligns.len().max(header.len()).max(1);
                let mut table = div().flex().flex_col().border_1().border_color(rgb(theme::BORDER())).rounded_sm();
                for (ri, cells) in std::iter::once(header).chain(rows.iter()).enumerate() {
                    let mut r = div().flex().flex_row().when(ri > 0, |d| d.border_t_1().border_color(rgb(theme::BORDER())));
                    if ri == 0 {
                        r = r.bg(rgb(theme::PANEL())).font_weight(FontWeight::BOLD);
                    }
                    for ci in 0..ncols {
                        let cell = div()
                            .flex_1()
                            .min_w_0()
                            .px_2()
                            .py_1()
                            .when(ci > 0, |d| d.border_l_1().border_color(rgb(theme::BORDER())))
                            .when(matches!(aligns.get(ci), Some(Align::Right)), |d| d.flex().justify_end())
                            .when(matches!(aligns.get(ci), Some(Align::Center)), |d| d.flex().justify_center());
                        let cell = match cells.get(ci) {
                            Some(inl) => {
                                let (k, _) = next(inl.text.len());
                                cell.child(SelectableText::inline(k, inl, MONO, &colors, ctx.registry).selected(sel(k, &inl.text)))
                            }
                            None => cell,
                        };
                        r = r.child(cell);
                    }
                    table = table.child(r);
                }
                table.into_any_element()
            }
            Body::Rule => div().my_1().h(px(1.)).bg(rgb(theme::BORDER())).into_any_element(),
            Body::Image { alt, .. } => {
                let el = ctx.images.and_then(|v| v.borrow_mut().get_mut(image_ix).and_then(Option::take));
                image_ix += 1;
                el.unwrap_or_else(|| div().text_color(rgb(theme::DIM())).child(format!("🖼 {alt}")).into_any_element())
            }
        };
        let el = if b.quote > 0 {
            div()
                .border_l_2()
                .border_color(rgb(theme::BORDER()))
                .pl_3()
                .ml(px(12. * (b.quote - 1) as f32))
                .text_color(rgb(theme::QUOTE()))
                .child(el)
                .into_any_element()
        } else {
            el
        };
        let indent = match &b.body {
            Body::Text { kind: BlockKind::Item { .. }, .. } => 0,
            _ => b.indent,
        };
        children.push(if indent > 0 { div().pl(px(24. * indent as f32)).child(el).into_any_element() } else { el });
    }
    div().flex().flex_col().gap_2().children(children).into_any_element()
}
