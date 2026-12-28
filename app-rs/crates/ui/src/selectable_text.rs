//! Selectable rich text for GPUI (which has none built in).
//!
//! Selection lives in **model coordinates** (`studio_core::selection`): a
//! position is (row, fragment, byte offset). Each [`SelectableText`] element
//! is one fragment; while painting it records its bounds and text layout in
//! a shared [`TextRegistry`], which the owning view uses to hit-test mouse
//! positions. Rows that scroll out of a virtual list simply stop
//! registering — the selection itself is unaffected, and is painted again
//! when they come back.

use gpui::{
    fill, px, App, Bounds, CursorStyle, Element, ElementId, GlobalElementId, HighlightStyle, Hitbox, HitboxBehavior, Hsla,
    InspectorElementId, LayoutId, Pixels, Point, SharedString, StrikethroughStyle, StyledText, TextLayout, UnderlineStyle, Window,
};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use studio_core::markdown::{Inline, Link};

/// Identifies one selectable fragment: (row, fragment index in the row).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FragKey {
    pub row: usize,
    pub frag: usize,
}

struct Painted {
    key: FragKey,
    bounds: Bounds<Pixels>,
    layout: TextLayout,
}

/// Fragments painted in the current frame (cleared by the owner before each render).
#[derive(Clone, Default)]
pub struct TextRegistry(Rc<RefCell<Vec<Painted>>>);

impl TextRegistry {
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    pub fn len(&self) -> usize {
        self.0.borrow().len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.borrow().is_empty()
    }

    /// Where text was painted this frame (probes: a press that starts a selection).
    pub fn painted_bounds(&self) -> Vec<Bounds<Pixels>> {
        self.0.borrow().iter().map(|p| p.bounds).collect()
    }

    fn push(&self, key: FragKey, bounds: Bounds<Pixels>, layout: TextLayout) {
        let mut v = self.0.borrow_mut();
        v.retain(|p| p.key != key);
        v.push(Painted { key, bounds, layout });
    }

    /// The fragment and byte offset under (or nearest to) `pos`. `exact` is
    /// true when `pos` is inside the fragment's bounds.
    pub fn hit_test(&self, pos: Point<Pixels>) -> Option<(FragKey, usize, bool)> {
        let v = self.0.borrow();
        // Inside a fragment?
        if let Some(p) = v.iter().find(|p| p.bounds.contains(&pos)) {
            let ix = p.layout.index_for_position(pos).unwrap_or_else(|e| e);
            return Some((p.key, ix, true));
        }
        // Otherwise the nearest one: first by vertical distance, then horizontal.
        let dist = |b: &Bounds<Pixels>| {
            let dy = if pos.y < b.top() {
                b.top() - pos.y
            } else if pos.y > b.bottom() {
                pos.y - b.bottom()
            } else {
                px(0.)
            };
            let dx = if pos.x < b.left() {
                b.left() - pos.x
            } else if pos.x > b.right() {
                pos.x - b.right()
            } else {
                px(0.)
            };
            (dy, dx)
        };
        let p = v.iter().min_by(|a, b| {
            let (da, db) = (dist(&a.bounds), dist(&b.bounds));
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        })?;
        let b = p.bounds;
        // Clamp into the fragment: above → start, below → end, beside → same line.
        let ix = if pos.y < b.top() {
            0
        } else if pos.y > b.bottom() {
            p.layout.len()
        } else {
            let x = pos.x.clamp(b.left(), b.right() - px(1.));
            p.layout.index_for_position(gpui::point(x, pos.y)).unwrap_or_else(|e| e)
        };
        Some((p.key, ix, false))
    }

    /// Where fragment `key`'s byte `ix` is on screen (top-left, line height), if painted.
    pub fn position_of(&self, key: FragKey, ix: usize) -> Option<(Point<Pixels>, Pixels)> {
        let v = self.0.borrow();
        let p = v.iter().find(|p| p.key == key)?;
        Some((p.layout.position_for_index(ix.min(p.layout.len()))?, p.layout.line_height()))
    }

    /// The topmost painted fragment's bounds top, if any (for popover placement).
    pub fn bounds_of(&self, key: FragKey) -> Option<Bounds<Pixels>> {
        self.0.borrow().iter().find(|p| p.key == key).map(|p| p.bounds)
    }
}

/// Colours used for links and inline code.
#[derive(Clone, Copy)]
pub struct TextColors {
    pub link: Hsla,
    pub code_fg: Hsla,
    pub code_bg: Hsla,
    pub selection: Hsla,
}

/// Highlights (bold, italic, code, strike, links) for an inline's runs.
pub fn highlights(inl: &Inline, c: &TextColors) -> Vec<(Range<usize>, HighlightStyle)> {
    inl.runs
        .iter()
        .filter_map(|r| {
            let s = r.style;
            if s == Default::default() && r.link.is_none() {
                return None;
            }
            let mut h = HighlightStyle::default();
            if s.bold {
                h.font_weight = Some(gpui::FontWeight::BOLD);
            }
            if s.italic {
                h.font_style = Some(gpui::FontStyle::Italic);
            }
            if s.code {
                h.background_color = Some(c.code_bg);
                h.color = Some(c.code_fg);
            }
            if s.strike {
                h.strikethrough = Some(StrikethroughStyle { thickness: px(1.), color: None });
            }
            if r.link.is_some() {
                h.color = Some(c.link);
                if matches!(r.link, Some(Link::Url(_))) {
                    h.underline = Some(UnderlineStyle { thickness: px(1.), color: Some(c.link), wavy: false });
                }
            }
            Some((r.range.clone(), h))
        })
        .collect()
}

