//! Colour themes (THEME-001…003; PLAN §2.5): a port of the Electron app's
//! `theme/resolve.ts` + `theme/tokens.ts` + the stored-id fallback of
//! `theme/index.ts`, and of the parts of VS Code's `color.js` /
//! `colorUtils.js` they run on (shipped inside monaco-editor). Checked against
//! `docs/rewrite/fixtures/theme.json`.
//!
//! The colour registry (every VS Code colour id with its per-scheme default,
//! which may derive from other colours) and the two built-in themes are
//! embedded from `data/themes.json`, generated from the TS by
//! `npm run fixtures` — so the Rust app resolves exactly the colours Electron
//! puts in its `--vscode-*` variables.

use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// `studio.colorTheme`'s default (THEME-002).
pub const DEFAULT_ID: &str = "light-modern";
/// The Rust app's extra choice: follow the OS appearance (Light Modern in
/// light mode, Dark Modern in dark mode). Not an Electron theme id.
pub const SYSTEM_ID: &str = "system";

// ── color.js ────────────────────────────────────────────────────────────────

/// JS `Math.round` (ties toward +∞).
fn js_round(v: f64) -> f64 {
    let f = v.floor();
    if v - f >= 0.5 {
        f + 1.0
    } else {
        f
    }
}

/// `roundFloat(number, decimalPoints)`.
fn round_float(v: f64, places: i32) -> f64 {
    let d = 10f64.powi(places);
    js_round(v * d) / d
}

/// JS `x | 0` for the small values here (NaN → 0).
fn trunc(v: f64) -> f64 {
    if v.is_nan() {
        0.0
    } else {
        v.trunc()
    }
}

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    // `Math.min(hi, Math.max(lo, v))` (NaN stays NaN, as in JS).
    v.clamp(lo, hi)
}

/// `RGBA`: channels 0…255 (truncated), alpha rounded to 3 places.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: f64,
}

impl Rgba {
    pub fn new(r: f64, g: f64, b: f64, a: f64) -> Rgba {
        let ch = |x: f64| trunc(clamp(x, 0.0, 255.0)) as u8;
        Rgba { r: ch(r), g: ch(g), b: ch(b), a: round_float(clamp(a, 0.0, 1.0), 3) }
    }
}

/// `HSLA`: hue 0…360 (integer), the rest rounded to 3 places.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hsla {
    pub h: f64,
    pub s: f64,
    pub l: f64,
    pub a: f64,
}

impl Hsla {
    pub fn new(h: f64, s: f64, l: f64, a: f64) -> Hsla {
        let r3 = |x: f64| round_float(clamp(x, 0.0, 1.0), 3);
        Hsla { h: trunc(clamp(h, 0.0, 360.0)), s: r3(s), l: r3(l), a: r3(a) }
    }

    fn from_rgba(c: Rgba) -> Hsla {
        let (r, g, b) = (c.r as f64 / 255.0, c.g as f64 / 255.0, c.b as f64 / 255.0);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let (mut h, mut s) = (0.0, 0.0);
        let l = (min + max) / 2.0;
        let chroma = max - min;
        if chroma > 0.0 {
            s = (if l <= 0.5 { chroma / (2.0 * l) } else { chroma / (2.0 - 2.0 * l) }).min(1.0);
            h = if max == r {
                (g - b) / chroma + if g < b { 6.0 } else { 0.0 }
            } else if max == g {
                (b - r) / chroma + 2.0
            } else {
                (r - g) / chroma + 4.0
            };
            h = js_round(h * 60.0);
        }
        Hsla::new(h, s, l, c.a)
    }

    fn hue2rgb(p: f64, q: f64, mut t: f64) -> f64 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            return p + (q - p) * 6.0 * t;
        }
        if t < 1.0 / 2.0 {
            return q;
        }
        if t < 2.0 / 3.0 {
            return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
        }
        p
    }

    fn to_rgba(self) -> Rgba {
        let h = self.h / 360.0;
        let (s, l, a) = (self.s, self.l, self.a);
        let (r, g, b) = if s == 0.0 {
            (l, l, l)
        } else {
            let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
            let p = 2.0 * l - q;
            (Hsla::hue2rgb(p, q, h + 1.0 / 3.0), Hsla::hue2rgb(p, q, h), Hsla::hue2rgb(p, q, h - 1.0 / 3.0))
        };
        Rgba::new(js_round(r * 255.0), js_round(g * 255.0), js_round(b * 255.0), a)
    }
}

