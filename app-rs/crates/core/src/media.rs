//! Images in the chat (MEDIA-001…MEDIA-005): where a markdown image's src
//! points, the placeholder text when it can't show, images returned by tools,
//! `data:` URIs, the lightbox's paging, and the fence/text-key helpers of the
//! same TypeScript module. Port of `src/renderer/src/acp/chat-media.ts` plus
//! the inline logic of `ChatImage` in `ChatMedia.tsx` (transcribed for the
//! TS side in `tests/unit/chat-image.mjs`); checked against
//! `docs/rewrite/fixtures/chat-media.json`.

use crate::text::starts_with_ignore_ascii_case;
use serde::Serialize;
use serde_json::Value;

/// Where an image comes from (`classifyImageSrc`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ImageSrc {
    /// A `data:image/…` URI, shown as is.
    Data { url: String },
    /// An https URL, loaded from the web.
    Remote { url: String },
    /// A file on the project host (absolute, posix), read through the
    /// provider of `root`: the most specific allowed folder it lies under.
    File { abs: String, root: String },
    /// Not shown: `reason` says why, for the placeholder.
    Blocked { reason: String },
}

/// The folders a session's images may come from.
#[derive(Clone, Debug, Default)]
pub struct ImageSrcOptions<'a> {
    /// Project root on its host; files must lie under it.
    pub root: Option<&'a str>,
    /// Session cwd; relative paths resolve against it (else against the root).
    pub cwd: Option<&'a str>,
    /// More folders on the same host (an agent session's home and allowed folders).
    pub extra_roots: &'a [String],
}

/// `r.replace(/\/+$/, '') || '/'`
pub fn trim_root(r: &str) -> String {
    let t = r.trim_end_matches('/');
    if t.is_empty() {
        "/".into()
    } else {
        t.into()
    }
}

fn under(abs: &str, root: &str) -> bool {
    if root == "/" {
        abs.starts_with('/')
    } else {
        abs == root || abs.strip_prefix(root).is_some_and(|r| r.starts_with('/'))
    }
}

/// Collapse "." and ".." segments of a posix path, keeping it absolute.
pub fn normalize_posix(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            s => out.push(s),
        }
    }
    format!("/{}", out.join("/"))
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Percent-decode to bytes; `None` on a malformed escape.
fn percent_bytes(s: &str) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let (h, l) = (b.get(i + 1).copied().and_then(hex)?, b.get(i + 2).copied().and_then(hex)?);
            out.push(h << 4 | l);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    Some(out)
}

/// `decodeURIComponent`, keeping the text as written when it throws
/// (a stray "%" or an escape that isn't UTF-8).
pub fn decode_uri_component(s: &str) -> String {
    percent_bytes(s).and_then(|b| String::from_utf8(b).ok()).unwrap_or_else(|| s.to_string())
}

/// `^([a-z][a-z0-9+.-]*):` (case-insensitive) → the scheme, lower-cased.
fn scheme_of(s: &str) -> Option<String> {
    let mut chars = s.char_indices();
    let (_, first) = chars.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    for (i, c) in chars {
        if c == ':' {
            return Some(s[..i].to_ascii_lowercase());
        }
        if !(c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-')) {
            return None;
        }
    }
    None
}

/// `^data:image\/[a-z0-9.+-]+(;[a-z0-9.+=-]+)*,` (case-insensitive).
fn is_data_image(s: &str) -> bool {
    let Some(head) = s.get(..11).filter(|h| h.eq_ignore_ascii_case("data:image/")) else { return false };
    let rest = &s[head.len()..];
    let Some(comma) = rest.find(',') else { return false };
    let mut parts = rest[..comma].split(';');
    let sub = parts.next().unwrap_or("");
    let ok =
        |p: &str, extra: &[char]| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || ".+-".contains(c) || extra.contains(&c));
    ok(sub, &[]) && parts.all(|p| ok(p, &['=']))
}

/// `s.replace(/[?#].*$/, '')`: `.` doesn't cross a newline, so the cut is at
/// the first `?`/`#` with no newline after it.
fn strip_query(s: &str) -> &str {
    for (i, c) in s.char_indices() {
        if (c == '?' || c == '#') && !s[i..].contains('\n') {
            return &s[..i];
        }
    }
    s
}

fn blocked(reason: &str) -> ImageSrc {
    ImageSrc::Blocked { reason: reason.to_string() }
}

