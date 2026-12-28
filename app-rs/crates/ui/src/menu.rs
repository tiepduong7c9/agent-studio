//! UI-003: a context menu drawn at the pointer (or under a button) and nudged
//! back inside the window. Rows are actions (optional ✓, icon, description),
//! disabled rows, headings, separators and submenus (› arrow, open on hover or
//! click, flipped to the left near the right edge). It closes on an outside
//! mouse-down (incl. another right-click), Escape, or choosing a row; the owner
//! gets [`MenuEvent::Chose`] with the row's id or [`MenuEvent::Dismissed`].
//!
//! Also used for the composer's mode / model / effort dropdowns (MODEL-001…005).

use crate::assets::icon;
use crate::theme::*;
use gpui::{
    anchored, deferred, div, point, prelude::*, px, relative, rgb, AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable,
    KeyBinding, MouseButton, Pixels, Point, SharedString, Subscription, Window,
};

gpui::actions!(context_menu, [Dismiss]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", Dismiss, Some("ContextMenu"))]);
}

#[derive(Clone, Debug)]
pub enum MenuItem {
    Action {
        id: SharedString,
        label: SharedString,
        checked: bool,
        icon: Option<&'static str>,
        enabled: bool,
        description: Option<SharedString>,
        /// An animal face drawn as a small avatar before the label (Character submenu).
        face: Option<&'static str>,
    },
    /// A non-clickable heading ("Permission mode").
    Label(SharedString),
    Separator,
    Submenu {
        label: SharedString,
        items: Vec<MenuItem>,
        start_open: bool,
        active: bool,
    },
}

impl MenuItem {
    pub fn action(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        MenuItem::Action { id: id.into(), label: label.into(), checked: false, icon: None, enabled: true, description: None, face: None }
    }

    pub fn face(mut self, animal: &'static str) -> Self {
        if let MenuItem::Action { face, .. } = &mut self {
            *face = Some(animal);
        }
        self
    }

    /// A submenu row.
    pub fn submenu(label: impl Into<SharedString>, items: Vec<MenuItem>) -> Self {
        MenuItem::Submenu { label: label.into(), items, start_open: false, active: false }
    }

    pub fn checked(mut self, on: bool) -> Self {
        if let MenuItem::Action { checked, .. } = &mut self {
            *checked = on;
        }
        self
    }

    pub fn enabled(mut self, on: bool) -> Self {
        if let MenuItem::Action { enabled, .. } = &mut self {
            *enabled = on;
        }
        self
    }

    pub fn icon(mut self, name: &'static str) -> Self {
        if let MenuItem::Action { icon, .. } = &mut self {
            *icon = Some(name);
        }
        self
    }

    pub fn description(mut self, d: Option<impl Into<SharedString>>) -> Self {
        if let MenuItem::Action { description, .. } = &mut self {
            *description = d.map(Into::into);
        }
        self
    }
}

pub enum MenuEvent {
    Chose(SharedString),
    Dismissed,
}

pub struct ContextMenu {
    items: Vec<MenuItem>,
    focus: FocusHandle,
    /// Index of the open submenu row.
    open_sub: Option<usize>,
    /// Open submenus to the left (the menu sits near the right edge).
    flip: bool,
    min_width: Pixels,
}

impl EventEmitter<MenuEvent> for ContextMenu {}

impl Focusable for ContextMenu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

const SUB_W: f32 = 240.;

impl ContextMenu {
    pub fn new(items: Vec<MenuItem>, cx: &mut Context<Self>) -> Self {
        let open_sub = items.iter().position(|i| matches!(i, MenuItem::Submenu { start_open: true, .. }));
        ContextMenu { items, focus: cx.focus_handle(), open_sub, flip: false, min_width: px(180.) }
    }

    pub fn min_width(mut self, w: Pixels) -> Self {
        self.min_width = w;
        self
    }

