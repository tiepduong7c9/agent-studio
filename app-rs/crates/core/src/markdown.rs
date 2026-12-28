//! Markdown → block model (CHAT-008). pulldown-cmark with GFM options
//! (tables, task lists, strikethrough) plus our own bare-URL autolinks
//! (pulldown-cmark has no GFM extended autolinks). Raw HTML is kept as text.
//!
//! Each block remembers where its top-level container starts in the source
//! (`top`), so [`reparse_tail`] can re-parse only the last top-level block
//! while a reply streams in.

use crate::file_refs::{path_tokens, FileMatch, FileMatcher};
use crate::text::starts_with_ignore_ascii_case;
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Link {
    Url(String),
    File(FileMatch),
}

/// A styled span. The runs of an [`Inline`] are sorted, contiguous and cover
/// the whole text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub range: Range<usize>,
    pub style: Style,
    pub link: Option<Link>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inline {
    pub text: String,
    pub runs: Vec<Run>,
}

impl Inline {
    pub fn plain(text: impl Into<String>) -> Inline {
        let mut i = Inline::default();
        i.push(&text.into(), Style::default(), None);
        i
    }

    fn push(&mut self, t: &str, style: Style, link: Option<Link>) {
        if t.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(t);
        let end = self.text.len();
        if let Some(last) = self.runs.last_mut() {
            if last.style == style && last.link == link {
                last.range.end = end;
                return;
            }
        }
        self.runs.push(Run { range: start..end, style, link });
    }

    /// The link at byte `ix`, if any.
    pub fn link_at(&self, ix: usize) -> Option<&Link> {
        self.runs.iter().find(|r| r.range.contains(&ix)).and_then(|r| r.link.as_ref())
    }

    /// Set `link` on `range` (only where no link is set yet), splitting runs.
    fn set_link(&mut self, range: Range<usize>, link: Link) {
        let mut out = Vec::with_capacity(self.runs.len() + 2);
        for r in self.runs.drain(..) {
            if r.link.is_some() || r.range.end <= range.start || r.range.start >= range.end {
                out.push(r);
                continue;
            }
            let (a, b) = (r.range.start.max(range.start), r.range.end.min(range.end));
            if r.range.start < a {
                out.push(Run { range: r.range.start..a, style: r.style, link: None });
            }
            out.push(Run { range: a..b, style: r.style, link: Some(link.clone()) });
            if b < r.range.end {
                out.push(Run { range: b..r.range.end, style: r.style, link: None });
            }
        }
        self.runs = out;
    }

    fn trim_end_newlines(&mut self) {
        self.trim_end_by(|c| c == '\n')
    }

    fn trim_end_by(&mut self, f: impl Fn(char) -> bool) {
        let n = self.text.trim_end_matches(f).len();
        self.text.truncate(n);
        self.runs.retain_mut(|r| {
            r.range.end = r.range.end.min(n);
            r.range.start < r.range.end
        });
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Marker {
    Bullet,
    Ordered(u64),
    Task(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Paragraph,
    Heading(u8),
    /// `depth` 0 = top-level list.
    Item {
        depth: u8,
        marker: Marker,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    Text {
        kind: BlockKind,
        inline: Inline,
    },
    /// `file`: the block's whole content is one project file path (CHAT-011).
    Code {
        lang: String,
        text: String,
        file: Option<FileMatch>,
    },
    Table {
        aligns: Vec<Align>,
        header: Vec<Inline>,
        rows: Vec<Vec<Inline>>,
    },
    Rule,
    /// A markdown image (MEDIA-001), on its own line like Electron's
    /// block-level `<img>`; `src` as written (classified by `media`).
    /// Images in table cells and headings stay a linked "🖼 alt" text.
    Image {
        src: String,
        alt: String,
        title: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub body: Body,
    /// Blockquote nesting.
    pub quote: u8,
    /// Indent level (list nesting of the enclosing item, for code/paragraphs inside lists).
    pub indent: u8,
    /// Byte offset of the top-level container this block belongs to.
    pub top: usize,
}

/// A selectable piece of text of a block (one per text block / code block /
/// table cell). `sep` goes between it and the previous fragment when copying.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fragment<'a> {
    pub text: &'a str,
    pub sep: &'static str,
    /// Styled runs (links) of the text, if any.
    pub inline: Option<&'a Inline>,
    /// A link covering the whole fragment (a code block naming one file).
    pub file: Option<&'a FileMatch>,
}

impl<'a> Fragment<'a> {
    pub fn plain(text: &'a str) -> Self {
        Fragment { text, sep: "\n", inline: None, file: None }
    }

    /// The link at byte `ix`.
    pub fn link_at(&self, ix: usize) -> Option<Link> {
        if let Some(f) = self.file {
            return Some(Link::File(f.clone()));
        }
        self.inline.and_then(|i| i.link_at(ix)).cloned()
    }
}

impl Block {
    pub fn fragments(&self) -> Vec<Fragment<'_>> {
        fn inl<'b>(i: &'b Inline, sep: &'static str) -> Fragment<'b> {
            Fragment { text: &i.text, sep, inline: Some(i), file: None }
        }
        match &self.body {
            Body::Text { inline, .. } => vec![inl(inline, "\n")],
            Body::Code { text, file, .. } => vec![Fragment { text, sep: "\n", inline: None, file: file.as_ref() }],
            Body::Table { header, rows, .. } => std::iter::once(header)
                .chain(rows.iter())
                .flat_map(|row| row.iter().enumerate().map(move |(i, c)| inl(c, if i == 0 { "\n" } else { "\t" })))
                .collect(),
            Body::Rule | Body::Image { .. } => Vec::new(),
        }
    }
}

/// The images of a block list in order: (src, alt, title).
pub fn images(blocks: &[Block]) -> impl Iterator<Item = (&str, &str, &str)> {
    blocks.iter().filter_map(|b| match &b.body {
        Body::Image { src, alt, title } => Some((src.as_str(), alt.as_str(), title.as_str())),
        _ => None,
    })
}

/// All fragments of a block list, in order.
pub fn fragments(blocks: &[Block]) -> Vec<Fragment<'_>> {
    blocks.iter().flat_map(Block::fragments).collect()
}

pub fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_FOOTNOTES
}

type TableState = (Vec<Align>, Vec<Inline>, Vec<Vec<Inline>>, bool);

struct Builder {
    out: Vec<Block>,
    cur: Option<(BlockKind, Inline)>,
    bold: u32,
    italic: u32,
    strike: u32,
    link: Vec<Option<Link>>,
    lists: Vec<Option<u64>>,
    quote: u8,
    heading: Option<u8>,
    code: Option<(String, String)>,
    /// (aligns, header, rows, in header)
    table: Option<TableState>,
    cell: Option<Inline>,
    /// Inline images (cells, headings): "🖼 alt" linked to the source.
    image: u32,
    /// A block image being read: (src, title, alt so far).
    img: Option<(String, String, String)>,
    /// Just after a block image: the paragraph's next text drops its leading spaces.
    after_img: bool,
    depth: u32,
    top: usize,
    base: usize,
    /// GFM footnotes: labels in order of first reference, the definition being
    /// read (label, first block index), and the finished definitions.
    fn_order: Vec<String>,
    fn_open: Option<(String, usize)>,
    footnotes: Vec<(String, Vec<Block>)>,
}

impl Builder {
    fn style(&self, code: bool) -> Style {
        Style { bold: self.bold > 0, italic: self.italic > 0, code, strike: self.strike > 0 }
    }

