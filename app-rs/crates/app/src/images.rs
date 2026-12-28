//! Chat images (MEDIA-001…MEDIA-005): load and decode off the UI thread,
//! keep the decoded images in a bounded LRU cache, and drop evicted ones
//! from the GPU atlas.
//!
//! Sources come classified by `studio_core::media`: `data:` URIs are decoded
//! in place, https URLs downloaded (`host::media::fetch_https`), files read
//! through the `host::media::MediaProvider` of their root (local now; an SSH
//! provider in Phase 3). Raster images are decoded with the `image` crate
//! (the same version and formats gpui already links) and scaled down to at
//! most [`MAX_SIDE`] px; GIF/WebP animations and SVG go through gpui's own
//! decoder/renderer. GPUI's asset cache is not used: it never forgets.

use gpui::{Context, EventEmitter, ImageFormat, RenderImage, SvgRenderer};
use host::media::{fetch_https, MediaProvider, MAX_IMAGE_BYTES};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};
use studio_core::media::{classify_image_src, decode_data_url, ImageSrc, ImageSrcOptions, Load};

/// Decoded images are scaled down to this many pixels on their long side.
pub const MAX_SIDE: u32 = 4096;
/// Memory for decoded images (BGRA bytes) before the least recently drawn go.
pub const CACHE_BUDGET: usize = 256 * 1024 * 1024;
/// An image drawn this recently is never evicted (it is probably on screen).
const KEEP_RECENT: Duration = Duration::from_secs(2);

/// One image in the thread: what the message said and where it points.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageRef {
    pub src: ImageSrc,
    /// Hash of `src`, computed once (data URIs can be megabytes).
    pub key: u64,
    /// The src as written (placeholder text).
    pub raw: String,
    pub alt: String,
    pub title: String,
}

impl ImageRef {
    pub fn new(raw: &str, alt: &str, title: &str, opts: &ImageSrcOptions<'_>) -> Self {
        let src = classify_image_src(Some(raw), opts);
        let mut h = std::collections::hash_map::DefaultHasher::new();
        src.hash(&mut h);
        // A data URI as an <img> src is already "classified"; keep it short in `raw`.
        ImageRef { key: h.finish(), src, raw: raw.to_string(), alt: alt.to_string(), title: title.to_string() }
    }

    /// An image the message carries as base64 (a pasted image, a tool's screenshot).
    pub fn data(mime: &str, data: &str, alt: &str) -> Self {
        Self::new(&format!("data:{mime};base64,{data}"), alt, "", &ImageSrcOptions::default())
    }
}

/// gpui rasterises SVGs at this scale (sharp on Retina) and draws them back at 1×.
const SVG_SCALE: f32 = gpui::SMOOTH_SVG_SCALE_FACTOR;

/// A decoded image and its natural size in logical pixels.
#[derive(Clone)]
pub struct Decoded {
    pub img: Arc<RenderImage>,
    pub w: f32,
    pub h: f32,
}

impl Decoded {
    fn new(img: Arc<RenderImage>, scale: f32) -> Self {
        let s = img.size(0);
        Decoded { w: s.width.0 as f32 / scale, h: s.height.0 as f32 / scale, img }
    }
}

#[derive(Clone)]
pub enum Slot {
    Loading,
    Ready(Decoded),
    Failed(Option<String>),
}

impl Slot {
    pub fn load(&self) -> Load {
        match self {
            Slot::Loading => Load::Pending,
            Slot::Ready(_) => Load::Loaded,
            Slot::Failed(r) => Load::Failed(r.clone()),
        }
    }
}

struct Entry {
    slot: Slot,
    bytes: usize,
    used: Instant,
}

/// An image finished loading (or failed): rows showing it re-measure.
pub struct ImageLoaded(pub u64);

#[derive(Default)]
pub struct Stats {
    pub started: usize,
    pub decoded: usize,
    pub failed: usize,
    pub evicted: usize,
}

pub struct ImageStore {
    entries: HashMap<u64, Entry>,
    providers: Vec<Arc<dyn MediaProvider>>,
    used: usize,
    budget: usize,
    pub stats: Stats,
}

impl EventEmitter<ImageLoaded> for ImageStore {}

impl ImageStore {
    pub fn new() -> Self {
        ImageStore { entries: HashMap::new(), providers: Vec::new(), used: 0, budget: CACHE_BUDGET, stats: Stats::default() }
    }

    /// The folders files may be read from (the session's root, an agent's
    /// home and allowed folders). Failed file loads are forgotten so a new
    /// provider can retry them.
    pub fn set_providers(&mut self, providers: Vec<Arc<dyn MediaProvider>>) {
        self.providers = providers;
        self.entries.retain(|_, e| !matches!(e.slot, Slot::Failed(_)));
    }

    pub fn provider(&self, root: &str) -> Option<Arc<dyn MediaProvider>> {
        self.providers.iter().find(|p| p.root() == root).cloned()
    }