    /// Labels of the rows, submenu rows prefixed "› " and their children indented (probes).
    pub fn labels(&self) -> Vec<String> {
        fn walk(items: &[MenuItem], depth: usize, out: &mut Vec<String>) {
            for i in items {
                let pad = "  ".repeat(depth);
                match i {
                    MenuItem::Action { label, checked, enabled, .. } => {
                        out.push(format!("{pad}{label}{}{}", if *checked { " ✓" } else { "" }, if *enabled { "" } else { " (disabled)" }))
                    }
                    MenuItem::Label(l) => out.push(format!("{pad}# {l}")),
                    MenuItem::Separator => out.push(format!("{pad}—")),
                    MenuItem::Submenu { label, items, .. } => {
                        out.push(format!("{pad}› {label}"));
                        walk(items, depth + 1, out);
                    }
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.items, 0, &mut out);
        out
    }

    /// Open the first submenu (screenshots).
    pub fn open_first_submenu(&mut self, cx: &mut Context<Self>) {
        self.open_sub = self.items.iter().position(|i| matches!(i, MenuItem::Submenu { .. }));
        cx.notify();
    }

    pub fn submenu_open(&self) -> bool {
        self.open_sub.is_some()
    }

    /// Choose a row by id, as a click would (probes). False if absent/disabled.
    pub fn choose(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        fn find(items: &[MenuItem], id: &str) -> Option<bool> {
            items.iter().find_map(|i| match i {
                MenuItem::Action { id: x, enabled, .. } if x.as_ref() == id => Some(*enabled),
                MenuItem::Submenu { items, .. } => find(items, id),
                _ => None,
            })
        }
        if find(&self.items, id) == Some(true) {
            cx.emit(MenuEvent::Chose(SharedString::from(id.to_string())));
            true
        } else {
            false
        }
    }

    fn render_items(&self, items: &[MenuItem], top: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        items
            .iter()
            .enumerate()
            .map(|(ix, item)| match item {
                MenuItem::Separator => div().my_1().h(px(1.)).bg(rgb(BORDER())).into_any_element(),
                MenuItem::Label(l) => {
                    div().px_2().pt_1().pb(px(2.)).text_size(px(11.)).text_color(rgb(FAINT())).child(l.clone()).into_any_element()
                }
                MenuItem::Action { id, label, checked, icon: ic, enabled, description, face } => {
                    let id2 = id.clone();
                    let enabled = *enabled;
                    div()
                        .id(SharedString::from(format!("mi-{id}")))
                        .flex()
                        .flex_col()
                        .px_2()
                        .py(px(3.))
                        .rounded_sm()
                        .text_color(rgb(if enabled { TEXT() } else { FAINT() }))
                        .when(enabled, |d| d.cursor_pointer().hover(|d| d.bg(rgb(SURFACE()))))
                        .when(*checked, |d| d.bg(rgb(SURFACE())))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .when_some(*ic, |d, n| d.child(icon(n, px(13.), rgb(DIM()))))
                                .when_some(*face, |d, a| d.child(crate::avatar::still(a, 16.)))
                                .child(div().flex_1().child(label.clone()))
                                .when(*checked, |d| d.child(icon("check", px(12.), rgb(ACCENT())))),
                        )
                        .when_some(description.clone(), |d, t| d.child(div().text_size(px(11.)).text_color(rgb(DIM())).child(t)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |_, _, _, cx| {
                                cx.stop_propagation();
                                if enabled {
                                    cx.emit(MenuEvent::Chose(id2.clone()));
                                }
                            }),
                        )
                        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                            // Hovering another top-level row closes an open submenu.
                            if *hovered && top && this.open_sub.is_some() {
                                this.open_sub = None;
                                cx.notify();
                            }
                        }))
                        .into_any_element()
                }
                MenuItem::Submenu { label, items, active, .. } => {
                    let open = top && self.open_sub == Some(ix);
                    let children = if open { self.render_items(items, false, cx) } else { Vec::new() };
                    let flip = self.flip;
                    div()
                        .id(SharedString::from(format!("sub-{ix}")))
                        .relative()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .px_2()
                                .py(px(3.))
                                .rounded_sm()
                                .cursor_pointer()
                                .when(open || *active, |d| d.bg(rgb(SURFACE())))
                                .hover(|d| d.bg(rgb(SURFACE())))
                                .child(div().flex_1().child(label.clone()))
                                .child(icon("chevron-right", px(12.), rgb(DIM()))),
                        )
                        .when(open, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .top(px(-4.))
                                    .when(!flip, |d| d.left(relative(1.)).ml_1())
                                    .when(flip, |d| d.right(relative(1.)).mr_1())
                                    .w(px(SUB_W))
                                    .p_1()
                                    .flex()
                                    .flex_col()
                                    .rounded_md()
                                    .bg(rgb(PANEL()))
                                    .border_1()
                                    .border_color(rgb(BORDER()))
                                    .shadow_lg()
                                    .children(children),
                            )
                        })
                        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                            if *hovered && this.open_sub != Some(ix) {
                                this.open_sub = Some(ix);
                                cx.notify();
                            }
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.open_sub = if this.open_sub == Some(ix) { None } else { Some(ix) };
                                cx.notify();
                            }),
                        )
                        .into_any_element()
                }
            })
            .collect()
    }
}