    fn indent(&self) -> u8 {
        self.lists.len() as u8
    }

    fn flush(&mut self) {
        self.after_img = false;
        if let Some((kind, mut inline)) = self.cur.take() {
            inline.trim_end_newlines();
            if !inline.text.trim().is_empty() {
                let indent = match kind {
                    BlockKind::Item { .. } => self.indent().saturating_sub(1),
                    _ => self.indent(),
                };
                self.out.push(Block { body: Body::Text { kind, inline }, quote: self.quote, indent, top: self.top + self.base });
            }
        }
    }

    fn text(&mut self, t: &str, code: bool) {
        if let Some((_, _, alt)) = self.img.as_mut() {
            alt.push_str(t);
            return;
        }
        let t = if self.after_img && self.cur.is_none() && self.cell.is_none() { t.trim_start() } else { t };
        if t.is_empty() {
            return;
        }
        self.after_img = false;
        let style = self.style(code);
        let link = self.link.last().cloned().flatten();
        if let Some(cell) = self.cell.as_mut() {
            cell.push(t, style, link);
            return;
        }
        let kind = match self.heading {
            Some(h) => BlockKind::Heading(h),
            None => BlockKind::Paragraph,
        };
        let (_, inl) = self.cur.get_or_insert_with(|| (kind, Inline::default()));
        inl.push(t, style, link);
    }