/// VS Code's `Color`. A colour made from HSLA keeps it (as `_hsla`), so a
/// lighten of a lighten works on the exact HSL values, as in JS.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub rgba: Rgba,
    hsla: Option<Hsla>,
}

impl Color {
    pub const RED: Color = Color { rgba: Rgba { r: 255, g: 0, b: 0, a: 1.0 }, hsla: None };
    pub const TRANSPARENT: Color = Color { rgba: Rgba { r: 0, g: 0, b: 0, a: 0.0 }, hsla: None };

    pub fn from_rgba(rgba: Rgba) -> Color {
        Color { rgba, hsla: None }
    }

    pub fn from_hsla(h: Hsla) -> Color {
        Color { rgba: h.to_rgba(), hsla: Some(h) }
    }

    /// `Color.Format.CSS.parseHex` (None when invalid).
    pub fn parse_hex(hex: &str) -> Option<Color> {
        let b = hex.as_bytes();
        if b.first() != Some(&b'#') {
            return None;
        }
        // `_parseHexDigit`: anything else counts as 0.
        let d = |i: usize| (b[i] as char).to_digit(16).unwrap_or(0) as f64;
        let c = match b.len() {
            7 => Rgba::new(16.0 * d(1) + d(2), 16.0 * d(3) + d(4), 16.0 * d(5) + d(6), 1.0),
            9 => Rgba::new(16.0 * d(1) + d(2), 16.0 * d(3) + d(4), 16.0 * d(5) + d(6), (16.0 * d(7) + d(8)) / 255.0),
            4 => Rgba::new(17.0 * d(1), 17.0 * d(2), 17.0 * d(3), 1.0),
            5 => Rgba::new(17.0 * d(1), 17.0 * d(2), 17.0 * d(3), 17.0 * d(4) / 255.0),
            _ => return None,
        };
        Some(Color::from_rgba(c))
    }

    /// `Color.fromHex`: red when invalid.
    pub fn from_hex(hex: &str) -> Color {
        Color::parse_hex(hex).unwrap_or(Color::RED)
    }

    pub fn hsla(&self) -> Hsla {
        self.hsla.unwrap_or_else(|| Hsla::from_rgba(self.rgba))
    }

    pub fn is_opaque(&self) -> bool {
        self.rgba.a == 1.0
    }

