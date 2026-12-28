//! Colours (THEME-001…003). The palette is resolved from the current VS Code
//! theme (`studio_core::theme`: Light Modern / Dark Modern, the colours the
//! Electron app puts in its `--vscode-*` variables) and swapped at runtime by
//! [`set_theme`]; views read it through the accessors below (`rgb(BG())`) on
//! every frame, so a theme change is one window refresh.
//!
//! Each accessor names the VS Code colour it stands for. Colours Electron
//! takes from unregistered `--vscode-charts-*` variables fall back to the
//! same literal in both themes there, and are constants here too (`LANE_*`).

#![allow(non_snake_case)]

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::RwLock;
use studio_core::theme::{builtin, Resolved, ThemeManifest};

/// The UI's colours for one theme (0xRRGGBB unless noted).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub dark: bool,
    /// `editor.background` — the chat, dialogs' bodies.
    pub bg: u32,
    /// `sideBar.background` — roster, title bar, status bar, code blocks.
    pub panel: u32,
    /// `input.background` (or `list.activeSelectionBackground` where that
    /// equals the editor's) — chips, inline code, pressed buttons.
    pub surface: u32,
    /// `list.hoverBackground`.
    pub hover: u32,
    /// `input.border`.
    pub border: u32,
    /// `foreground`.
    pub text: u32,
    /// `descriptionForeground` (where a theme sets it to `foreground`, as
    /// Light Modern does, 75 % of it over the editor, to keep a hierarchy).
    pub dim: u32,
    /// `disabledForeground` over the editor.
    pub faint: u32,
    /// `textLink.foreground`.
    pub accent: u32,
    /// `focusBorder`.
    pub focus: u32,
    /// `button.background` / `button.foreground`.
    pub button: u32,
    pub on_button: u32,
    /// `testing.iconPassed` / `charts.green` fallbacks (#388a34 / #89d185).
    pub green: u32,
    /// `errorForeground`.
    pub red: u32,
    /// `charts.orange` fallback.
    pub orange: u32,
    /// `editorWarning.foreground`.
    pub yellow: u32,
    /// `textPreformat.foreground`.
    pub code_fg: u32,
    /// `editor.selectionBackground` at 50 % (RGBA; painted over the text).
    pub selection: u32,
    /// `inputValidation.errorBackground` / `.warningBackground`.
    pub error_bg: u32,
    pub warn_bg: u32,
    /// `diffEditor.insertedTextBackground` / `.removedTextBackground` (RGBA).
    pub diff_add_bg: u32,
    pub diff_del_bg: u32,
    /// `widget.shadow` (RGBA).
    pub shadow: u32,
    /// Syntax colours from the theme's tokenColors (`toMonacoRules`).
    pub syn: Syntax,
}

/// Token colours (0xRRGGBB) and whether comments are italic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Syntax {
    pub comment: u32,
    pub comment_italic: bool,
    pub string: u32,
    pub number: u32,
    pub constant: u32,
    pub keyword: u32,
    pub operator: u32,
    pub function: u32,
    pub ty: u32,
    pub tag: u32,
    pub attribute: u32,
    pub variable: u32,
}

fn opaque_over(c: Option<studio_core::theme::Color>, bg: u32, fallback: u32) -> u32 {
    c.map(|c| c.over(bg)).unwrap_or(fallback)
}

fn rgba_of(c: Option<studio_core::theme::Color>, fallback: u32) -> u32 {
    c.map(|c| c.to_u32_rgba()).unwrap_or(fallback)
}