    fn event(&mut self, ev: Event<'_>, start: usize) {
        // Track the top-level container's start.
        match &ev {
            Event::Start(_) => {
                if self.depth == 0 {
                    self.top = start;
                }
                self.depth += 1;
            }
            Event::End(_) => self.depth = self.depth.saturating_sub(1),
            _ => {
                if self.depth == 0 {
                    self.top = start;
                }
            }
        }
        if let Some((_, buf)) = self.code.as_mut() {
            match ev {
                Event::Text(t) => buf.push_str(&t),
                Event::End(TagEnd::CodeBlock) => {
                    let (lang, text) = self.code.take().unwrap_or_default();
                    let text = text.strip_suffix('\n').unwrap_or(&text).to_string();
                    self.out.push(Block {
                        body: Body::Code { lang, text, file: None },
                        quote: self.quote,
                        indent: self.indent(),
                        top: self.top + self.base,
                    });
                }
                _ => {}
            }
            return;
        }
        match ev {
            Event::Start(Tag::Paragraph) => {
                if self.lists.is_empty() || !matches!(self.cur, Some((BlockKind::Item { .. }, _))) {
                    self.flush();
                } else if let Some((_, inl)) = self.cur.as_mut() {
                    if !inl.text.is_empty() && !inl.text.ends_with('\n') {
                        inl.push("\n", Style::default(), None);
                    }
                }
            }
            Event::End(TagEnd::Paragraph) => {
                if !matches!(self.cur, Some((BlockKind::Item { .. }, _))) {
                    self.flush();
                }
            }
            Event::Start(Tag::Heading { level, .. }) => {
                self.flush();
                self.heading = Some(match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                });
            }
            Event::End(TagEnd::Heading(_)) => {
                self.flush();
                self.heading = None;
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                self.flush();
                let lang = match kind {
                    CodeBlockKind::Fenced(l) => l.split_whitespace().next().unwrap_or("").to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                self.code = Some((lang, String::new()));
            }
            Event::Start(Tag::List(start)) => {
                self.flush();
                self.lists.push(start);
            }
            Event::End(TagEnd::List(_)) => {
                self.flush();
                self.lists.pop();
            }
            Event::Start(Tag::Item) => {
                self.flush();
                let depth = self.indent().saturating_sub(1);
                let marker = match self.lists.last_mut() {
                    Some(Some(n)) => {
                        let m = Marker::Ordered(*n);
                        *n += 1;
                        m
                    }
                    _ => Marker::Bullet,
                };
                self.cur = Some((BlockKind::Item { depth, marker }, Inline::default()));
            }
            Event::End(TagEnd::Item) => self.flush(),
            Event::TaskListMarker(checked) => {
                if let Some((BlockKind::Item { marker, .. }, _)) = self.cur.as_mut() {
                    *marker = Marker::Task(checked);
                }
            }
            Event::Start(Tag::BlockQuote(_)) => {
                self.flush();
                self.quote += 1;
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                self.flush();
                self.quote = self.quote.saturating_sub(1);
            }
            Event::Start(Tag::Table(aligns)) => {
                self.flush();
                let aligns = aligns
                    .iter()
                    .map(|a| match a {
                        Alignment::None => Align::None,
                        Alignment::Left => Align::Left,
                        Alignment::Center => Align::Center,
                        Alignment::Right => Align::Right,
                    })
                    .collect();
                self.table = Some((aligns, Vec::new(), Vec::new(), true));
            }
            Event::End(TagEnd::TableHead) => {
                if let Some(t) = self.table.as_mut() {
                    t.3 = false;
                }
            }
            Event::Start(Tag::TableRow) => {
                if let Some(t) = self.table.as_mut() {
                    t.2.push(Vec::new());
                }
            }
            Event::Start(Tag::TableCell) => self.cell = Some(Inline::default()),
            Event::End(TagEnd::TableCell) => {
                let cell = self.cell.take().unwrap_or_default();
                if let Some((_, header, rows, in_head)) = self.table.as_mut() {
                    if *in_head {
                        header.push(cell);
                    } else if let Some(r) = rows.last_mut() {
                        r.push(cell);
                    }
                }
            }
            Event::End(TagEnd::Table) => {
                if let Some((aligns, header, rows, _)) = self.table.take() {
                    self.out.push(Block {
                        body: Body::Table { aligns, header, rows },
                        quote: self.quote,
                        indent: self.indent(),
                        top: self.top + self.base,
                    });
                }
            }
            Event::Start(Tag::Emphasis) => self.italic += 1,
            Event::End(TagEnd::Emphasis) => self.italic = self.italic.saturating_sub(1),
            Event::Start(Tag::Strong) => self.bold += 1,
            Event::End(TagEnd::Strong) => self.bold = self.bold.saturating_sub(1),
            Event::Start(Tag::Strikethrough) => self.strike += 1,
            Event::End(TagEnd::Strikethrough) => self.strike = self.strike.saturating_sub(1),
            Event::Start(Tag::Link { dest_url, .. }) => self.link.push(Some(Link::Url(dest_url.to_string()))),
            Event::End(TagEnd::Link) => {
                self.link.pop();
            }
            // MEDIA-001: an image becomes its own block, splitting the paragraph
            // around it. In a table cell or heading (or nested in an image's alt)
            // it stays inline: the alt text, linked to the source.
            Event::Start(Tag::Image { dest_url, title, .. }) => {
                if self.cell.is_some() || self.heading.is_some() || self.img.is_some() || self.image > 0 {
                    self.image += 1;
                    self.link.push(Some(Link::Url(dest_url.to_string())));
                    self.text("🖼 ", false);
                } else {
                    // The text around the image loses the spaces next to it.
                    if let Some((_, inl)) = self.cur.as_mut() {
                        inl.trim_end_by(char::is_whitespace);
                    }
                    self.flush();
                    self.img = Some((dest_url.to_string(), title.to_string(), String::new()));
                }
            }
            Event::End(TagEnd::Image) => {
                if self.image > 0 {
                    self.image -= 1;
                    self.link.pop();
                } else if let Some((src, title, alt)) = self.img.take() {
                    self.out.push(Block {
                        body: Body::Image { src, alt, title },
                        quote: self.quote,
                        indent: self.indent(),
                        top: self.top + self.base,
                    });
                    self.after_img = true;
                }
            }
            Event::Text(t) => self.text(&t, false),
            Event::Code(t) => self.text(&t, true),
            Event::SoftBreak => self.text("\n", false),
            Event::HardBreak => self.text("\n", false),
            Event::Html(t) | Event::InlineHtml(t) => {
                // Raw HTML is never interpreted (CHAT-008): show it as text.
                let t = if self.cell.is_none() && self.cur.is_none() { t.trim_end_matches('\n').to_string() } else { t.to_string() };
                self.text(&t, false)
            }
            Event::End(TagEnd::HtmlBlock) => self.flush(),
            Event::Rule => {
                self.flush();
                self.out.push(Block { body: Body::Rule, quote: self.quote, indent: self.indent(), top: self.top + self.base });
            }
            // Footnotes are numbered by first reference (as remark-gfm does).
            Event::FootnoteReference(t) => {
                let n = match self.fn_order.iter().position(|l| l.as_str() == &*t) {
                    Some(i) => i + 1,
                    None => {
                        self.fn_order.push(t.to_string());
                        self.fn_order.len()
                    }
                };
                self.text(&format!("[{n}]"), false)
            }
            Event::Start(Tag::FootnoteDefinition(label)) => {
                self.flush();
                self.fn_open = Some((label.to_string(), self.out.len()));
            }
            Event::End(TagEnd::FootnoteDefinition) => {
                self.flush();
                if let Some((label, start)) = self.fn_open.take() {
                    let blocks = self.out.split_off(start.min(self.out.len()));
                    self.footnotes.push((label, blocks));
                }
            }
            Event::InlineMath(t) | Event::DisplayMath(t) => self.text(&t, true),
            _ => {}
        }
    }
}

fn parse_at(md: &str, base: usize) -> Vec<Block> {
    let mut b = Builder {
        out: Vec::new(),
        cur: None,
        bold: 0,
        italic: 0,
        strike: 0,
        link: Vec::new(),
        lists: Vec::new(),
        quote: 0,
        heading: None,
        code: None,
        table: None,
        cell: None,
        image: 0,
        img: None,
        after_img: false,
        depth: 0,
        top: 0,
        base,
        fn_order: Vec::new(),
        fn_open: None,
        footnotes: Vec::new(),
    };
    for (ev, range) in Parser::new_ext(md, options()).into_offset_iter() {
        b.event(ev, range.start);
    }
    // An unterminated fence at the end of a streaming reply.
    if b.code.is_some() {
        b.event(Event::End(TagEnd::CodeBlock), md.len());
    }
    b.flush();
    // Referenced footnotes go to the end, numbered, under a rule (remark-gfm's
    // "Footnotes" section; unreferenced definitions are dropped as there).
    let mut notes = std::mem::take(&mut b.footnotes);
    notes.retain(|(l, _)| b.fn_order.contains(l));
    notes.sort_by_key(|(l, _)| b.fn_order.iter().position(|x| x == l));
    if !notes.is_empty() {
        let top = base + md.len();
        b.out.push(Block { body: Body::Rule, quote: 0, indent: 0, top });
        for (n, (_, blocks)) in notes.into_iter().enumerate() {
            for (i, mut blk) in blocks.into_iter().enumerate() {
                blk.top = top;
                match &mut blk.body {
                    Body::Text { kind: kind @ BlockKind::Paragraph, .. } if i == 0 => {
                        *kind = BlockKind::Item { depth: 0, marker: Marker::Ordered(n as u64 + 1) }
                    }
                    _ => blk.indent += 1,
                }
                b.out.push(blk);
            }
        }
    }
    for block in b.out.iter_mut() {
        autolink_block(block);
    }
    b.out
}

/// Parse a whole markdown text.
pub fn parse(md: &str) -> Vec<Block> {
    parse_at(md, 0)
}

/// The fallback for a text whose parse failed: one plain paragraph, no
/// markdown, no links (see [`crate::safe`]).
pub fn plain_blocks(md: &str) -> Vec<Block> {
    if md.trim().is_empty() {
        return Vec::new();
    }
    vec![Block { body: Body::Text { kind: BlockKind::Paragraph, inline: Inline::plain(md) }, quote: 0, indent: 0, top: 0 }]
}

/// Re-parse `md` (which extends the text `prev` was parsed from) from the
/// start of the second-to-last top-level block only: appended text can
/// change the last block and extend the one before it (a table row that
/// was a paragraph, a lazy continuation), never anything earlier. Falls
/// back to a full parse when link reference definitions or footnotes could
/// change earlier blocks.
pub fn reparse_tail(prev: &[Block], md: &str) -> Vec<Block> {
    let Some(last) = prev.last() else { return parse(md) };
    let cut = prev.iter().rev().map(|b| b.top).find(|&t| t < last.top).unwrap_or(0);
    if cut > md.len() || !md.is_char_boundary(cut) || has_definitions(md) {
        return parse(md);
    }
    // Block offsets can be past the indentation (indented code): cut at the line start.
    let cut = md[..cut].rfind('\n').map_or(0, |i| i + 1);
    let mut out: Vec<Block> = prev.iter().take_while(|b| b.top < cut).cloned().collect();
    out.extend(parse_at(&md[cut..], cut));
    out
}

/// `[label]: …` or `[^note]` anywhere: such texts are always parsed whole.
fn has_definitions(md: &str) -> bool {
    md.contains("[^") || md.lines().any(|l| l.trim_start().starts_with('[') && l.contains("]:"))
}

// ── GFM extended autolinks ──────────────────────────────────────────────────

/// Bare URLs (`https://…`, `http://…`, `www.…`) in a text, as byte ranges.
pub fn find_urls(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        // `i` is always a char boundary (it advances by whole chars or to a URL's end).
        let rest = &text[i..];
        // Byte comparison: slicing `rest` at the prefix length could cut a char.
        let scheme = ["https://", "http://", "www."].iter().find(|p| starts_with_ignore_ascii_case(rest, p));
        let at_word_start = i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'/' || b[i - 1] == b'.');
        if let (Some(p), true) = (scheme, at_word_start) {
            let mut end = i;
            for (j, c) in rest.char_indices() {
                if c.is_whitespace() || c == '<' {
                    break;
                }
                end = i + j + c.len_utf8();
            }
            // Trailing punctuation is not part of the URL; unbalanced ")" neither.
            loop {
                let s = &text[i..end];
                let Some(c) = s.chars().next_back() else { break };
                if "?!.,:*_~'\";".contains(c) {
                    end -= c.len_utf8();
                } else if c == ')' && s.matches(')').count() > s.matches('(').count() {
                    end -= 1;
                } else {
                    break;
                }
            }
            if end > i + p.len() && text[i + p.len()..end].contains(|c: char| c.is_alphanumeric()) {
                out.push(i..end);
                i = end;
                continue;
            }
        }
        i += rest.chars().next().map_or(1, char::len_utf8);
    }
    out
}