    pub fn relative_luminance(&self) -> f64 {
        let ch = |c: u8| {
            let c = c as f64 / 255.0;
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        round_float(0.2126 * ch(self.rgba.r) + 0.7152 * ch(self.rgba.g) + 0.0722 * ch(self.rgba.b), 4)
    }

    pub fn is_lighter_than(&self, o: &Color) -> bool {
        self.relative_luminance() > o.relative_luminance()
    }

    pub fn is_darker_than(&self, o: &Color) -> bool {
        self.relative_luminance() < o.relative_luminance()
    }

    pub fn lighten(&self, f: f64) -> Color {
        let h = self.hsla();
        Color::from_hsla(Hsla::new(h.h, h.s, h.l + h.l * f, h.a))
    }

    pub fn darken(&self, f: f64) -> Color {
        let h = self.hsla();
        Color::from_hsla(Hsla::new(h.h, h.s, h.l - h.l * f, h.a))
    }

    pub fn transparent(&self, f: f64) -> Color {
        let c = self.rgba;
        Color::from_rgba(Rgba::new(c.r as f64, c.g as f64, c.b as f64, c.a * f))
    }

    pub fn mix(&self, o: &Color, factor: f64) -> Color {
        let n = factor.clamp(0.0, 1.0);
        let (a, b) = (self.rgba, o.rgba);
        let m = |x: f64, y: f64| x + (y - x) * n;
        Color::from_rgba(Rgba::new(m(a.r as f64, b.r as f64), m(a.g as f64, b.g as f64), m(a.b as f64, b.b as f64), m(a.a, b.a)))
    }

    pub fn make_opaque(&self, bg: &Color) -> Color {
        if self.is_opaque() || bg.rgba.a != 1.0 {
            return *self;
        }
        let (c, o) = (self.rgba, bg.rgba);
        let ch = |o: u8, x: u8| o as f64 - c.a * (o as f64 - x as f64);
        Color::from_rgba(Rgba::new(ch(o.r, c.r), ch(o.g, c.g), ch(o.b, c.b), 1.0))
    }

    /// `Color.getLighterColor`.
    pub fn lighter_color(of: &Color, relative: &Color, factor: f64) -> Color {
        if of.is_lighter_than(relative) {
            return *of;
        }
        let f = if factor == 0.0 || factor.is_nan() { 0.5 } else { factor };
        let (l1, l2) = (of.relative_luminance(), relative.relative_luminance());
        of.lighten(f * (l2 - l1) / l2)
    }

    /// `Color.getDarkerColor`.
    pub fn darker_color(of: &Color, relative: &Color, factor: f64) -> Color {
        if of.is_darker_than(relative) {
            return *of;
        }
        let f = if factor == 0.0 || factor.is_nan() { 0.5 } else { factor };
        let (l1, l2) = (of.relative_luminance(), relative.relative_luminance());
        of.darken(f * (l1 - l2) / l1)
    }

    /// `formatHex`: "#rrggbb".
    pub fn hex(&self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.rgba.r, self.rgba.g, self.rgba.b)
    }

    /// `formatHexA(color, true)`: "#rrggbb" when opaque, else "#rrggbbaa".
    pub fn hex_a(&self) -> String {
        if self.is_opaque() {
            self.hex()
        } else {
            format!("{}{:02x}", self.hex(), js_round(self.rgba.a * 255.0) as u8)
        }
    }

    /// `toString()` (`Color.Format.CSS.format`): "#rrggbb" when opaque, else
    /// "rgba(r, g, b, a)" with `+a.toFixed(2)`.
    pub fn css(&self) -> String {
        if self.is_opaque() {
            return self.hex();
        }
        let c = self.rgba;
        format!("rgba({}, {}, {}, {})", c.r, c.g, c.b, js_fixed2(c.a))
    }

    /// 0xRRGGBBAA (for the UI).
    pub fn to_u32_rgba(&self) -> u32 {
        let c = self.rgba;
        ((c.r as u32) << 24) | ((c.g as u32) << 16) | ((c.b as u32) << 8) | (js_round(c.a * 255.0) as u32).min(255)
    }

    /// 0xRRGGBB, the colour composited over `bg` when transparent.
    pub fn over(&self, bg: u32) -> u32 {
        let bg = Color::from_rgba(Rgba::new(((bg >> 16) & 0xff) as f64, ((bg >> 8) & 0xff) as f64, (bg & 0xff) as f64, 1.0));
        let c = self.make_opaque(&bg).rgba;
        ((c.r as u32) << 16) | ((c.g as u32) << 8) | c.b as u32
    }
}

/// `+x.toFixed(2)` as JS prints it (ties away from zero on the exact value).
fn js_fixed2(x: f64) -> String {
    let s = format!("{:.30}", x.abs());
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let digits: Vec<u32> = frac.chars().filter_map(|c| c.to_digit(10)).collect();
    let mut n: u64 =
        int.parse::<u64>().unwrap_or(0) * 100 + (digits.first().copied().unwrap_or(0) * 10 + digits.get(1).copied().unwrap_or(0)) as u64;
    if digits.get(2).copied().unwrap_or(0) >= 5 {
        n += 1;
    }
    let sign = if x < 0.0 && n > 0 { "-" } else { "" };
    let (i, f) = (n / 100, n % 100);
    if f == 0 {
        format!("{sign}{i}")
    } else if f % 10 == 0 {
        format!("{sign}{i}.{}", f / 10)
    } else {
        format!("{sign}{i}.{f:02}")
    }
}