/// Classifies a markdown image src. Files resolve the way chat file links do:
/// absolute, or relative to the session cwd, and only when they lie under the
/// project root (or an extra root); the most specific root wins.
pub fn classify_image_src(src: Option<&str>, opts: &ImageSrcOptions<'_>) -> ImageSrc {
    let s = src.unwrap_or("").trim();
    if s.is_empty() {
        return blocked("No image source");
    }
    if s.starts_with("//") {
        return blocked("Only https images can load");
    }
    let path = match scheme_of(s).as_deref() {
        Some("data") => return if is_data_image(s) { ImageSrc::Data { url: s.into() } } else { blocked("Not an image") },
        Some("https") => return ImageSrc::Remote { url: s.into() },
        Some("http") => return blocked("Only https images can load"),
        Some("file") => {
            // file:///abs/path (an empty or "localhost" host only).
            // Byte compare first: "file:/ä…" has no char boundary at 7.
            let rest = if starts_with_ignore_ascii_case(s, "file://") { Some(&s[7..]) } else { None };
            let p = rest.and_then(|r| {
                if r.starts_with('/') {
                    Some(r)
                } else {
                    r.get(..9).filter(|h| h.eq_ignore_ascii_case("localhost")).map(|_| &r[9..]).filter(|r| r.starts_with('/'))
                }
            });
            let Some(p) = p else { return blocked("Unsupported file URL") };
            let end = p.find(['?', '#']).unwrap_or(p.len());
            decode_uri_component(&p[..end])
        }
        Some(other) => return blocked(&format!("Unsupported image source ({other}:)")),
        None => decode_uri_component(strip_query(s)),
    };
    if path.starts_with('~') {
        return blocked("Home-relative paths are not supported");
    }
    let Some(root) = opts.root.filter(|r| !r.is_empty()).map(trim_root) else { return blocked("No project folder is open") };
    let base = opts.cwd.filter(|c| !c.is_empty()).unwrap_or(&root);
    let abs = normalize_posix(&if path.starts_with('/') { path } else { format!("{base}/{path}") });
    let mut best: Option<String> = None;
    for r in std::iter::once(root.clone()).chain(opts.extra_roots.iter().filter(|r| !r.is_empty()).map(|r| trim_root(r))) {
        if abs != r && under(&abs, &r) && best.as_ref().is_none_or(|m| r.len() > m.len()) {
            best = Some(r);
        }
    }
    match best {
        Some(root) => ImageSrc::File { abs, root },
        None => blocked("Outside the project folder"),
    }
}

/// MEDIA-003: the extra folders an agent's session reads images from — the
/// agent's home and allowed folders, minus those already under the
/// workspace root (`agentRootCovered` in AcpThread.tsx).
pub fn agent_roots<'a>(home: &'a str, allowed: &'a [String], ws_root: Option<&str>) -> Vec<String> {
    let covered = |root: &str| {
        let Some(w) = ws_root else { return false };
        let (r, w) = (trim_root(root), trim_root(w));
        r == w || w == "/" || r.strip_prefix(&w).is_some_and(|x| x.starts_with('/'))
    };
    std::iter::once(home).chain(allowed.iter().map(String::as_str)).filter(|r| !r.is_empty() && !covered(r)).map(str::to_string).collect()
}

/// How far loading a classified image got.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Load {
    /// Not loaded yet, or loading (the image's box shows).
    Pending,
    Loaded,
    /// Failed; `Some(reason)` when the source said why (a file read's
    /// "404 ENOENT: …"; the protocol's answer in Electron).
    Failed(Option<String>),
}

/// The placeholder shown instead of an image (MEDIA-002).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Placeholder {
    /// The alt text, on its own line.
    pub alt: Option<String>,
    /// "<why>: <src>" (no src for data URIs).
    pub text: String,
    /// Tooltip: the source as shown.
    pub tooltip: Option<String>,
}

/// What `ChatImage` shows for one image.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageView {
    /// The source as named to the user: the resolved path for files, nothing
    /// for data URIs (long and meaningless), else the src as written.
    pub shown_src: String,
    /// alt, else title, else the shown source, else "Image" (lightbox bar).
    pub caption: String,
    /// `Some` when the image can't show.
    pub placeholder: Option<Placeholder>,
}