fn autolink_inline(inl: &mut Inline) {
    let mut found = Vec::new();
    for r in &inl.runs {
        if r.link.is_some() || r.style.code {
            continue;
        }
        for u in find_urls(&inl.text[r.range.clone()]) {
            found.push((r.range.start + u.start)..(r.range.start + u.end));
        }
    }
    for range in found {
        let s = &inl.text[range.clone()];
        let url = if starts_with_ignore_ascii_case(s, "www.") { format!("http://{s}") } else { s.to_string() };
        inl.set_link(range, Link::Url(url));
    }
}

fn autolink_block(b: &mut Block) {
    match &mut b.body {
        Body::Text { inline, .. } => autolink_inline(inline),
        Body::Table { header, rows, .. } => {
            header.iter_mut().chain(rows.iter_mut().flatten()).for_each(autolink_inline);
        }
        _ => {}
    }
}

// ── file links (CHAT-011/012) ───────────────────────────────────────────────

fn file_link_inline(inl: &mut Inline, m: &FileMatcher<'_>) {
    let mut found = Vec::new();
    for r in &inl.runs {
        if r.link.is_some() {
            continue;
        }
        let seg = &inl.text[r.range.clone()];
        if r.style.code {
            // Inline code: only when the whole span is one path.
            let t = seg.trim();
            if !t.contains(char::is_whitespace) {
                if let Some(fm) = m.resolve(t) {
                    found.push((r.range.clone(), fm));
                }
            }
            continue;
        }
        for tok in path_tokens(seg) {
            // Re-attach a :line[:col] suffix so it is part of the link text.
            let start = r.range.start + tok.index;
            let mut end = start + tok.text.len();
            let after = &inl.text[end..r.range.end];
            let suffix = line_ref_len(after);
            end += suffix;
            if let Some(fm) = m.resolve(&inl.text[start..end]) {
                found.push((start..end, fm));
            }
        }
    }
    for (range, fm) in found {
        inl.set_link(range, Link::File(fm));
    }
}