/// One selectable fragment.
pub struct SelectableText {
    key: FragKey,
    text: StyledText,
    selected: Option<Range<usize>>,
    links: Vec<Range<usize>>,
    registry: TextRegistry,
    selection_color: Hsla,
}

impl SelectableText {
    /// Plain text.
    pub fn new(key: FragKey, text: impl Into<SharedString>, registry: &TextRegistry) -> Self {
        SelectableText {
            key,
            text: StyledText::new(text),
            selected: None,
            links: Vec::new(),
            registry: registry.clone(),
            selection_color: gpui::rgba(crate::theme::SELECTION()).into(),
        }
    }

    /// Text with highlight styles (syntax-highlighted code, dimmed parts).
    pub fn highlighted(
        key: FragKey,
        text: impl Into<SharedString>,
        highlights: Vec<(Range<usize>, HighlightStyle)>,
        registry: &TextRegistry,
    ) -> Self {
        let mut st = Self::new(key, text, registry);
        if !highlights.is_empty() {
            st.text = st.text.with_highlights(highlights);
        }
        st
    }

    /// Styled markdown inline: highlights, monospace code spans, link cursors.
    pub fn inline(key: FragKey, inl: &Inline, mono: &'static str, colors: &TextColors, registry: &TextRegistry) -> Self {
        let mono_ranges: Vec<(Range<usize>, SharedString)> =
            inl.runs.iter().filter(|r| r.style.code).map(|r| (r.range.clone(), SharedString::new_static(mono))).collect();
        let mut text = StyledText::new(inl.text.clone()).with_highlights(highlights(inl, colors));
        if !mono_ranges.is_empty() {
            text = text.with_font_family_overrides(mono_ranges);
        }
        SelectableText {
            key,
            text,
            selected: None,
            links: inl.runs.iter().filter(|r| r.link.is_some()).map(|r| r.range.clone()).collect(),
            registry: registry.clone(),
            selection_color: colors.selection,
        }
    }

    /// The selected byte range of this fragment.
    pub fn selected(mut self, r: Option<Range<usize>>) -> Self {
        self.selected = r;
        self
    }

    /// The whole fragment is a link (pointer cursor).
    pub fn whole_link(mut self, yes: bool, len: usize) -> Self {
        if yes {
            self.links = std::iter::once(0..len).collect();
        }
        self
    }

    pub fn selection_color(mut self, c: Hsla) -> Self {
        self.selection_color = c;
        self
    }
}

/// Rectangles covering `r` in a laid-out text (first line from the start
/// x to the right edge, full middle lines, last line up to the end x).
pub fn range_rects(layout: &TextLayout, bounds: Bounds<Pixels>, r: Range<usize>) -> Vec<Bounds<Pixels>> {
    let lh = layout.line_height();
    let (Some(a), Some(b)) = (layout.position_for_index(r.start), layout.position_for_index(r.end)) else {
        return Vec::new();
    };
    if (a.y - b.y).abs() < px(0.5) {
        let w = (b.x - a.x).max(px(3.));
        return vec![Bounds::new(a, gpui::size(w, lh))];
    }
    let mut out = vec![Bounds::new(a, gpui::size((bounds.right() - a.x).max(px(3.)), lh))];
    let mid_top = a.y + lh;
    if b.y > mid_top {
        out.push(Bounds::new(gpui::point(bounds.left(), mid_top), gpui::size(bounds.size.width, b.y - mid_top)));
    }
    out.push(Bounds::new(gpui::point(bounds.left(), b.y), gpui::size((b.x - bounds.left()).max(px(3.)), lh)));
    out
}

pub struct PrepaintState {
    link_hitboxes: Vec<Hitbox>,
}

impl Element for SelectableText {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        self.text.request_layout(None, None, window, cx)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> PrepaintState {
        self.text.prepaint(None, None, bounds, state, window, cx);
        let layout = self.text.layout().clone();
        let link_hitboxes = self
            .links
            .iter()
            .flat_map(|r| range_rects(&layout, bounds, r.clone()))
            .map(|b| window.insert_hitbox(b, HitboxBehavior::Normal))
            .collect();
        PrepaintState { link_hitboxes }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        prepaint: &mut PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.text.paint(None, None, bounds, state, &mut (), window, cx);
        let layout = self.text.layout().clone();
        if let Some(r) = self.selected.clone() {
            for rect in range_rects(&layout, bounds, r) {
                window.paint_quad(fill(rect, self.selection_color));
            }
        }
        for h in &prepaint.link_hitboxes {
            window.set_cursor_style(CursorStyle::PointingHand, h);
        }
        // Only the visible part counts for hit-testing (text inside a clipped,
        // scrolled box — tool output — must not catch clicks outside the box).
        let visible = bounds.intersect(&window.content_mask().bounds);
        if visible.size.width > px(0.) && visible.size.height > px(0.) {
            self.registry.push(self.key, visible, layout);
        }
    }
}