/// `ChatImage`: what to show for `src` once classified. `has_provider`: a
/// file's root can be read (Electron: a workspace is open for it); `load`:
/// how loading went.
pub fn image_view(
    src: Option<&str>,
    alt: Option<&str>,
    title: Option<&str>,
    resolved: &ImageSrc,
    has_provider: bool,
    load: &Load,
) -> ImageView {
    let shown_src = match resolved {
        ImageSrc::Data { .. } => String::new(),
        ImageSrc::File { abs, .. } => abs.clone(),
        _ => src.unwrap_or("").to_string(),
    };
    let alt = alt.filter(|a| !a.is_empty());
    let caption = alt.or(title.filter(|t| !t.is_empty())).unwrap_or(if shown_src.is_empty() { "Image" } else { &shown_src }).to_string();
    let has_url = match resolved {
        ImageSrc::Blocked { .. } => false,
        ImageSrc::File { .. } => has_provider,
        _ => true,
    };
    let why = match (resolved, load) {
        (ImageSrc::Blocked { reason }, _) => Some(reason.clone()),
        _ if !has_url => Some("No project folder is open".to_string()),
        (_, Load::Failed(Some(r))) => Some(format!("Couldn't load the image ({r})")),
        (_, Load::Failed(None)) => Some("Couldn't load the image".to_string()),
        _ => None,
    };
    let placeholder = why.map(|why| Placeholder {
        alt: alt.map(str::to_string),
        text: if shown_src.is_empty() { why } else { format!("{why}: {shown_src}") },
        tooltip: (!shown_src.is_empty()).then(|| shown_src.clone()),
    });
    ImageView { shown_src, caption, placeholder }
}

/// Images a tool returned (e.g. a screenshot), as `data:` URIs in content
/// order: `{type:'content', content:{type:'image', data, mimeType}}` or a
/// bare image block; non-image MIME types and empty data are skipped.
pub fn tool_image_urls(content: &[Value]) -> Vec<String> {
    let mut out = Vec::new();
    for c in content {
        let block = if c.get("type").and_then(Value::as_str) == Some("content") { c.get("content") } else { Some(c) };
        let Some(block) = block.filter(|b| b.get("type").and_then(Value::as_str) == Some("image")) else { continue };
        let (Some(data), Some(mime)) = (block.get("data").and_then(Value::as_str), block.get("mimeType").and_then(Value::as_str)) else {
            continue;
        };
        let sub = mime.get(..6).filter(|h| h.eq_ignore_ascii_case("image/")).map(|_| &mime[6..]);
        let mime_ok = sub.is_some_and(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || ".+-".contains(c)));
        if data.is_empty() || !mime_ok {
            continue;
        }
        out.push(format!("data:{mime};base64,{data}"));
    }
    out
}

/// A `data:` URI's MIME type and bytes (base64 or percent-encoded payload).
pub fn decode_data_url(url: &str) -> Option<(String, Vec<u8>)> {
    let rest = url.get(..5).filter(|h| h.eq_ignore_ascii_case("data:")).map(|_| &url[5..])?;
    let comma = rest.find(',')?;
    let (meta, payload) = (&rest[..comma], &rest[comma + 1..]);
    let mut parts = meta.split(';');
    let mime = parts.next().unwrap_or("").to_ascii_lowercase();
    let b64 = parts.any(|p| p.eq_ignore_ascii_case("base64"));
    let bytes = if b64 { base64_decode(&decode_uri_component(payload))? } else { percent_bytes(payload)? };
    Some((mime, bytes))
}

/// Standard or URL-safe base64; whitespace ignored, padding optional.
pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            c if c.is_ascii_whitespace() => continue,
            _ => return None,
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// The lightbox's next index: ←/→ wrap around (MEDIA-005).
pub fn lightbox_step(index: usize, count: usize, forward: bool) -> usize {
    if count == 0 {
        return 0;
    }
    let i = index.min(count - 1);
    if forward {
        (i + 1) % count
    } else {
        (i + count - 1) % count
    }
}

/// One image of the session's gallery (`GalleryImage`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GalleryImage {
    pub src: ImageSrc,
    pub caption: String,
    /// The file path, for file-backed images ("Open file" / "Reveal", MEDIA-006).
    pub path: Option<String>,
}

/// The lightbox bar's text: "i / n" (only with more than one image), the
/// caption, and the path when it differs from the caption.
pub fn lightbox_bar(images: &[GalleryImage], index: usize) -> Option<(Option<String>, String, Option<String>)> {
    let cur = images.get(index.min(images.len().checked_sub(1)?))?;
    let count = (images.len() > 1).then(|| format!("{} / {}", index + 1, images.len()));
    let path = cur.path.clone().filter(|p| *p != cur.caption);
    Some((count, cur.caption.clone(), path))
}

// ── the rest of chat-media.ts ───────────────────────────────────────────────