/// Length of a leading `:12` or `:12:3`.
fn line_ref_len(s: &str) -> usize {
    let digits = |s: &str| s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let Some(r) = s.strip_prefix(':') else { return 0 };
    let n = digits(r);
    if n == 0 {
        return 0;
    }
    let mut len = 1 + n;
    if let Some(r2) = r[n..].strip_prefix(':') {
        let n2 = digits(r2);
        if n2 > 0 {
            len += 1 + n2;
        }
    }
    len
}

/// Turn project file paths into [`Link::File`] links: prose tokens and
/// whole inline-code spans; a code block whose whole content is one path.
/// Text inside existing links is left alone, and so is multi-line code.
pub fn link_files(blocks: &mut [Block], m: &FileMatcher<'_>) {
    for b in blocks {
        match &mut b.body {
            Body::Text { inline, .. } => file_link_inline(inline, m),
            Body::Table { header, rows, .. } => {
                header.iter_mut().chain(rows.iter_mut().flatten()).for_each(|c| file_link_inline(c, m));
            }
            Body::Code { text, file, .. } => {
                let t = text.trim();
                if !t.is_empty() && !t.contains(char::is_whitespace) {
                    *file = m.resolve(t);
                }
            }
            Body::Rule | Body::Image { .. } => {}
        }
    }
}