impl Render for ContextMenu {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let items = self.items.clone();
        let rows = self.render_items(&items, true, cx);
        div()
            .id("context-menu")
            .key_context("ContextMenu")
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &Dismiss, _, cx| cx.emit(MenuEvent::Dismissed)))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(MenuEvent::Dismissed)))
            .min_w(self.min_width)
            .max_w(px(360.))
            .p_1()
            .flex()
            .flex_col()
            .rounded_md()
            .bg(rgb(PANEL()))
            .border_1()
            .border_color(rgb(BORDER()))
            .shadow_lg()
            .text_size(px(12.5))
            .children(rows)
    }
}

/// An open menu, as the owning view keeps it.
pub struct OpenMenu {
    pub menu: Entity<ContextMenu>,
    pub at: Point<Pixels>,
    /// What the menu is for (the owner's own tag, e.g. a URL or "mode").
    pub tag: String,
    anchor: gpui::Anchor,
    _sub: Subscription,
}

impl OpenMenu {
    /// Create, focus and subscribe. `on_event` runs in the owner; the owner
    /// should drop the `OpenMenu` on any event.
    pub fn new<V: 'static>(
        items: Vec<MenuItem>,
        at: Point<Pixels>,
        tag: impl Into<String>,
        window: &mut Window,
        cx: &mut Context<V>,
        on_event: impl Fn(&mut V, &str, &MenuEvent, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        let flip = f32::from(at.x) + 2. * SUB_W + 40. > f32::from(window.viewport_size().width);
        let menu = cx.new(|cx| {
            let mut m = ContextMenu::new(items, cx);
            m.flip = flip;
            m
        });
        let tag: String = tag.into();
        let t = tag.clone();
        let sub = cx.subscribe_in(&menu, window, move |this, _, ev: &MenuEvent, window, cx| on_event(this, &t, ev, window, cx));
        let fh = menu.read(cx).focus.clone();
        window.focus(&fh, cx);
        OpenMenu { menu, at, tag, anchor: gpui::Anchor::TopLeft, _sub: sub }
    }

    /// Open upwards from the point (dropdowns in the composer toolbar).
    pub fn above(mut self) -> Self {
        self.anchor = gpui::Anchor::BottomLeft;
        self
    }

    /// The menu, anchored at its point and kept inside the window.
    pub fn render(&self) -> AnyElement {
        deferred(
            anchored()
                .anchor(self.anchor)
                .position(point(self.at.x, self.at.y))
                .snap_to_window_with_margin(px(8.))
                .child(self.menu.clone()),
        )
        .with_priority(3)
        .into_any_element()
    }
}