    /// Whether `src` can be loaded at all (a file needs its root's provider).
    pub fn loadable(&self, src: &ImageSrc) -> bool {
        match src {
            ImageSrc::Blocked { .. } => false,
            ImageSrc::File { root, .. } => self.provider(root).is_some(),
            _ => true,
        }
    }

    /// The state of `r`, without starting a load.
    pub fn peek(&self, key: u64) -> Option<Slot> {
        self.entries.get(&key).map(|e| e.slot.clone())
    }

    /// The state of `r`; starts loading it the first time.
    pub fn get(&mut self, r: &ImageRef, cx: &mut Context<Self>) -> Slot {
        if let Some(e) = self.entries.get_mut(&r.key) {
            e.used = Instant::now();
            return e.slot.clone();
        }
        let job = match &r.src {
            ImageSrc::Blocked { .. } => return Slot::Failed(None),
            ImageSrc::File { abs, root } => match self.provider(root) {
                Some(p) => Job::File(p, abs.clone()),
                None => return Slot::Failed(None),
            },
            ImageSrc::Data { url } => Job::Data(url.clone()),
            ImageSrc::Remote { url } => Job::Remote(url.clone()),
        };
        self.entries.insert(r.key, Entry { slot: Slot::Loading, bytes: 0, used: Instant::now() });
        self.stats.started += 1;
        let key = r.key;
        let svg = cx.svg_renderer();
        let task = cx.background_executor().spawn(async move { job.run(svg) });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |s, cx| s.finish(key, res, cx));
        })
        .detach();
        Slot::Loading
    }

    fn finish(&mut self, key: u64, res: Result<Decoded, Option<String>>, cx: &mut Context<Self>) {
        let Some(e) = self.entries.get_mut(&key) else { return };
        match res {
            Ok(d) => {
                let bytes = (0..d.img.frame_count()).filter_map(|i| d.img.as_bytes(i)).map(<[u8]>::len).sum();
                e.slot = Slot::Ready(d);
                e.bytes = bytes;
                self.used += bytes;
                self.stats.decoded += 1;
            }
            Err(why) => {
                e.slot = Slot::Failed(why);
                self.stats.failed += 1;
            }
        }
        self.evict(cx);
        cx.emit(ImageLoaded(key));
        cx.notify();
    }

    /// Drop the least recently drawn images until under budget.
    fn evict(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let ready: Vec<(u64, usize, Duration)> = self
            .entries
            .iter()
            .filter(|(_, e)| matches!(e.slot, Slot::Ready(_)))
            .map(|(k, e)| (*k, e.bytes, now.duration_since(e.used)))
            .collect();
        for k in victims(&ready, self.used, self.budget) {
            if let Some(Entry { slot: Slot::Ready(d), bytes, .. }) = self.entries.remove(&k) {
                self.used -= bytes;
                self.stats.evicted += 1;
                cx.drop_image(d.img, None);
            }
        }
    }

    /// Bytes of decoded images held (probe).
    #[cfg(feature = "screenshot")]
    pub fn used_bytes(&self) -> usize {
        self.used
    }
}

/// Which ready images to drop, least recently drawn first, to get `used`
/// under `budget`: (key, bytes, time since last drawn). Images drawn within
/// [`KEEP_RECENT`] stay, even over budget (they are likely on screen).
pub fn victims(ready: &[(u64, usize, Duration)], used: usize, budget: usize) -> Vec<u64> {
    let mut idle: Vec<&(u64, usize, Duration)> = ready.iter().filter(|e| e.2 > KEEP_RECENT).collect();
    idle.sort_by_key(|e| std::cmp::Reverse(e.2));
    let mut used = used;
    let mut out = Vec::new();
    for (k, bytes, _) in idle {
        if used <= budget {
            break;
        }
        used = used.saturating_sub(*bytes);
        out.push(*k);
    }
    out
}

enum Job {
    Data(String),
    Remote(String),
    File(Arc<dyn MediaProvider>, String),
}

impl Job {
    fn run(self, svg: SvgRenderer) -> Result<Decoded, Option<String>> {
        let (bytes, mime) = match self {
            Job::Data(url) => {
                let (mime, bytes) = decode_data_url(&url).ok_or(None)?;
                (bytes, Some(mime))
            }
            Job::Remote(url) => (fetch_https(&url, MAX_IMAGE_BYTES)?, None),
            Job::File(p, abs) => {
                let svg_ext = abs.to_ascii_lowercase().ends_with(".svg");
                (p.read(&abs, MAX_IMAGE_BYTES)?, svg_ext.then(|| "image/svg+xml".to_string()))
            }
        };
        decode(&bytes, mime.as_deref(), svg).map_err(|e| {
            eprintln!("[images] decode failed: {e}");
            // Electron's <img> says nothing more: "Couldn't load the image".
            None
        })
    }
}