impl Palette {
    /// The palette of a resolved theme.
    pub fn from_resolved(r: &Resolved) -> Palette {
        let dark = r.scheme.is_dark();
        let bg = opaque_over(r.get("editor.background"), 0xffffff, if dark { 0x1f1f1f } else { 0xffffff });
        let get = |id: &str, fb: u32| opaque_over(r.get(id), bg, fb);
        let text = get("foreground", if dark { 0xcccccc } else { 0x3b3b3b });
        let input = get("input.background", bg);
        let surface = if input == bg { get("list.activeSelectionBackground", mix(text, bg, 0.1)) } else { input };
        let desc = get("descriptionForeground", text);
        let dim = if desc == text { mix(text, bg, 0.75) } else { desc };
        let tok = |name: &str, fb: u32| r.token(name).map(|(c, _)| c).unwrap_or(fb);
        let comment_italic = r.token("comment").and_then(|(_, s)| s).is_some_and(|s| s.contains("italic"));
        let accent = get("textLink.foreground", if dark { 0x4daafc } else { 0x005fb8 });
        let sel = r.get("editor.selectionBackground").map(|c| c.over(bg)).unwrap_or(if dark { 0x264f78 } else { 0xadd6ff });
        Palette {
            dark,
            bg,
            panel: get("sideBar.background", bg),
            surface,
            hover: get("list.hoverBackground", surface),
            border: get("input.border", if dark { 0x3c3c3c } else { 0xcecece }),
            text,
            dim,
            faint: get("disabledForeground", mix(text, bg, 0.5)),
            accent,
            focus: get("focusBorder", accent),
            button: get("button.background", accent),
            on_button: get("button.foreground", 0xffffff),
            green: if dark { 0x89d185 } else { 0x388a34 },
            red: get("errorForeground", 0xf85149),
            orange: 0xd18616,
            yellow: get("editorWarning.foreground", if dark { 0xcca700 } else { 0xbf8803 }),
            code_fg: get("textPreformat.foreground", text),
            selection: (sel << 8) | 0x80,
            error_bg: get("inputValidation.errorBackground", mix(0xf85149, bg, 0.2)),
            warn_bg: get("inputValidation.warningBackground", mix(0xcca700, bg, 0.2)),
            diff_add_bg: rgba_of(r.get("diffEditor.insertedTextBackground"), 0x9ccc2c33),
            diff_del_bg: rgba_of(r.get("diffEditor.removedTextBackground"), 0xff000033),
            shadow: rgba_of(r.get("widget.shadow"), 0x0000005c),
            syn: Syntax {
                comment: tok("comment", dim),
                comment_italic,
                string: tok("string", text),
                number: tok("number", text),
                constant: tok("constant", text),
                keyword: tok("keyword", text),
                operator: tok("operator", text),
                function: tok("function", text),
                ty: tok("type", text),
                tag: tok("tag", text),
                attribute: tok("attribute.name", text),
                variable: tok("variable", text),
            },
        }
    }

    pub fn of(m: &ThemeManifest) -> Palette {
        Palette::from_resolved(&Resolved::of(m, &builtin().registry))
    }
}

static CURRENT: RwLock<Option<(Palette, &'static str)>> = RwLock::new(None);

/// The current palette (Light Modern until [`set_theme`]).
pub fn palette() -> Palette {
    // Hot path (thousands of reads a frame): this thread's copy, refreshed
    // only when `set_theme` bumped the generation — no lock per colour.
    let gen = GEN.load(Ordering::Acquire);
    if let Some(p) = CACHE.with(|c| c.get().filter(|(g, _)| *g == gen).map(|(_, p)| p)) {
        return p;
    }
    if let Some((p, _)) = *CURRENT.read().unwrap_or_else(|e| e.into_inner()) {
        CACHE.with(|c| c.set(Some((gen, p))));
        return p;
    }
    let t = builtin().theme_for(None);
    let p = Palette::of(t);
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Some((p, leak_id(&t.id)));
    p
}

/// The id of the theme in use ("light-modern" / "dark-modern").
pub fn current_id() -> &'static str {
    palette();
    CURRENT.read().unwrap_or_else(|e| e.into_inner()).map(|(_, id)| id).unwrap_or("light-modern")
}

fn leak_id(id: &str) -> &'static str {
    match id {
        "light-modern" => "light-modern",
        "dark-modern" => "dark-modern",
        other => Box::leak(other.to_string().into_boxed_str()),
    }
}

/// Use `m`'s colours from the next frame on. True when they changed.
pub fn set_theme(m: &ThemeManifest) -> bool {
    let p = Palette::of(m);
    let mut cur = CURRENT.write().unwrap_or_else(|e| e.into_inner());
    let changed = cur.map(|(old, _)| old) != Some(p);
    *cur = Some((p, leak_id(&m.id)));
    GEN.fetch_add(1, Ordering::AcqRel);
    changed
}