// ── colorUtils.js: the registry and its colour values ───────────────────────

/// The four colour schemes a registry default is chosen by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Scheme {
    #[serde(rename = "light")]
    Light,
    #[serde(rename = "dark")]
    Dark,
    #[serde(rename = "hcDark")]
    HcDark,
    #[serde(rename = "hcLight")]
    HcLight,
}

impl Scheme {
    pub fn is_dark(self) -> bool {
        matches!(self, Scheme::Dark | Scheme::HcDark)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Scheme::Light => "light",
            Scheme::Dark => "dark",
            Scheme::HcDark => "hcDark",
            Scheme::HcLight => "hcLight",
        }
    }
}

/// A `ColorValue`: null, a literal, another colour's id, or a transform.
#[derive(Clone, Debug, PartialEq)]
pub enum ColorValue {
    None,
    Lit(Color),
    Ref(String),
    Op(Box<Transform>),
}

/// `ColorTransform` (`op` numbers as in colorUtils.js).
#[derive(Clone, Debug, PartialEq)]
pub enum Transform {
    Darken(ColorValue, f64),
    Lighten(ColorValue, f64),
    Transparent(ColorValue, f64),
    Opaque(ColorValue, ColorValue),
    OneOf(Vec<ColorValue>),
    LessProminent { value: ColorValue, background: ColorValue, factor: f64, transparency: f64 },
    IfDefinedThenElse { if_id: String, then: ColorValue, otherwise: ColorValue },
    Mix { color: ColorValue, with: ColorValue, ratio: f64 },
}

impl ColorValue {
    fn parse(v: &Value) -> ColorValue {
        match v {
            Value::String(s) if s.starts_with('#') => ColorValue::Lit(Color::from_hex(s)),
            Value::String(s) => ColorValue::Ref(s.clone()),
            Value::Object(o) if o.contains_key("rgba") => {
                let n = |i: usize| o["rgba"].get(i).and_then(Value::as_f64).unwrap_or(0.0);
                ColorValue::Lit(Color::from_rgba(Rgba::new(n(0), n(1), n(2), n(3))))
            }
            Value::Object(o) => {
                let val = |k: &str| o.get(k).map(ColorValue::parse).unwrap_or(ColorValue::None);
                let num = |k: &str| o.get(k).and_then(Value::as_f64).unwrap_or(0.0);
                let t = match o.get("op").and_then(Value::as_u64) {
                    Some(0) => Transform::Darken(val("value"), num("factor")),
                    Some(1) => Transform::Lighten(val("value"), num("factor")),
                    Some(2) => Transform::Transparent(val("value"), num("factor")),
                    Some(3) => Transform::Opaque(val("value"), val("background")),
                    Some(4) => Transform::OneOf(
                        o.get("values").and_then(Value::as_array).map(|a| a.iter().map(ColorValue::parse).collect()).unwrap_or_default(),
                    ),
                    Some(5) => Transform::LessProminent {
                        value: val("value"),
                        background: val("background"),
                        factor: num("factor"),
                        transparency: num("transparency"),
                    },
                    Some(6) => Transform::IfDefinedThenElse {
                        if_id: o.get("if").and_then(Value::as_str).unwrap_or_default().to_string(),
                        then: val("then"),
                        otherwise: val("else"),
                    },
                    Some(7) => Transform::Mix { color: val("color"), with: val("with"), ratio: num("ratio") },
                    _ => return ColorValue::None,
                };
                ColorValue::Op(Box::new(t))
            }
            _ => ColorValue::None,
        }
    }
}

/// A registered colour's defaults: per scheme, or one value for all.
#[derive(Clone, Debug, PartialEq)]
pub enum Defaults {
    PerScheme { light: ColorValue, dark: ColorValue, hc_dark: ColorValue, hc_light: ColorValue },
    All(ColorValue),
}

/// VS Code's colour registry (in registration order).
#[derive(Clone, Debug, Default)]
pub struct Registry {
    pub order: Vec<String>,
    by_id: HashMap<String, Defaults>,
}