/// Decode image bytes into a gpui image (BGRA frames), scaled to [`MAX_SIDE`].
pub fn decode(bytes: &[u8], mime: Option<&str>, svg: SvgRenderer) -> anyhow::Result<Decoded> {
    let format = image::guess_format(bytes).ok();
    let looks_svg = mime == Some("image/svg+xml") || {
        let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).to_ascii_lowercase();
        head.trim_start().starts_with('<') && head.contains("<svg")
    };
    match format {
        // Animated formats: gpui keeps every frame (and animates them).
        Some(f @ (image::ImageFormat::Gif | image::ImageFormat::WebP)) => {
            let gf = if f == image::ImageFormat::Gif { ImageFormat::Gif } else { ImageFormat::Webp };
            let img = gpui::Image::from_bytes(gf, bytes.to_vec()).to_image_data(svg)?;
            let s = img.size(0);
            if img.frame_count() > 1 && (s.width.0 as u32) <= MAX_SIDE && (s.height.0 as u32) <= MAX_SIDE {
                return Ok(Decoded::new(img, 1.0));
            }
            decode_raster(bytes, f)
        }
        Some(f) => decode_raster(bytes, f),
        None if looks_svg => Ok(Decoded::new(svg.render_single_frame(bytes, 1.0)?, SVG_SCALE)),
        None => anyhow::bail!("unknown image format"),
    }
}

fn decode_raster(bytes: &[u8], format: image::ImageFormat) -> anyhow::Result<Decoded> {
    use image::ImageDecoder as _;
    let mut decoder = image::ImageReader::with_format(std::io::Cursor::new(bytes), format).into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut img = image::DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    if img.width() > MAX_SIDE || img.height() > MAX_SIDE {
        img = img.resize(MAX_SIDE, MAX_SIDE, image::imageops::FilterType::Triangle);
    }
    let mut data = img.into_rgba8();
    for px in data.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    Ok(Decoded::new(Arc::new(RenderImage::new(vec![image::Frame::new(data)])), 1.0))
}

/// The display size of an image of `w`×`h` px that fits `max_w`×`max_h`
/// (CSS `max-width`/`max-height` with `object-fit: contain`).
pub fn fit(w: f32, h: f32, max_w: f32, max_h: f32) -> (f32, f32) {
    if w <= 0.0 || h <= 0.0 {
        return (0.0, 0.0);
    }
    let k = (max_w / w).min(max_h / h).min(1.0);
    (w * k, h * k)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_keeps_aspect() {
        assert_eq!(fit(100., 50., 400., 360.), (100., 50.));
        assert_eq!(fit(1000., 500., 400., 360.), (400., 200.));
        assert_eq!(fit(500., 1000., 400., 360.), (180., 360.));
        assert_eq!(fit(0., 10., 1., 1.), (0., 0.));
    }

    fn svg_renderer() -> SvgRenderer {
        SvgRenderer::new(Arc::new(ui::assets::Assets))
    }

    #[test]
    fn decodes_png_svg_and_scales_big_images() {
        let png = crate::workspace::demo_png(48, 32);
        let d = decode(&png, None, svg_renderer()).unwrap();
        assert_eq!((d.w, d.h), (48., 32.));
        // BGRA, gpui's layout.
        assert_eq!(d.img.as_bytes(0).unwrap().len(), 48 * 32 * 4);
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="red"/></svg>"#;
        let d = decode(svg, None, svg_renderer()).unwrap();
        assert_eq!((d.w, d.h), (20., 10.));
        let big = crate::workspace::demo_png(MAX_SIDE + 904, 100);
        let d = decode(&big, None, svg_renderer()).unwrap();
        assert_eq!(d.w as u32, MAX_SIDE);
        assert!(decode(b"not an image", None, svg_renderer()).is_err());
    }

    #[test]
    fn evicts_least_recently_drawn_until_under_budget() {
        let s = Duration::from_secs;
        let ready = [(1, 100, s(10)), (2, 100, s(60)), (3, 100, s(1)), (4, 100, s(30))];
        // Oldest first; the one drawn a second ago stays even over budget.
        assert_eq!(victims(&ready, 400, 150), [2, 4, 1]);
        assert_eq!(victims(&ready, 400, 250), [2, 4]);
        assert_eq!(victims(&ready, 400, 400), Vec::<u64>::new());
        assert_eq!(victims(&ready, 400, 0), [2, 4, 1]);
    }

    #[test]
    fn keys_are_stable_per_source() {
        let o = ImageSrcOptions { root: Some("/p"), cwd: Some("/p"), extra_roots: &[] };
        assert_eq!(ImageRef::new("a.png", "x", "", &o).key, ImageRef::new("./a.png", "y", "t", &o).key);
        assert_ne!(ImageRef::new("a.png", "", "", &o).key, ImageRef::new("b.png", "", "", &o).key);
        assert_eq!(ImageRef::data("image/png", "AAAA", "").src, ImageSrc::Data { url: "data:image/png;base64,AAAA".into() });
    }
}
