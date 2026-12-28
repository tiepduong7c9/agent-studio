//! Images in the thread (MEDIA-001…MEDIA-006): inline images, placeholders
//! that say why an image can't show, and the per-session lightbox gallery.
//! What to show comes from `studio_core::media` (fixture-tested); loading
//! and the cache are in `crate::images`.

use super::{ThreadEvent, ThreadView};
use crate::images::{fit, ImageRef, Slot};
use gpui::{
    anchored, deferred, div, img, point, prelude::*, px, rgb, rgba, AnyElement, App, Context, KeyBinding, MouseButton, ObjectFit,
    SharedString, Window,
};
use studio_core::markdown;
use studio_core::media::{image_view, lightbox_bar, lightbox_step, tool_image_urls, GalleryImage, ImageSrc, ImageSrcOptions, Load};
use studio_core::thread::ThreadItem;
use ui::assets::icon;
use ui::theme::*;

gpui::actions!(image_lightbox, [LightboxPrev, LightboxNext, LightboxClose]);

pub fn bind_keys(cx: &mut App) {
    let c = Some("ImageLightbox");
    cx.bind_keys([
        KeyBinding::new("left", LightboxPrev, c),
        KeyBinding::new("right", LightboxNext, c),
        KeyBinding::new("escape", LightboxClose, c),
    ]);
}

/// Where an image sits; sets its size caps (Electron's CSS).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ImgStyle {
    /// Assistant markdown and plans: `max-height: 360px; max-width: 100%`.
    Markdown,
    /// Tool results, under the card header: `max-height: 240px`.
    Tool,
    /// Pasted images in a user bubble: 220 × 220 at most.
    User,
}

/// The gallery being shown.
pub struct Lightbox {
    pub images: Vec<ImageRef>,
    pub index: usize,
}