impl Registry {
    pub fn from_json(v: &Value) -> Registry {
        let mut r = Registry::default();
        if let Some(o) = v.as_object() {
            for (id, d) in o {
                let p = |k: &str| d.get(k).map(ColorValue::parse).unwrap_or(ColorValue::None);
                let defaults = if d.get("all").is_some() {
                    Defaults::All(p("all"))
                } else {
                    Defaults::PerScheme { light: p("light"), dark: p("dark"), hc_dark: p("hcDark"), hc_light: p("hcLight") }
                };
                r.order.push(id.clone());
                r.by_id.insert(id.clone(), defaults);
            }
        }
        r
    }

    fn default_for(&self, id: &str, scheme: Scheme) -> Option<&ColorValue> {
        match self.by_id.get(id)? {
            Defaults::All(v) => Some(v),
            Defaults::PerScheme { light, dark, hc_dark, hc_light } => Some(match scheme {
                Scheme::Light => light,
                Scheme::Dark => dark,
                Scheme::HcDark => hc_dark,
                Scheme::HcLight => hc_light,
            }),
        }
    }
}

/// One `tokenColors` rule.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct TokenColorRule {
    #[serde(default)]
    pub scope: Option<Value>,
    #[serde(default)]
    pub settings: Option<TokenSettings>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenSettings {
    #[serde(default)]
    pub foreground: Option<String>,
    #[serde(default)]
    pub font_style: Option<String>,
}

/// A flattened VS Code theme (`ThemeManifest`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeManifest {
    pub id: String,
    pub label: String,
    #[serde(rename = "type")]
    pub scheme: Scheme,
    pub colors: serde_json::Map<String, Value>,
    #[serde(default)]
    pub token_colors: Vec<TokenColorRule>,
}

/// The registry + the built-in themes (`data/themes.json`).
pub struct Themes {
    pub registry: Registry,
    pub themes: Vec<ThemeManifest>,
}

/// The embedded registry and themes (parsed once).
pub fn builtin() -> &'static Themes {
    static T: OnceLock<Themes> = OnceLock::new();
    T.get_or_init(|| {
        let v: Value = serde_json::from_str(include_str!("../data/themes.json")).expect("data/themes.json");
        let registry = Registry::from_json(&v["registry"]);
        let themes = serde_json::from_value(v["themes"].clone()).expect("data/themes.json themes");
        Themes { registry, themes }
    })
}

/// `makeTheme(manifest).getColor` + `resolveColorValue`.
struct Resolver<'a> {
    manifest: &'a ThemeManifest,
    registry: &'a Registry,
}

impl Resolver<'_> {
    fn defines(&self, id: &str) -> bool {
        self.manifest.colors.get(id).is_some_and(Value::is_string)
    }

    fn get(&self, id: &str, depth: u32) -> Option<Color> {
        if let Some(Value::String(o)) = self.manifest.colors.get(id) {
            return Some(Color::from_hex(o));
        }
        if depth > 64 {
            return None;
        }
        let v = self.registry.default_for(id, self.manifest.scheme)?;
        self.value(v, depth + 1)
    }

    fn value(&self, v: &ColorValue, depth: u32) -> Option<Color> {
        match v {
            ColorValue::None => None,
            ColorValue::Lit(c) => Some(*c),
            ColorValue::Ref(id) => self.get(id, depth),
            ColorValue::Op(t) => self.transform(t, depth),
        }
    }

    fn transform(&self, t: &Transform, d: u32) -> Option<Color> {
        match t {
            Transform::Darken(v, f) => self.value(v, d).map(|c| c.darken(*f)),
            Transform::Lighten(v, f) => self.value(v, d).map(|c| c.lighten(*f)),
            Transform::Transparent(v, f) => self.value(v, d).map(|c| c.transparent(*f)),
            Transform::Mix { color, with, ratio } => {
                let a = self.value(color, d).unwrap_or(Color::TRANSPARENT);
                let b = self.value(with, d).unwrap_or(Color::TRANSPARENT);
                Some(a.mix(&b, *ratio))
            }
            Transform::Opaque(v, bg) => match self.value(bg, d) {
                None => self.value(v, d),
                Some(bg) => self.value(v, d).map(|c| c.make_opaque(&bg)),
            },
            Transform::OneOf(vs) => vs.iter().find_map(|v| self.value(v, d)),
            Transform::IfDefinedThenElse { if_id, then, otherwise } => self.value(if self.defines(if_id) { then } else { otherwise }, d),
            Transform::LessProminent { value, background, factor, transparency } => {
                let from = self.value(value, d)?;
                match self.value(background, d) {
                    None => Some(from.transparent(factor * transparency)),
                    Some(bg) => Some(if from.is_darker_than(&bg) {
                        Color::lighter_color(&from, &bg, *factor).transparent(*transparency)
                    } else {
                        Color::darker_color(&from, &bg, *factor).transparent(*transparency)
                    }),
                }
            }
        }
    }
}