static GEN: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static CACHE: Cell<Option<(u64, Palette)>> = const { Cell::new(None) };
}

pub fn BG() -> u32 {
    palette().bg
}
pub fn PANEL() -> u32 {
    palette().panel
}
pub fn SURFACE() -> u32 {
    palette().surface
}
pub fn HOVER() -> u32 {
    palette().hover
}
pub fn BORDER() -> u32 {
    palette().border
}
pub fn TEXT() -> u32 {
    palette().text
}
pub fn DIM() -> u32 {
    palette().dim
}
pub fn FAINT() -> u32 {
    palette().faint
}
/// Block quotes (no theme colour in the registry: the description colour).
pub fn QUOTE() -> u32 {
    palette().dim
}
pub fn ACCENT() -> u32 {
    palette().accent
}
pub fn FOCUS() -> u32 {
    palette().focus
}
pub fn BUTTON() -> u32 {
    palette().button
}
/// Text on the accent / button colour and on lane-coloured badges.
pub fn ON_ACCENT() -> u32 {
    palette().on_button
}
pub fn GREEN() -> u32 {
    palette().green
}
pub fn RED() -> u32 {
    palette().red
}
pub fn ORANGE() -> u32 {
    palette().orange
}
pub fn YELLOW() -> u32 {
    palette().yellow
}
pub fn CODE_FG() -> u32 {
    palette().code_fg
}
/// RGBA.
pub fn SELECTION() -> u32 {
    palette().selection
}
/// Error message boxes.
pub fn ERROR_BG() -> u32 {
    palette().error_bg
}
pub fn ERROR_BORDER() -> u32 {
    let p = palette();
    mix(p.red, p.bg, 0.45)
}
/// Warning / notice boxes.
pub fn WARN_BG() -> u32 {
    palette().warn_bg
}
/// The sign-in terminal pane (VS Code's terminal sits on the panel colour).
pub fn TERMINAL_BG() -> u32 {
    palette().panel
}
/// RGBA (widget.shadow).
pub fn SHADOW() -> u32 {
    palette().shadow
}
/// Diff rows (TOOL-004), RGBA tints.
pub fn DIFF_ADD_BG() -> u32 {
    palette().diff_add_bg
}
pub fn DIFF_DEL_BG() -> u32 {
    palette().diff_del_bg
}
/// Failed tool card tint (TOOL-002), RGBA.
pub fn FAILED_BG() -> u32 {
    (palette().red << 8) | 0x14
}
pub fn SYN() -> Syntax {
    palette().syn
}

// Lanes of the roster, the running strip and the pill dot (the Electron app's
// `--vscode-charts-*` fallbacks: RunningBar.css, SessionRoster.css — the same
// in both themes there).
pub const LANE_RUNNING: u32 = 0x3794ff;
pub const LANE_NEEDS: u32 = 0xd18616;
pub const LANE_DONE: u32 = 0x3fb950;
pub const LANE_SCHEDULED: u32 = 0xb180d7;

/// CSS `color-mix(in srgb, a t, b)`: `t` of `a` over `b`.
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| -> u32 {
        let (x, y) = (((a >> s) & 0xff) as f32, ((b >> s) & 0xff) as f32);
        ((x * t + y * (1.0 - t)).round() as u32).min(255)
    };
    (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_palettes_from_the_vs_code_themes() {
        let t = builtin();
        let light = Palette::of(t.theme_for(Some("light-modern")));
        let dark = Palette::of(t.theme_for(Some("dark-modern")));
        assert!(!light.dark && dark.dark);
        assert_eq!((light.bg, light.panel, light.text, light.accent), (0xffffff, 0xf8f8f8, 0x3b3b3b, 0x005fb8));
        assert_eq!((dark.bg, dark.panel, dark.text, dark.accent), (0x1f1f1f, 0x181818, 0xcccccc, 0x4daafc));
        // Light Modern's description colour equals its foreground: dimmed here.
        assert_ne!(light.dim, light.text);
        assert_eq!(dark.dim, 0x9d9d9d);
        assert_ne!(light.surface, light.bg);
        assert_eq!(light.syn.keyword, 0xaf00db);
        assert_eq!(dark.syn.comment, 0x6a9955);
        assert_eq!(light.selection & 0xff, 0x80);
    }
}