fn unquote(line: &str) -> &str {
    // /^(?:\s*>)+ ?/
    let mut rest = line;
    let mut matched = false;
    loop {
        let t = rest.trim_start();
        match t.strip_prefix('>') {
            Some(r) => {
                rest = r;
                matched = true;
            }
            None => break,
        }
    }
    if matched {
        rest.strip_prefix(' ').unwrap_or(rest)
    } else {
        line
    }
}

fn fence_run(s: &str) -> Option<(char, usize)> {
    let c = s.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let n = s.chars().take_while(|x| *x == c).count();
    (n >= 3).then_some((c, n))
}

/// Whether one fenced code block's source has its closing fence yet.
pub fn is_fence_closed(block: &str) -> bool {
    let lines: Vec<&str> = block.trim_end().split('\n').map(unquote).collect();
    if lines.len() < 2 {
        return false;
    }
    let first = lines[0];
    let indent = first.len() - first.trim_start_matches(' ').len();
    let Some((oc, on)) = (indent <= 3).then(|| fence_run(&first[indent..])).flatten() else { return false };
    let last = lines[lines.len() - 1].trim();
    match fence_run(last) {
        Some((cc, cn)) => cn == last.chars().count() && cc == oc && cn >= on,
        None => false,
    }
}

/// A short, stable key for a text (FNV-1a over UTF-16 code units + length).
pub fn text_key(text: &str) -> String {
    let mut h: u32 = 0x811c9dc5;
    let mut n = 0usize;
    for u in text.encode_utf16() {
        h ^= u as u32;
        h = h.wrapping_mul(0x01000193);
        n += 1;
    }
    format!("{h:08x}{n:x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_urls_decode() {
        let (m, b) = decode_data_url("data:image/png;base64,aGVsbG8=").unwrap();
        assert_eq!((m.as_str(), b.as_slice()), ("image/png", b"hello".as_slice()));
        let (m, b) = decode_data_url("data:image/svg+xml,%3Csvg%3E").unwrap();
        assert_eq!((m.as_str(), b.as_slice()), ("image/svg+xml", b"<svg>".as_slice()));
        assert_eq!(base64_decode("aGVs\nbG8").unwrap(), b"hello");
        assert!(base64_decode("a*b").is_none());
        assert!(decode_data_url("nope").is_none());
    }

    #[test]
    fn lightbox_wraps() {
        assert_eq!(lightbox_step(2, 3, true), 0);
        assert_eq!(lightbox_step(0, 3, false), 2);
        assert_eq!(lightbox_step(0, 1, true), 0);
        let img = |c: &str, p: Option<&str>| GalleryImage {
            src: ImageSrc::Remote { url: "https://x".into() },
            caption: c.into(),
            path: p.map(str::to_string),
        };
        assert_eq!(lightbox_bar(&[img("a", None)], 0), Some((None, "a".into(), None)));
        let two = [img("a", Some("/p/a.png")), img("/p/b.png", Some("/p/b.png"))];
        assert_eq!(lightbox_bar(&two, 0), Some((Some("1 / 2".into()), "a".into(), Some("/p/a.png".into()))));
        assert_eq!(lightbox_bar(&two, 1), Some((Some("2 / 2".into()), "/p/b.png".into(), None)));
        assert_eq!(lightbox_bar(&[], 0), None);
    }

    #[test]
    fn agent_roots_skip_covered_folders() {
        let allowed = vec!["/home/u/proj/sub".to_string(), "/srv/shared/".to_string(), String::new()];
        assert_eq!(
            agent_roots("/home/u/.agent-studio/agents/x", &allowed, Some("/home/u/proj")),
            ["/home/u/.agent-studio/agents/x", "/srv/shared/"]
        );
        // A task's cwd is a worktree under the agent's home: home is covered by nothing, but the root is under it.
        assert_eq!(agent_roots("/a/home", &[], Some("/a/home/work/t1")), ["/a/home"]);
        assert_eq!(agent_roots("/a/home", &[], Some("/a/home/")), Vec::<String>::new());
        assert_eq!(agent_roots("/a/home", &[], Some("/")), Vec::<String>::new());
        assert_eq!(agent_roots("/a/home", &[], None), ["/a/home"]);
    }

    #[test]
    fn decode_keeps_malformed() {
        assert_eq!(decode_uri_component("a%20b"), "a b");
        assert_eq!(decode_uri_component("100%"), "100%");
        assert_eq!(decode_uri_component("%ff"), "%ff");
    }
}
