//! Minimal markdown: pulldown-cmark → blocks of styled text, rendered with
//! GPUI's StyledText (highlight ranges + monospace font overrides).
//! Supported: paragraphs, headings, fenced/indented code blocks, bold, italic,
//! inline code, strikethrough, links (styled, not clickable), bullet/ordered
//! lists (nested by indent), block quotes, rules.
//! Missing: tables, images, task lists, clickable links, syntax highlighting,
//! text selection/copy (GPUI's StyledText has no selection).

use gpui::{div, prelude::*, px, rgb, AnyElement, FontStyle, FontWeight, HighlightStyle, SharedString, StrikethroughStyle, StyledText};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::ops::Range;

pub const MONO: &str = "Menlo";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Span {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub link: bool,
    pub strike: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inline {
    pub text: String,
    pub spans: Vec<(Range<usize>, Span)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BlockKind {
    Paragraph,
    Heading(u8),
    Item { depth: usize, marker: String },
    Quote,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Text(BlockKind, Inline),
    Code { lang: String, text: String },
    Rule,
}

pub fn parse(md: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut cur: Option<(BlockKind, Inline)> = None;
    let mut style = Span::default();
    let (mut bold, mut italic, mut link, mut strike) = (0, 0, 0, 0);
    let mut lists: Vec<Option<u64>> = Vec::new();
    let mut quote = 0;
    let mut code: Option<(String, String)> = None;
    let mut heading: Option<u8> = None;

    fn flush(out: &mut Vec<Block>, cur: &mut Option<(BlockKind, Inline)>) {
        if let Some((k, inl)) = cur.take() {
            if !inl.text.trim().is_empty() {
                out.push(Block::Text(k, inl));
            }
        }
    }
    let push_text = |cur: &mut Option<(BlockKind, Inline)>, kind: BlockKind, t: &str, s: Span| {
        let (_, inl) = cur.get_or_insert_with(|| (kind, Inline::default()));
        let start = inl.text.len();
        inl.text.push_str(t);
        if s != Span::default() {
            inl.spans.push((start..inl.text.len(), s));
        }
    };

    for ev in Parser::new_ext(md, Options::ENABLE_STRIKETHROUGH) {
        let default_kind = if let Some(h) = heading {
            BlockKind::Heading(h)
        } else if quote > 0 {
            BlockKind::Quote
        } else {
            BlockKind::Paragraph
        };
        match ev {
            Event::Start(Tag::Paragraph) => {
                if !lists.is_empty() {
                    if let Some((_, inl)) = cur.as_mut() {
                        if !inl.text.is_empty() {
                            inl.text.push('\n');
                        }
                    }
                } else {
                    flush(&mut out, &mut cur);
                }
            }
            Event::End(TagEnd::Paragraph) => {
                if lists.is_empty() {
                    flush(&mut out, &mut cur);
                }
            }
            Event::Start(Tag::Heading { level, .. }) => {
                flush(&mut out, &mut cur);
                heading = Some(match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    _ => 4,
                });
            }
            Event::End(TagEnd::Heading(_)) => {
                if let (Some(h), None) = (heading, cur.as_ref()) {
                    cur = Some((BlockKind::Heading(h), Inline::default()));
                }
                flush(&mut out, &mut cur);
                heading = None;
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                flush(&mut out, &mut cur);
                let lang = match kind {
                    CodeBlockKind::Fenced(l) => l.to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                code = Some((lang, String::new()));
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((lang, text)) = code.take() {
                    out.push(Block::Code { lang, text: text.trim_end_matches('\n').to_string() });
                }
            }
            Event::Start(Tag::List(start)) => {
                flush(&mut out, &mut cur);
                lists.push(start);
            }
            Event::End(TagEnd::List(_)) => {
                flush(&mut out, &mut cur);
                lists.pop();
            }
            Event::Start(Tag::Item) => {
                flush(&mut out, &mut cur);
                let depth = lists.len().saturating_sub(1);
                let marker = match lists.last_mut() {
                    Some(Some(n)) => {
                        let m = format!("{n}.");
                        *n += 1;
                        m
                    }
                    _ => "•".to_string(),
                };
                cur = Some((BlockKind::Item { depth, marker }, Inline::default()));
            }
            Event::End(TagEnd::Item) => flush(&mut out, &mut cur),
            Event::Start(Tag::BlockQuote(_)) => {
                flush(&mut out, &mut cur);
                quote += 1;
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                flush(&mut out, &mut cur);
                quote -= 1;
            }
            Event::Start(Tag::Emphasis) => italic += 1,
            Event::End(TagEnd::Emphasis) => italic -= 1,
            Event::Start(Tag::Strong) => bold += 1,
            Event::End(TagEnd::Strong) => bold -= 1,
            Event::Start(Tag::Strikethrough) => strike += 1,
            Event::End(TagEnd::Strikethrough) => strike -= 1,
            Event::Start(Tag::Link { .. }) => link += 1,
            Event::End(TagEnd::Link) => link -= 1,
            Event::Text(t) => {
                if let Some((_, buf)) = code.as_mut() {
                    buf.push_str(&t);
                } else {
                    style = Span { bold: bold > 0, italic: italic > 0, code: false, link: link > 0, strike: strike > 0 };
                    push_text(&mut cur, default_kind, &t, style);
                }
            }
            Event::Code(t) => {
                let s = Span { bold: bold > 0, italic: italic > 0, code: true, link: link > 0, strike: strike > 0 };
                push_text(&mut cur, default_kind, &t, s);
            }
            Event::SoftBreak => push_text(&mut cur, default_kind, " ", Span::default()),
            Event::HardBreak => push_text(&mut cur, default_kind, "\n", Span::default()),
            Event::Html(t) | Event::InlineHtml(t) => push_text(&mut cur, default_kind, &t, Span::default()),
            Event::Rule => {
                flush(&mut out, &mut cur);
                out.push(Block::Rule);
            }
            _ => {}
        }
    }
    flush(&mut out, &mut cur);
    out
}

fn styled(inl: &Inline) -> StyledText {
    let highlights: Vec<(Range<usize>, HighlightStyle)> = inl
        .spans
        .iter()
        .map(|(r, s)| {
            let mut h = HighlightStyle::default();
            if s.bold {
                h.font_weight = Some(FontWeight::BOLD);
            }
            if s.italic {
                h.font_style = Some(FontStyle::Italic);
            }
            if s.code {
                h.background_color = Some(rgb(0x313244).into());
                h.color = Some(rgb(0xf5c2e7).into());
            }
            if s.link {
                h.color = Some(rgb(0x89b4fa).into());
            }
            if s.strike {
                h.strikethrough = Some(StrikethroughStyle { thickness: px(1.), color: None });
            }
            (r.clone(), h)
        })
        .collect();
    let mono: Vec<(Range<usize>, SharedString)> =
        inl.spans.iter().filter(|(_, s)| s.code).map(|(r, _)| (r.clone(), SharedString::from(MONO))).collect();
    StyledText::new(inl.text.clone()).with_highlights(highlights).with_font_family_overrides(mono)
}

pub fn render(blocks: &[Block]) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .children(blocks.iter().map(|b| -> AnyElement {
            match b {
                Block::Text(BlockKind::Paragraph, inl) => div().child(styled(inl)).into_any_element(),
                Block::Text(BlockKind::Heading(h), inl) => {
                    let size = match h {
                        1 => px(20.),
                        2 => px(17.),
                        _ => px(15.),
                    };
                    div().text_size(size).font_weight(FontWeight::BOLD).child(styled(inl)).into_any_element()
                }
                Block::Text(BlockKind::Item { depth, marker }, inl) => div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .pl(px(14. * *depth as f32))
                    .child(div().flex_none().min_w(px(14.)).text_color(rgb(0x9399b2)).child(marker.clone()))
                    .child(div().flex_1().child(styled(inl)))
                    .into_any_element(),
                Block::Text(BlockKind::Quote, inl) => div()
                    .border_l_2()
                    .border_color(rgb(0x585b70))
                    .pl_3()
                    .text_color(rgb(0xa6adc8))
                    .child(styled(inl))
                    .into_any_element(),
                Block::Code { text, .. } => div()
                    .bg(rgb(0x181825))
                    .rounded_md()
                    .p_3()
                    .font_family(MONO)
                    .text_size(px(12.5))
                    .child(text.clone())
                    .into_any_element(),
                Block::Rule => div().h(px(1.)).bg(rgb(0x45475a)).into_any_element(),
            }
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paragraphs_and_inline_styles() {
        let b = parse("Hello **bold** and *it* with `code`.\n\nSecond para");
        assert_eq!(b.len(), 2);
        let Block::Text(BlockKind::Paragraph, inl) = &b[0] else { panic!() };
        assert_eq!(inl.text, "Hello bold and it with code.");
        assert!(inl.spans.iter().any(|(r, s)| s.bold && &inl.text[r.clone()] == "bold"));
        assert!(inl.spans.iter().any(|(r, s)| s.italic && &inl.text[r.clone()] == "it"));
        assert!(inl.spans.iter().any(|(r, s)| s.code && &inl.text[r.clone()] == "code"));
    }

    #[test]
    fn code_blocks_lists_headings() {
        let b = parse("# Title\n\n- one\n- two\n  1. nested\n\n```rust\nfn main() {}\n```\n");
        assert!(matches!(&b[0], Block::Text(BlockKind::Heading(1), i) if i.text == "Title"));
        assert!(matches!(&b[1], Block::Text(BlockKind::Item { depth: 0, .. }, i) if i.text == "one"));
        assert!(matches!(&b[2], Block::Text(BlockKind::Item { depth: 0, .. }, i) if i.text == "two"));
        assert!(matches!(&b[3], Block::Text(BlockKind::Item { depth: 1, marker }, i) if i.text == "nested" && marker == "1."));
        assert!(matches!(&b[4], Block::Code { lang, text } if lang == "rust" && text == "fn main() {}"));
    }

    #[test]
    fn streaming_partial_markdown_does_not_panic() {
        for md in ["**unclosed", "```\nopen fence", "- ", "`", "> q"] {
            let _ = parse(md);
        }
    }
}