/// The images of one thread item, in the order they're drawn.
pub fn row_images(item: &ThreadItem, blocks: Option<&[markdown::Block]>, opts: &ImageSrcOptions<'_>) -> Vec<ImageRef> {
    match item {
        ThreadItem::User { images: Some(imgs), .. } => imgs.iter().map(|i| ImageRef::data(&i.mime_type, &i.data, "Pasted image")).collect(),
        ThreadItem::Assistant { .. } | ThreadItem::Permission { .. } => {
            blocks.map(|b| markdown::images(b).map(|(s, a, t)| ImageRef::new(s, a, t, opts)).collect()).unwrap_or_default()
        }
        ThreadItem::Tool { title, tool_kind, content, .. } => {
            let title = studio_core::cards::display_title(tool_kind.as_deref(), title);
            tool_image_urls(content)
                .iter()
                .enumerate()
                .map(|(i, u)| ImageRef::new(u, &format!("{title} — image {}", i + 1), "", opts))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// The lightbox's entry for an image: caption and file path (MEDIA-005/006).
fn gallery_image(r: &ImageRef) -> GalleryImage {
    let v = image_view(Some(&r.raw), Some(&r.alt), Some(&r.title), &r.src, true, &Load::Loaded);
    let path = match &r.src {
        ImageSrc::File { abs, .. } => Some(abs.clone()),
        _ => None,
    };
    GalleryImage { src: r.src.clone(), caption: v.caption, path }
}

fn round_button(id: impl Into<SharedString>, name: &'static str, size: f32) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id.into())
        .size(px(size))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(0xffffff1f))
        .hover(|d| d.bg(rgba(0xffffff3d)))
        .cursor_pointer()
        .child(icon(name, px(size * 0.5), rgb(0xffffff)))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

impl ThreadView {
    /// The width a markdown image may take (the list's width minus gutters).
    fn image_max_width(&self) -> f32 {
        let w = self.list_width;
        if w > 100. {
            w - 34. - 20. - 8.
        } else {
            600.
        }
    }

    /// One image of row `row` (the `n`-th it draws): the image, a loading box,
    /// or the placeholder saying why it can't show (MEDIA-002).
    pub(super) fn image_el(&mut self, row: usize, n: usize, r: &ImageRef, style: ImgStyle, cx: &mut Context<Self>) -> AnyElement {
        let loadable = self.images.read(cx).loadable(&r.src);
        let slot = if loadable { self.images.update(cx, |s, cx| s.get(r, cx)) } else { Slot::Failed(None) };
        let has_provider = !matches!(r.src, ImageSrc::File { .. }) || loadable;
        let view = image_view(Some(&r.raw), Some(&r.alt), Some(&r.title), &r.src, has_provider, &slot.load());
        let id = SharedString::from(format!("img-{row}-{n}"));
        if let Some(p) = view.placeholder {
            let tip = p.tooltip.clone();
            // `inline-flex` in Electron: as wide as its text, not the row.
            let wrap = div().flex().max_w_full();
            return wrap
                .child(
                    div()
                        .id(id)
                        .flex()
                        .items_start()
                        .gap(px(6.))
                        .max_w_full()
                        .my(px(4.))
                        .px(px(9.))
                        .py(px(6.))
                        .border_1()
                        .border_dashed()
                        .border_color(rgb(BORDER()))
                        .rounded(px(6.))
                        .text_size(px(12.))
                        .text_color(rgb(DIM()))
                        .when_some(tip, |d, t| {
                            d.tooltip(move |window, cx| gpui_component::tooltip::Tooltip::new(t.clone()).build(window, cx))
                        })
                        .child(div().pt(px(1.)).child(icon("image-off", px(14.), rgb(DIM()))))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .when_some(p.alt, |d, a| d.child(div().text_color(rgb(TEXT())).child(a)))
                                .child(div().child(p.text)),
                        ),
                )
                .into_any_element();
        }
        let (max_w, max_h) = match style {
            ImgStyle::Markdown => (self.image_max_width(), 360.),
            ImgStyle::Tool => (self.image_max_width() - 18., 240.),
            ImgStyle::User => (220., 220.),
        };
        let Slot::Ready(d) = slot else {
            // Loading: a quiet box of the usual thumbnail size.
            let (w, h) = if style == ImgStyle::User { (120., 80.) } else { (160., 100.) };
            return div()
                .id(id)
                .w(px(w))
                .h(px(h))
                .my(px(if style == ImgStyle::Markdown { 6. } else { 0. }))
                .rounded(px(6.))
                .border_1()
                .border_color(rgb(BORDER()))
                .bg(rgb(PANEL()))
                .flex()
                .items_center()
                .justify_center()
                .child(icon("loader-circle", px(14.), rgb(FAINT())))
                .into_any_element();
        };
        let (w, h) = fit(d.w, d.h, max_w, max_h);
        let tip = view.caption.clone();
        div()
            .id(id)
            .flex_none()
            .w(px(w + 2.))
            .h(px(h + 2.))
            .my(px(if style == ImgStyle::Markdown { 6. } else { 0. }))
            .rounded(px(if style == ImgStyle::User { 8. } else { 6. }))
            .border_1()
            .border_color(rgb(if style == ImgStyle::User { BORDER() } else { SURFACE() }))
            .overflow_hidden()
            .cursor_pointer()
            .tooltip(move |window, cx| gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
            .child(img(d.img.clone()).w(px(w)).h(px(h)).object_fit(ObjectFit::Contain))
            // A click opens the gallery here; it never starts a text selection.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| this.open_gallery(row, n, window, cx)))
            .into_any_element()
    }

    /// The images of row `ix` drawn as `style`, rendered in order.
    pub(super) fn image_els(&mut self, ix: usize, style: ImgStyle, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let refs = self.rows.get(ix).map(|r| r.images.clone()).unwrap_or_default();
        refs.iter().enumerate().map(|(n, r)| self.image_el(ix, n, r, style, cx)).collect()
    }

    /// MEDIA-005: every image in the thread that can show, in chat order
    /// (failed and blocked ones are placeholders, as in Electron's DOM).
    fn gallery(&self, cx: &App) -> (Vec<ImageRef>, Vec<(usize, usize)>) {
        let store = self.images.read(cx);
        let mut out = Vec::new();
        let mut at = Vec::new();
        for (ri, row) in self.rows.iter().enumerate() {
            for (n, r) in row.images.iter().enumerate() {
                if store.loadable(&r.src) && !matches!(store.peek(r.key), Some(Slot::Failed(_))) {
                    out.push(r.clone());
                    at.push((ri, n));
                }
            }
        }
        (out, at)
    }

    /// Open the lightbox on image `n` of row `row`.
    pub fn open_gallery(&mut self, row: usize, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (images, at) = self.gallery(cx);
        let Some(index) = at.iter().position(|&p| p == (row, n)) else { return };
        self.lightbox = Some(Lightbox { images, index });
        self.selection = None;
        window.focus(&self.lightbox_focus, cx);
        cx.notify();
    }

    pub fn close_gallery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.lightbox.take().is_some() {
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    fn step_gallery(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(lb) = self.lightbox.as_mut() {
            if lb.images.len() > 1 {
                lb.index = lightbox_step(lb.index, lb.images.len(), forward);
                cx.notify();
            }
        }
    }

    pub(super) fn lightbox_prev(&mut self, _: &LightboxPrev, _: &mut Window, cx: &mut Context<Self>) {
        self.step_gallery(false, cx);
    }

    pub(super) fn lightbox_next(&mut self, _: &LightboxNext, _: &mut Window, cx: &mut Context<Self>) {
        self.step_gallery(true, cx);
    }

    pub(super) fn lightbox_close(&mut self, _: &LightboxClose, window: &mut Window, cx: &mut Context<Self>) {
        self.close_gallery(window, cx);
    }

    /// Open the gallery at its `i`-th image (screenshots, probe).
    #[cfg(feature = "screenshot")]
    pub fn open_gallery_at(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (_, at) = self.gallery(cx);
        let Some(&(row, n)) = at.get(i) else { return false };
        self.open_gallery(row, n, window, cx);
        true
    }

    /// Screenshot helper: scroll up from the end, open the gallery.
    #[cfg(feature = "screenshot")]
    pub fn demo_media(&mut self, scroll: Option<f32>, lightbox: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(s) = scroll {
            self.list.set_follow_mode(gpui::FollowMode::Normal);
            self.list.scroll_to_end();
            self.list.scroll_by(px(-s));
        }
        if let Some(i) = lightbox {
            if self.lightbox.is_none() {
                self.open_gallery_at(i, window, cx);
            }
        }
        cx.notify();
    }

    /// (index, count, caption) of the open lightbox (probe).
    #[cfg(feature = "screenshot")]
    pub fn lightbox_state(&self) -> Option<(usize, usize, String)> {
        let lb = self.lightbox.as_ref()?;
        Some((lb.index, lb.images.len(), gallery_image(&lb.images[lb.index]).caption))
    }

    /// The full-window viewer (MEDIA-005/006): ←/→ page with wrap-around,
    /// Esc / × / a click on the backdrop closes; the keys go to its own focus,
    /// so the composer never sees them.
    pub(super) fn render_lightbox(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let lb = self.lightbox.as_ref()?;
        let count = lb.images.len();
        let index = lb.index.min(count.checked_sub(1)?);
        let cur = lb.images[index].clone();
        let entries: Vec<GalleryImage> = lb.images.iter().map(gallery_image).collect();
        let (counter, caption, path) = lightbox_bar(&entries, index)?;
        let file_path = entries[index].path.clone();
        let local = match &cur.src {
            ImageSrc::File { root, .. } => self.images.read(cx).provider(root).is_some_and(|p| p.is_local()),
            _ => false,
        };
        let vp = window.viewport_size();
        let (vw, vh) = (f32::from(vp.width), f32::from(vp.height));
        let slot = self.images.update(cx, |s, cx| s.get(&cur, cx));
        let picture: AnyElement = match slot {
            Slot::Ready(d) => {
                let (w, h) = fit(d.w, d.h, (vw - 128.).max(40.), (vh - 120.).max(40.));
                div()
                    .id("lightbox-img")
                    .w(px(w))
                    .h(px(h))
                    .rounded(px(4.))
                    .overflow_hidden()
                    .shadow_lg()
                    .bg(rgb(0xffffff))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(img(d.img.clone()).w(px(w)).h(px(h)).object_fit(ObjectFit::Contain))
                    .into_any_element()
            }
            Slot::Loading => icon("loader-circle", px(22.), rgb(0xcccccc)).into_any_element(),
            Slot::Failed(_) => div().text_color(rgb(0xcccccc)).child("Couldn't load the image").into_any_element(),
        };
        let action = |id: &'static str, ic: &'static str, label: &'static str| {
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .gap(px(5.))
                .px(px(10.))
                .py(px(4.))
                .rounded(px(5.))
                .border_1()
                .border_color(rgba(0xffffff40))
                .bg(rgba(0xffffff14))
                .hover(|d| d.bg(rgba(0xffffff33)))
                .cursor_pointer()
                .child(icon(ic, px(13.), rgb(0xffffff)))
                .child(label)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        let bar = div()
            .id("lightbox-bar")
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(20.))
            .py(px(12.))
            .bg(rgba(0x00000080))
            .text_size(px(12.5))
            .text_color(rgb(0xffffff))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when_some(counter, |d, c| d.child(div().flex_none().opacity(0.7).child(c)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(div().truncate().child(caption))
                    .when_some(path, |d, p| d.child(div().truncate().opacity(0.6).child(p))),
            )
            .when_some(file_path.clone(), |d, p| {
                // "Open file" goes to the editor's image viewer once it exists (Phase 4).
                d.child(action("lightbox-open", "square-arrow-out-up-right", "Open file").on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.close_gallery(window, cx);
                        cx.emit(ThreadEvent::OpenImage(p.clone()));
                    },
                )))
            })
            .when(local, |d| {
                let p = file_path.clone().unwrap_or_default();
                d.child(
                    action("lightbox-reveal", "folder-open", "Reveal").on_click(move |_, _, cx| cx.reveal_path(std::path::Path::new(&p))),
                )
            });
        let overlay = div()
            .id("lightbox")
            .occlude()
            .track_focus(&self.lightbox_focus)
            .key_context("ImageLightbox")
            .on_action(cx.listener(Self::lightbox_prev))
            .on_action(cx.listener(Self::lightbox_next))
            .on_action(cx.listener(Self::lightbox_close))
            .relative()
            .w(px(vw))
            .h(px(vh))
            .flex()
            .items_center()
            .justify_center()
            .pt(px(48.))
            .pb(px(72.))
            .px(px(64.))
            .bg(rgba(0x000000d1))
            .cursor_default()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.close_gallery(window, cx);
                }),
            )
            .child(picture)
            .child(div().absolute().top(px(14.)).right(px(14.)).child(
                round_button("lightbox-close", "x", 34.).on_click(cx.listener(|this, _, window, cx| this.close_gallery(window, cx))),
            ))
            .when(count > 1, |d| {
                d.child(div().absolute().left(px(14.)).top(px(vh / 2. - 20.)).child(
                    round_button("lightbox-prev", "chevron-left", 40.).on_click(cx.listener(|this, _, _, cx| this.step_gallery(false, cx))),
                ))
                .child(div().absolute().right(px(14.)).top(px(vh / 2. - 20.)).child(
                    round_button("lightbox-next", "chevron-right", 40.).on_click(cx.listener(|this, _, _, cx| this.step_gallery(true, cx))),
                ))
            })
            .child(bar);
        Some(deferred(anchored().position(point(px(0.), px(0.))).child(overlay)).with_priority(3).into_any_element())
    }
}