/// The plain text of blocks, as copied (blocks separated by a newline).
pub fn plain_text(blocks: &[Block]) -> String {
    let mut s = String::new();
    for f in blocks.iter().flat_map(Block::fragments) {
        if !s.is_empty() {
            s.push_str(f.sep);
        }
        s.push_str(f.text);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn text_of(b: &Block) -> &str {
        match &b.body {
            Body::Text { inline, .. } => &inline.text,
            Body::Code { text, .. } => text,
            _ => "",
        }
    }

    const GFM: &str = "# Title\n\nHello **bold** and *it* with `code` and ~~gone~~.\n\n- one\n- two\n  1. nested\n  2. again\n\n- [x] done\n- [ ] todo\n\n| a | b |\n|:--|--:|\n| 1 | **2** |\n| x | https://example.com |\n\n```rust\nfn main() {}\n```\n\n> quoted\n\n---\n\nSee https://example.com/a_(b), and <b>hi</b>.";

    #[test]
    fn gfm_sample() {
        let b = parse(GFM);
        assert!(matches!(&b[0].body, Body::Text { kind: BlockKind::Heading(1), inline } if inline.text == "Title"));
        let Body::Text { kind: BlockKind::Paragraph, inline } = &b[1].body else { panic!("{:?}", b[1]) };
        assert_eq!(inline.text, "Hello bold and it with code and gone.");
        let span = |pred: fn(&Style) -> bool| {
            inline.runs.iter().filter(|r| pred(&r.style)).map(|r| &inline.text[r.range.clone()]).collect::<Vec<_>>()
        };
        assert_eq!(span(|s| s.bold), ["bold"]);
        assert_eq!(span(|s| s.italic), ["it"]);
        assert_eq!(span(|s| s.code), ["code"]);
        assert_eq!(span(|s| s.strike), ["gone"]);
        assert!(
            matches!(&b[2].body, Body::Text { kind: BlockKind::Item { depth: 0, marker: Marker::Bullet }, inline } if inline.text == "one")
        );
        assert!(matches!(&b[3].body, Body::Text { kind: BlockKind::Item { depth: 0, .. }, inline } if inline.text == "two"));
        assert!(
            matches!(&b[4].body, Body::Text { kind: BlockKind::Item { depth: 1, marker: Marker::Ordered(1) }, inline } if inline.text == "nested")
        );
        assert!(matches!(&b[5].body, Body::Text { kind: BlockKind::Item { depth: 1, marker: Marker::Ordered(2) }, .. }));
        assert!(
            matches!(&b[6].body, Body::Text { kind: BlockKind::Item { marker: Marker::Task(true), .. }, inline } if inline.text == "done")
        );
        assert!(
            matches!(&b[7].body, Body::Text { kind: BlockKind::Item { marker: Marker::Task(false), .. }, inline } if inline.text == "todo")
        );
        let Body::Table { aligns, header, rows } = &b[8].body else { panic!("{:?}", b[8]) };
        assert_eq!(aligns, &[Align::Left, Align::Right]);
        assert_eq!(header.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(rows.len(), 2);
        assert!(rows[0][1].runs[0].style.bold);
        assert_eq!(rows[1][1].link_at(0), Some(&Link::Url("https://example.com".into())));
        assert!(matches!(&b[9].body, Body::Code { lang, text, .. } if lang == "rust" && text == "fn main() {}"));
        assert!(matches!(&b[10], Block { body: Body::Text { .. }, quote: 1, .. }) && text_of(&b[10]) == "quoted");
        assert_eq!(b[11].body, Body::Rule);
        let Body::Text { inline, .. } = &b[12].body else { panic!() };
        assert_eq!(inline.text, "See https://example.com/a_(b), and <b>hi</b>.");
        assert_eq!(inline.link_at(4), Some(&Link::Url("https://example.com/a_(b)".into())));
        assert_eq!(inline.link_at(inline.text.find(',').unwrap()), None);
        assert_eq!(b.len(), 13);
    }

    #[test]
    fn autolinks() {
        let urls = |s: &str| find_urls(s).into_iter().map(|r| s[r].to_string()).collect::<Vec<_>>();
        assert_eq!(urls("go to https://a.com/x. now"), ["https://a.com/x"]);
        assert_eq!(urls("(see www.b.org)"), ["www.b.org"]);
        assert_eq!(urls("x https:// y"), Vec::<String>::new());
        assert_eq!(urls("not-https://a.com"), ["https://a.com"]);
        // Explicit links are left as they are.
        let b = parse("[Example](https://example.com) and <https://x.org>");
        let Body::Text { inline, .. } = &b[0].body else { panic!() };
        assert_eq!(inline.text, "Example and https://x.org");
        assert_eq!(inline.link_at(0), Some(&Link::Url("https://example.com".into())));
        assert_eq!(inline.link_at(13), Some(&Link::Url("https://x.org".into())));
    }

    #[test]
    fn autolinks_next_to_multibyte_chars() {
        let urls = |s: &str| find_urls(s).into_iter().map(|r| s[r].to_string()).collect::<Vec<_>>();
        // The crash: a multi-byte char straddling the prefix length ("www." = 4,
        // "http://" = 7, "https://" = 8 bytes from the cut).
        assert_eq!(urls("Press ⌘K"), Vec::<String>::new());
        assert_eq!(urls("Ctrl–C or ⌘⇧P — and “quotes”"), Vec::<String>::new());
        assert_eq!(urls("abcd⌘efgh"), Vec::<String>::new());
        assert_eq!(urls("ww⌘"), Vec::<String>::new());
        assert_eq!(urls("http⌘//x"), Vec::<String>::new());
        assert_eq!(urls("https:/⌘"), Vec::<String>::new());
        assert_eq!(urls("www.⌘"), Vec::<String>::new());
        assert_eq!(urls("www.é.com"), ["www.é.com"]);
        assert_eq!(urls("https://⌘"), Vec::<String>::new());
        // A URL right after a multi-byte char, and multi-byte chars inside/after it.
        assert_eq!(urls("⌘https://a.com/x"), ["https://a.com/x"]);
        assert_eq!(urls("–www.b.org–"), ["www.b.org–"]);
        assert_eq!(urls("see “https://a.com/ü”."), ["https://a.com/ü”"]);
        assert_eq!(urls("Tiếng Việt: https://vi.wikipedia.org/wiki/Tiếng_Việt, ok"), ["https://vi.wikipedia.org/wiki/Tiếng_Việt"]);
        assert_eq!(urls("中文https://例え.jp/パス。"), ["https://例え.jp/パス。"]);
        assert_eq!(urls("👩‍💻 https://x.dev 👍🏽"), ["https://x.dev"]);
        assert_eq!(urls("HTTPS://A.COM and WwW.b.org"), ["HTTPS://A.COM", "WwW.b.org"]);
    }

    #[test]
    fn non_ascii_messages_parse() {
        let md = "Press **⌘K** – then `⌘⇧P` — see “https://a.com/ü” and www.ví-dụ.vn.\n\n- Tiếng Việt 👩‍💻\n- 中文 src/Ứng.rs:3";
        let b = parse(md);
        let Body::Text { inline, .. } = &b[0].body else { panic!() };
        assert_eq!(inline.text, "Press ⌘K – then ⌘⇧P — see “https://a.com/ü” and www.ví-dụ.vn.");
        let links: Vec<&str> = inline.runs.iter().filter(|r| r.link.is_some()).map(|r| &inline.text[r.range.clone()]).collect();
        assert_eq!(links, ["https://a.com/ü”", "www.ví-dụ.vn"]);
        assert_eq!(text_of(&b[1]), "Tiếng Việt 👩‍💻");
        let files: HashSet<String> = ["src/Ứng.rs"].iter().map(|s| s.to_string()).collect();
        let mut b = parse(md);
        link_files(&mut b, &FileMatcher::new(&files, "/p", Some("/p")));
        let Body::Text { inline, .. } = &b[2].body else { panic!() };
        assert!(inline.runs.iter().all(|r| inline.text.is_char_boundary(r.range.start) && inline.text.is_char_boundary(r.range.end)));
    }

    /// Property-style: every char-boundary prefix of tricky texts, parsed
    /// whole and incrementally, linked, copied — and every split point
    /// parsed as two halves — never panics, and runs stay on char boundaries.
    #[test]
    fn tricky_texts_never_panic() {
        use crate::text::{prefixes, TRICKY};
        let files: HashSet<String> = ["src/Ứng/app.rs", "README.md", "tệp.txt", "ảnh.png"].iter().map(|s| s.to_string()).collect();
        let m = FileMatcher::new(&files, "/p", Some("/p"));
        let check = |blocks: &[Block]| {
            for f in fragments(blocks) {
                if let Some(i) = f.inline {
                    for r in &i.runs {
                        assert!(i.text.is_char_boundary(r.range.start) && i.text.is_char_boundary(r.range.end), "{i:?}");
                    }
                }
            }
            let _ = plain_text(blocks);
        };
        let joined = TRICKY.join("\n\n");
        for s in TRICKY.iter().copied().chain([joined.as_str()]) {
            let mut prev: Vec<Block> = Vec::new();
            for p in prefixes(s) {
                for r in find_urls(p) {
                    assert!(p.is_char_boundary(r.start) && p.is_char_boundary(r.end));
                }
                let mut full = parse(p);
                link_files(&mut full, &m);
                check(&full);
                let inc = reparse_tail(&prev, p);
                assert_eq!(inc, parse(p), "prefix {p:?}");
                prev = inc;
                let rest = &s[p.len()..];
                check(&parse(rest));
                let _ = find_urls(rest);
            }
        }
    }

    #[test]
    fn plain_fallback() {
        assert!(plain_blocks("  \n").is_empty());
        let b = plain_blocks("**not** parsed ⌘");
        assert_eq!(plain_text(&b), "**not** parsed ⌘");
    }

    #[test]
    fn raw_html_is_text() {
        let b = parse("<div>hi</div>\n\ntext <b>x</b>");
        assert_eq!(text_of(&b[0]), "<div>hi</div>");
        assert_eq!(text_of(&b[1]), "text <b>x</b>");
    }

    #[test]
    fn file_links() {
        let files: HashSet<String> = ["src/App.tsx", "README.md", "docs/a.md"].iter().map(|s| s.to_string()).collect();
        let m = FileMatcher::new(&files, "/p", Some("/p"));
        let mut b = parse("see src/App.tsx:12 and `README.md` and App.tsx and src/nope.ts and [x](src/App.tsx)\n\n```\ndocs/a.md\n```");
        link_files(&mut b, &m);
        let Body::Text { inline, .. } = &b[0].body else { panic!() };
        let links: Vec<(&str, &Link)> =
            inline.runs.iter().filter_map(|r| Some((&inline.text[r.range.clone()], r.link.as_ref()?))).collect();
        let file = |rel: &str| Link::File(FileMatch { rel: rel.into(), abs: format!("/p/{rel}") });
        assert_eq!(links[0], ("src/App.tsx:12", &file("src/App.tsx")));
        assert_eq!(links[1], ("README.md", &file("README.md")));
        assert_eq!(links[2], ("App.tsx", &file("src/App.tsx")));
        assert_eq!(links[3], ("x", &Link::Url("src/App.tsx".into())));
        assert_eq!(links.len(), 4);
        assert!(matches!(&b[1].body, Body::Code { file: Some(f), .. } if f.rel == "docs/a.md"));
    }

    #[test]
    fn streaming_partial_markdown_does_not_panic() {
        for md in ["**unclosed", "```\nopen fence", "- ", "`", "> q", "| a |\n|-", "- [", "[x](", "www.", "https://"] {
            let _ = parse(md);
        }
        assert!(matches!(&parse("```py\nprint(1)")[0].body, Body::Code { text, .. } if text == "print(1)"));
    }

    pub(crate) const STREAM_SAMPLES: [&str; 20] = [
        "Hello **world**, this is a reply.\n\nSecond paragraph with `code`.",
        "# Heading\n\nSome text\nwith a soft break.\n\n## Sub\n\nMore.",
        "- one\n- two\n  - nested\n  - nested two\n- three\n\nAfter list.",
        "1. first\n2. second\n\n   continued para\n3. third",
        "- [x] done\n- [ ] todo\n- [ ] another",
        "| a | b |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |\n\nafter table",
        "```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n\nThen text.",
        "> quote line one\n> quote line two\n\n> second quote\n\nplain",
        "Text\n\n---\n\nmore text\n\n***\n\nend",
        "Setext heading\n===\n\nand another\n---\n\nbody",
        "See https://example.com/path?q=1 and www.example.org, ok.",
        "Line with <b>html</b> inside.\n\n<div>\nblock html\n</div>\n\nafter",
        "* a\n\n* b\n\n* c\n\nloose list",
        "Para\n    not code because lazy\n\n    real code\n\nafter",
        "1) paren list\n2) second\n\n- switch type\n- again",
        "**bold _nested italic_ text** and ~~strike~~ end.",
        "- item\n\n  ```js\n  let x = 1;\n  ```\n\n- next item",
        "Intro:\n- list right after para\n- second\n\nOutro",
        "> - quoted list\n> - two\n>\n> quoted para\n\nout",
        "A very long paragraph that keeps going and going with words, `inline`, **strong** text, links like [here](https://x.y), and more words at the end.",
    ];

    #[test]
    fn reparse_tail_equals_full_parse_for_every_prefix() {
        for sample in STREAM_SAMPLES {
            let mut prev: Vec<Block> = Vec::new();
            let mut checked = 0;
            for end in (1..=sample.len()).filter(|&e| sample.is_char_boundary(e)) {
                let text = &sample[..end];
                let inc = reparse_tail(&prev, text);
                let full = parse(text);
                assert_eq!(inc, full, "sample {sample:?} prefix {text:?}");
                prev = inc;
                checked += 1;
            }
            assert!(checked > 10);
        }
    }

    #[test]
    fn images_are_blocks() {
        let b = parse("Look: ![a shot](docs/shot.png \"T\") and more.\n\n| x |\n|---|\n| ![c](c.png) |\n\n## ![h](h.png)\n\n> ![q](q.png)");
        let kinds: Vec<_> = b.iter().map(|b| std::mem::discriminant(&b.body)).collect();
        assert_eq!(kinds.len(), 6, "{b:?}");
        assert_eq!(text_of(&b[0]), "Look:");
        assert_eq!(b[1].body, Body::Image { src: "docs/shot.png".into(), alt: "a shot".into(), title: "T".into() });
        assert_eq!(text_of(&b[2]), "and more.");
        // In a table cell and a heading: linked alt text.
        let Body::Table { rows, .. } = &b[3].body else { panic!() };
        assert_eq!(rows[0][0].text, "🖼 c");
        assert_eq!(rows[0][0].link_at(3), Some(&Link::Url("c.png".into())));
        assert_eq!(text_of(&b[4]), "🖼 h");
        assert_eq!((&b[5].body, b[5].quote), (&Body::Image { src: "q.png".into(), alt: "q".into(), title: String::new() }, 1));
        assert_eq!(images(&b).map(|(s, _, _)| s).collect::<Vec<_>>(), ["docs/shot.png", "q.png"]);
        assert!(b[1].fragments().is_empty());
        let streamed = "Intro\n\n![one](a.png)\n\n- item ![two `x`](b.png) tail\n\ntext ![](c.png)";
        let mut prev = Vec::new();
        for end in 1..=streamed.len() {
            let inc = reparse_tail(&prev, &streamed[..end]);
            assert_eq!(inc, parse(&streamed[..end]), "prefix {:?}", &streamed[..end]);
            prev = inc;
        }
        assert_eq!(images(&prev).map(|(_, a, _)| a).collect::<Vec<_>>(), ["one", "two x", ""]);
    }

    #[test]
    fn footnotes_numbered_at_the_end() {
        let b = parse("Second[^b] and first[^a], again[^b].\n\n[^a]: Note A.\n[^b]: Note B\n    with more.\n[^unused]: Dropped.\n\nAfter.");
        let texts: Vec<&str> = b.iter().map(text_of).collect();
        assert_eq!(texts, ["Second[1] and first[2], again[1].", "After.", "", "Note B\nwith more.", "Note A."]);
        assert_eq!(b[2].body, Body::Rule);
        assert!(matches!(&b[3].body, Body::Text { kind: BlockKind::Item { marker: Marker::Ordered(1), .. }, .. }));
        assert!(matches!(&b[4].body, Body::Text { kind: BlockKind::Item { marker: Marker::Ordered(2), .. }, .. }));
        // Streaming text with footnotes is always parsed whole.
        let md = "x[^1]\n\n[^1]: y";
        assert_eq!(reparse_tail(&parse("x[^1]"), md), parse(md));
    }

    #[test]
    fn fragments_and_plain_text() {
        let b = parse("# T\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n---\n\n```\nx\n```");
        assert_eq!(plain_text(&b), "T\na\tb\n1\t2\nx");
    }
}