/// `resolveThemeVariables` without the CSS names: every registered colour and
/// every colour the theme sets, resolved (ids without a value are left out),
/// in the registry's order then the theme's.
pub fn resolve(manifest: &ThemeManifest, registry: &Registry) -> Vec<(String, Color)> {
    let r = Resolver { manifest, registry };
    let mut seen = HashSet::new();
    let ids = registry.order.iter().chain(manifest.colors.keys()).filter(|id| seen.insert(id.as_str()));
    ids.filter_map(|id| r.get(id, 0).map(|c| (id.clone(), c))).collect()
}

/// The CSS variable name of a colour id (`--vscode-` + dots as dashes).
pub fn css_var_name(id: &str) -> String {
    format!("--vscode-{}", id.replace('.', "-"))
}

// ── tokens.ts ───────────────────────────────────────────────────────────────

/// `MONACO_TOKEN_SCOPES`, in order.
pub const MONACO_TOKEN_SCOPES: &[(&str, &[&str])] = &[
    ("comment", &["comment"]),
    ("string", &["string"]),
    ("string.regexp", &["string.regexp"]),
    ("regexp", &["string.regexp"]),
    ("keyword", &["keyword.control", "keyword"]),
    ("keyword.operator", &["keyword.operator"]),
    ("operator", &["keyword.operator"]),
    ("number", &["constant.numeric"]),
    ("constant", &["constant.language", "constant"]),
    ("type", &["entity.name.type", "support.type", "entity.name.class", "support.class"]),
    ("type.identifier", &["entity.name.type", "entity.name.class"]),
    ("function", &["entity.name.function", "support.function"]),
    ("identifier", &["variable"]),
    ("variable", &["variable"]),
    ("tag", &["entity.name.tag"]),
    ("attribute.name", &["entity.other.attribute-name"]),
    ("attribute.value", &["string"]),
    ("namespace", &["entity.name.namespace", "entity.name.type.module"]),
    ("delimiter", &["punctuation"]),
];

/// A `MonacoRule`: foreground as 6 hex digits without '#'.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenRule {
    pub token: &'static str,
    pub foreground: Option<String>,
    pub font_style: Option<String>,
}

fn scope_index(rules: &[TokenColorRule]) -> HashMap<String, TokenSettings> {
    let mut index = HashMap::new();
    for rule in rules {
        let (Some(scope), Some(settings)) = (&rule.scope, &rule.settings) else { continue };
        let scopes: Vec<String> = match scope {
            Value::Array(a) => a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect(),
            Value::String(s) if !s.is_empty() => s.split(',').map(|x| x.trim().to_string()).collect(),
            _ => continue,
        };
        for s in scopes {
            if !s.is_empty() {
                index.insert(s, settings.clone());
            }
        }
    }
    index
}

fn lookup<'a>(index: &'a HashMap<String, TokenSettings>, scope: &str) -> Option<&'a TokenSettings> {
    let mut key = scope;
    while !key.is_empty() {
        if let Some(hit) = index.get(key) {
            return Some(hit);
        }
        key = &key[..key.rfind('.')?];
    }
    None
}

/// `toMonacoRules`.
pub fn token_rules(rules: &[TokenColorRule]) -> Vec<TokenRule> {
    let index = scope_index(rules);
    let mut out = Vec::new();
    for (token, scopes) in MONACO_TOKEN_SCOPES {
        let mut setting = None;
        for s in *scopes {
            setting = lookup(&index, s);
            if setting.is_some() {
                break;
            }
        }
        let Some(st) = setting else { continue };
        let fg = st.foreground.as_deref().filter(|f| !f.is_empty());
        let fs = st.font_style.as_deref().filter(|f| !f.is_empty());
        if fg.is_none() && fs.is_none() {
            continue;
        }
        out.push(TokenRule {
            token,
            foreground: st.foreground.as_ref().map(|f| f.replacen('#', "", 1).chars().take(6).collect()),
            font_style: fs.map(str::to_string),
        });
    }
    out
}

// ── index.ts ────────────────────────────────────────────────────────────────

/// A picker item (`ThemeInfo`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeInfo {
    pub id: String,
    pub label: String,
    pub scheme: Scheme,
}

impl Themes {
    /// `availableThemes()`.
    pub fn available(&self) -> Vec<ThemeInfo> {
        self.themes.iter().map(|t| ThemeInfo { id: t.id.clone(), label: t.label.clone(), scheme: t.scheme }).collect()
    }

    /// `getStoredThemeId` + `find`: the theme a stored value opens with (None
    /// or empty → light-modern; unknown → the first theme).
    pub fn theme_for(&self, stored: Option<&str>) -> &ThemeManifest {
        let id = stored.filter(|s| !s.is_empty()).unwrap_or(DEFAULT_ID);
        self.themes.iter().find(|t| t.id == id).unwrap_or(&self.themes[0])
    }

    /// The Rust app's choice: [`SYSTEM_ID`] picks by the OS appearance, else
    /// [`Themes::theme_for`].
    pub fn theme_for_choice(&self, stored: Option<&str>, os_dark: bool) -> &ThemeManifest {
        if stored == Some(SYSTEM_ID) {
            let want = if os_dark { Scheme::Dark } else { Scheme::Light };
            return self.themes.iter().find(|t| t.scheme == want).unwrap_or(&self.themes[0]);
        }
        self.theme_for(stored)
    }
}

/// A theme resolved for the UI: colours by id, token rules.
pub struct Resolved {
    pub id: String,
    pub label: String,
    pub scheme: Scheme,
    pub colors: HashMap<String, Color>,
    pub tokens: Vec<TokenRule>,
}

impl Resolved {
    pub fn of(manifest: &ThemeManifest, registry: &Registry) -> Resolved {
        Resolved {
            id: manifest.id.clone(),
            label: manifest.label.clone(),
            scheme: manifest.scheme,
            colors: resolve(manifest, registry).into_iter().collect(),
            tokens: token_rules(&manifest.token_colors),
        }
    }

    pub fn get(&self, id: &str) -> Option<Color> {
        self.colors.get(id).copied()
    }

    /// A token's foreground as 0xRRGGBB.
    pub fn token(&self, token: &str) -> Option<(u32, Option<&str>)> {
        let r = self.tokens.iter().find(|r| r.token == token)?;
        let fg = r.foreground.as_deref().and_then(|f| u32::from_str_radix(f, 16).ok())?;
        Some((fg, r.font_style.as_deref()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed2_like_js() {
        assert_eq!(js_fixed2(0.5), "0.5");
        assert_eq!(js_fixed2(0.125), "0.13");
        assert_eq!(js_fixed2(0.533), "0.53");
        assert_eq!(js_fixed2(0.0), "0");
        assert_eq!(js_fixed2(0.999), "1");
        assert_eq!(js_fixed2(0.06), "0.06");
    }

    #[test]
    fn builtin_loads_both_themes() {
        let t = builtin();
        assert_eq!(t.available().iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["light-modern", "dark-modern"]);
        assert_eq!(t.theme_for_choice(Some(SYSTEM_ID), true).id, "dark-modern");
        assert_eq!(t.theme_for_choice(Some(SYSTEM_ID), false).id, "light-modern");
        assert!(t.registry.order.len() > 200);
    }
}
