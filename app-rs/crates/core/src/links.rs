//! Session links (LINK-001…005), ticket patterns and PR / ticket capture
//! badges (TAG-005 / TAG-006). Port of `session-links.ts` and
//! `capture-store.ts`, plus the inline logic of `SessionLinksButton.tsx`,
//! `CaptureBadges` (SessionsPanel.tsx), `CapturePatternsDialog.tsx` and
//! App.tsx's `useCaptureSync`, transcribed in `tests/unit/session-links.mjs`;
//! shared fixture `session-links.json`.
//!
//! URLs are checked with the WHATWG parser of the `url` crate (what Node's
//! `URL` implements) and user patterns compiled with `fancy-regex` (JS-like:
//! lookaround and backreferences); both crates were already linked into the
//! app (gpui, syntect).

use crate::board::Capture;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};

// ── link extraction (LINK-004) ──────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkSource {
    User,
    Assistant,
    Repo,
}

impl LinkSource {
    /// `SRC_LABEL`: the row's badge.
    pub fn label(self) -> &'static str {
        match self {
            LinkSource::User => "You",
            LinkSource::Assistant => "Claude",
            LinkSource::Repo => "Repo",
        }
    }

    /// `SRC_TITLE`: the badge's tooltip.
    pub fn title(self) -> &'static str {
        match self {
            LinkSource::User => "Sent by you",
            LinkSource::Assistant => "Sent by Claude",
            LinkSource::Repo => "This session's git repository",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionLink {
    pub url: String,
    pub source: LinkSource,
}

/// JS `\s` (WhiteSpace + LineTerminator), not Rust's `char::is_whitespace`
/// (which counts U+0085 and not U+FEFF).
pub(crate) fn js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

/// `[^\s<>()[\]"'\`]`
fn url_char(c: char) -> bool {
    !js_space(c) && !matches!(c, '<' | '>' | '(' | ')' | '[' | ']' | '"' | '\'' | '`')
}

/// JS `\w` without the `u` flag.
fn ascii_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// `URL_RE` = `/\bhttps?:\/\/[^\s<>()[\]"'`]+/gi`: every match, in order.
fn url_matches(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let boundary = i == 0 || !ascii_word(b[i - 1]);
        if boundary && b.len() - i >= 4 && b[i..i + 4].eq_ignore_ascii_case(b"http") {
            let mut j = i + 4;
            if j < b.len() && b[j].eq_ignore_ascii_case(&b's') {
                j += 1;
            }
            if text[j..].starts_with("://") {
                let start = j + 3;
                let n = text[start..].char_indices().find(|&(_, c)| !url_char(c)).map_or(text.len() - start, |(k, _)| k);
                if n > 0 {
                    out.push(&text[i..start + n]);
                    i = start + n;
                    continue;
                }
            }
        }
        i += text[i..].chars().next().map_or(1, char::len_utf8);
    }
    out
}

/// `stripFragment`: drop `#…` unless it is a hash route (`#/`, `#!`).
fn strip_fragment(url: &str) -> &str {
    match url.find('#') {
        Some(i) if !(url[i + 1..].starts_with('/') || url[i + 1..].starts_with('!')) => &url[..i],
        _ => url,
    }
}

/// `normalize`: the fragment first, then trailing prose punctuation.
fn normalize(raw: &str) -> &str {
    strip_fragment(raw).trim_end_matches(['*', '_', '~', '.', ',', ';', ':', '!', '?', '…'])
}

fn is_ipv4(host: &str) -> bool {
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4 && parts.iter().all(|p| (1..=3).contains(&p.len()) && p.bytes().all(|c| c.is_ascii_digit()))
}

/// `/\.[a-z]{2,}$/i`
fn has_tld(host: &str) -> bool {
    let tail = host.len() - host.bytes().rev().take_while(u8::is_ascii_alphabetic).count();
    host.len() - tail >= 2 && tail > 0 && host.as_bytes()[tail - 1] == b'.'
}

/// `isRealUrl`: an http(s) URL with a dotted domain (≥2-letter TLD), an IPv4
/// address or localhost.
pub fn is_real_url(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else { return false };
    if !matches!(u.scheme(), "http" | "https") {
        return false;
    }
    let host = u.host_str().unwrap_or("");
    host == "localhost" || is_ipv4(host) || has_tld(host)
}

fn text_of(block: Option<&Value>) -> &str {
    block.and_then(|b| b.get("text")).and_then(Value::as_str).unwrap_or("")
}

/// `extractLinks`: every http(s) link in the thread, first occurrence (and its
/// source) wins. Streamed chunks of one speaker are joined before scanning; a
/// prompt is scanned whole; any other event ends a run.
pub fn extract_links(events: &[Value]) -> Vec<SessionLink> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    let mut add = |text: &str, source: LinkSource| {
        for m in url_matches(text) {
            let url = normalize(m);
            if is_real_url(url) && seen.insert(url.to_string()) {
                out.push(SessionLink { url: url.to_string(), source });
            }
        }
    };
    let mut run: Option<(LinkSource, String)> = None;
    for e in events {
        let ty = e.get("type").and_then(Value::as_str).unwrap_or("");
        let update = e.get("update");
        let su = update.and_then(|u| u.get("sessionUpdate")).and_then(Value::as_str).unwrap_or("");
        let chunk = match (ty, su) {
            ("acp_update", "agent_message_chunk") => Some(LinkSource::Assistant),
            ("acp_update", "user_message_chunk") => Some(LinkSource::User),
            _ => None,
        };
        match chunk {
            Some(source) => {
                let text = text_of(update.and_then(|u| u.get("content")));
                match &mut run {
                    Some((s, t)) if *s == source => t.push_str(text),
                    _ => {
                        if let Some((s, t)) = run.take() {
                            add(&t, s);
                        }
                        run = Some((source, text.to_string()));
                    }
                }
            }
            None => {
                if let Some((s, t)) = run.take() {
                    add(&t, s);
                }
                if ty == "acp_user" {
                    let blocks = e.get("blocks").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
                    let text: String = blocks.iter().map(|b| text_of(Some(b))).collect();
                    add(&text, LinkSource::User);
                }
            }
        }
    }
    if let Some((s, t)) = run.take() {
        add(&t, s);
    }
    out
}

// ── the repository link (LINK-005) ──────────────────────────────────────────

/// `^[^/@]+@([^/:]+):(.+)$` → (host, path).
fn scp_like(raw: &str) -> Option<(&str, &str)> {
    let at = raw.find('@')?;
    let (user, rest) = (&raw[..at], &raw[at + 1..]);
    if user.is_empty() || user.contains('/') {
        return None;
    }
    let colon = rest.find([':', '/'])?;
    let (host, path) = (&rest[..colon], &rest[colon..]);
    let path = path.strip_prefix(':')?;
    (!host.is_empty() && !path.is_empty() && !path.contains('\n')).then_some((host, path))
}

/// `repoWebUrl`: a git remote as a browsable `https://host/owner/repo`
/// (scp-style and ssh / git transports converted, credentials and `.git`
/// dropped, the port kept for http(s) only); None unless a real web host.
pub fn repo_web_url(remote: &str) -> Option<String> {
    let mut raw = remote.trim().to_string();
    if raw.is_empty() {
        return None;
    }
    if !raw.contains("://") {
        if let Some((host, path)) = scp_like(&raw) {
            raw = format!("https://{host}/{path}");
        }
    }
    let u = url::Url::parse(&raw).ok()?;
    let mut path = u.path().to_string();
    for suffix in [".git/", ".git"] {
        if let Some(p) = path.strip_suffix(suffix) {
            path = p.to_string();
            break;
        }
    }
    if path.ends_with('/') {
        path.pop();
    }
    let host = u.host_str().unwrap_or("");
    let out = match u.scheme() {
        "http" | "https" => match u.port() {
            Some(p) => format!("{}://{host}:{p}{path}", u.scheme()),
            None => format!("{}://{host}{path}", u.scheme()),
        },
        _ => format!("https://{host}{path}"),
    };
    is_real_url(&out).then_some(out)
}

// ── the links dialog (LINK-001…003) ─────────────────────────────────────────

/// `hostOf`: the hostname without `www.` (the URL itself if unparseable).
pub fn host_of(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(u) => {
            let h = u.host_str().unwrap_or("");
            h.strip_prefix("www.").unwrap_or(h).to_string()
        }
        Err(_) => url.to_string(),
    }
}

/// `restOf`: path, query and fragment after the host ("" for a bare `/`).
pub fn rest_of(url: &str) -> String {
    let Ok(u) = url::Url::parse(url) else { return String::new() };
    let mut rest = u.path().to_string();
    if let Some(q) = u.query().filter(|q| !q.is_empty()) {
        rest += "?";
        rest += q;
    }
    if let Some(f) = u.fragment().filter(|f| !f.is_empty()) {
        rest += "#";
        rest += f;
    }
    if rest == "/" {
        String::new()
    } else {
        rest
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkRow {
    pub url: String,
    pub source: LinkSource,
    pub label: &'static str,
    pub source_title: &'static str,
    pub host: String,
    pub rest: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LinksView {
    /// The button's tooltip.
    pub title: String,
    /// The button's badge and the dialog header's count.
    pub badge: Option<String>,
    pub empty: Option<&'static str>,
    pub rows: Vec<LinkRow>,
}

/// The repo link first, then the thread's links without a copy of it.
pub fn all_links(links: &[SessionLink], repo: Option<&str>) -> Vec<SessionLink> {
    let mut out = Vec::new();
    if let Some(url) = repo {
        out.push(SessionLink { url: url.to_string(), source: LinkSource::Repo });
    }
    out.extend(links.iter().filter(|l| Some(l.url.as_str()) != repo).cloned());
    out
}

/// `SessionLinksButton`: the button, the dialog's rows and texts.
pub fn links_view(links: &[SessionLink], repo: Option<&str>) -> LinksView {
    let all = all_links(links, repo);
    let n = all.len();
    LinksView {
        title: if n > 0 { format!("Session links ({n})") } else { "Session links".into() },
        badge: (n > 0).then(|| n.to_string()),
        empty: (n == 0).then_some("No links in this session yet"),
        rows: all
            .into_iter()
            .map(|l| LinkRow {
                host: host_of(&l.url),
                rest: rest_of(&l.url),
                label: l.source.label(),
                source_title: l.source.title(),
                source: l.source,
                url: l.url,
            })
            .collect(),
    }
}

/// A browser to open links in (`BrowserChoice`, BROW-003).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserChoice {
    pub id: String,
    pub name: String,
}

/// LINK-003: the row's target menu (None = a separator).
pub fn target_menu(browsers: &[BrowserChoice]) -> Vec<Option<String>> {
    let mut out = vec![Some("Open in app".to_string()), Some("Open in new window".to_string()), None];
    for b in browsers {
        out.push(Some(if b.id == "default" { "Open in system default".into() } else { format!("Open in {}", b.name) }));
    }
    out.push(None);
    out.push(Some("Copy link".into()));
    out
}

// ── ticket patterns and captures (TAG-005 / TAG-006) ────────────────────────

/// `CapturePattern`: URLs matching `url_regex` give a badge whose id is group 1.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapturePattern {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// `pr` | `ticket`.
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub url_regex: String,
    #[serde(default)]
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub builtin: Option<bool>,
}

impl CapturePattern {
    pub fn is_builtin(&self) -> bool {
        self.builtin == Some(true)
    }
}

pub const GITHUB_PR_ID: &str = "builtin:github-pr";

/// `GITHUB_PR_PATTERN`, always first and locked.
pub fn github_pr_pattern() -> CapturePattern {
    CapturePattern {
        id: GITHUB_PR_ID.into(),
        name: "GitHub PR".into(),
        kind: "pr".into(),
        url_regex: r"^https?://github\.com/[^/]+/[^/]+/pull/(\d+)".into(),
        label: "#$1".into(),
        builtin: Some(true),
    }
}

/// `newPatternId`: `user:<ms in base 36>-<n>`.
pub fn new_pattern_id(now_ms: u64, seq: u64) -> String {
    let mut n = now_ms;
    let mut digits = Vec::new();
    loop {
        digits.push(std::char::from_digit((n % 36) as u32, 36).unwrap_or('0'));
        n /= 36;
        if n == 0 {
            break;
        }
    }
    let ms: String = digits.into_iter().rev().collect();
    format!("user:{ms}-{seq}")
}

thread_local! {
    /// `compile`'s cache: a user regex compiled once (None = invalid, skipped).
    static RE_CACHE: RefCell<HashMap<String, Option<fancy_regex::Regex>>> = RefCell::new(HashMap::new());
}

fn with_regex<T>(src: &str, f: impl FnOnce(Option<&fancy_regex::Regex>) -> T) -> T {
    RE_CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 256 {
            c.clear();
        }
        let re = c.entry(src.to_string()).or_insert_with(|| fancy_regex::Regex::new(src).ok());
        f(re.as_ref())
    })
}

/// `isValidRegex`.
pub fn is_valid_regex(src: &str) -> bool {
    with_regex(src, |r| r.is_some())
}

/// `hasCaptureGroup`: at least one capturing group (escaped `\(` and `(?:…)` don't count).
pub fn has_capture_group(src: &str) -> bool {
    with_regex(src, |r| r.is_some_and(|r| r.captures_len() > 1))
}

/// `classifyUrl`: the first pattern that matches (group 1, else the whole match).
pub fn classify_url(url: &str, patterns: &[CapturePattern]) -> Option<Capture> {
    patterns.iter().find_map(|p| {
        let group = with_regex(&p.url_regex, |re| {
            let caps = re?.captures(url).ok()??;
            caps.get(1).or_else(|| caps.get(0)).map(|m| m.as_str().to_string())
        })?;
        Some(Capture {
            pattern_id: p.id.clone(),
            kind: p.kind.clone(),
            label: p.label.replace("$1", &group),
            id: group,
            url: url.to_string(),
        })
    })
}

/// `extractCaptures` over links already extracted (deduped by pattern + id).
pub fn captures_of(links: &[SessionLink], patterns: &[CapturePattern]) -> Vec<Capture> {
    if patterns.is_empty() {
        return Vec::new();
    }
    let mut seen = HashSet::new();
    links.iter().filter_map(|l| classify_url(&l.url, patterns)).filter(|c| seen.insert(format!("{} {}", c.pattern_id, c.id))).collect()
}

/// `extractCaptures`.
pub fn extract_captures(events: &[Value], patterns: &[CapturePattern]) -> Vec<Capture> {
    if patterns.is_empty() {
        return Vec::new();
    }
    captures_of(&extract_links(events), patterns)
}

/// `useCaptureSync`: a working thread isn't scanned (None).
pub fn sync_captures(events: &[Value], status: Option<&str>, patterns: &[CapturePattern]) -> Option<Vec<Capture>> {
    (status != Some("working")).then(|| extract_captures(events, patterns))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Hint {
    /// `error` | `warn`.
    pub kind: &'static str,
    pub text: &'static str,
}

/// `PatternRow`: the hint under the regex field.
pub fn pattern_hint(regex: &str) -> Option<Hint> {
    if regex.trim().is_empty() {
        return None;
    }
    if !is_valid_regex(regex) {
        return Some(Hint { kind: "error", text: "Invalid regular expression." });
    }
    (!has_capture_group(regex)).then_some(Hint { kind: "warn", text: "Add a ( ) capture group for the id — $1 uses group 1." })
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Badge {
    pub label: String,
    pub kind: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct More {
    pub text: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PillBadges {
    pub shown: Vec<Badge>,
    pub more: Option<More>,
}

/// The title pill keeps 2 badges, then "+N".
pub const PILL_BADGES: usize = 2;

/// `CaptureBadges` with a number `max`: the first `max`, then "+N" listing the rest.
pub fn pill_badges(captures: &[Capture], max: usize) -> PillBadges {
    let k = max.min(captures.len());
    PillBadges {
        shown: captures[..k].iter().map(|c| Badge { label: c.label.clone(), kind: c.kind.clone(), url: c.url.clone() }).collect(),
        more: (captures.len() > k).then(|| More {
            text: format!("+{}", captures.len() - k),
            title: captures[k..].iter().map(|c| c.label.as_str()).collect::<Vec<_>>().join(", "),
        }),
    }
}

/// What "Edit" may change on a user pattern (`updatePattern`'s patch).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PatternPatch {
    pub name: Option<String>,
    pub kind: Option<String>,
    pub url_regex: Option<String>,
    pub label: Option<String>,
}

/// `useCaptureStore`, persisted as `agent-studio.captures`
/// (`{ state: { patterns, capturesBySid }, version: 0 }`).
#[derive(Clone, Debug, PartialEq)]
pub struct CaptureStore {
    pub patterns: Vec<CapturePattern>,
    pub captures_by_sid: BTreeMap<String, Vec<Capture>>,
}

impl Default for CaptureStore {
    fn default() -> Self {
        CaptureStore { patterns: vec![github_pr_pattern()], captures_by_sid: BTreeMap::new() }
    }
}

impl CaptureStore {
    /// The persisted JSON through the store's `merge`: the built-in always
    /// first (a saved copy of it dropped); unreadable → the defaults.
    pub fn from_json(text: &str) -> CaptureStore {
        let v: Value = serde_json::from_str(text).unwrap_or_default();
        let state = v.get("state");
        let saved: Vec<CapturePattern> = state
            .and_then(|s| s.get("patterns"))
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|p| serde_json::from_value(p.clone()).ok()).collect())
            .unwrap_or_default();
        let mut patterns = vec![github_pr_pattern()];
        patterns.extend(saved.into_iter().filter(|p| p.id != GITHUB_PR_ID));
        let captures_by_sid =
            state.and_then(|s| s.get("capturesBySid")).and_then(|m| serde_json::from_value(m.clone()).ok()).unwrap_or_default();
        CaptureStore { patterns, captures_by_sid }
    }

    pub fn state(&self) -> Value {
        json!({ "patterns": self.patterns, "capturesBySid": self.captures_by_sid })
    }

    pub fn to_json(&self) -> String {
        json!({ "state": self.state(), "version": 0 }).to_string()
    }

    /// `addPattern` (the caller makes the id, [`new_pattern_id`]).
    pub fn add_pattern(&mut self, id: String, name: &str, kind: &str, url_regex: &str, label: &str) {
        self.patterns.push(CapturePattern {
            id,
            name: name.into(),
            kind: kind.into(),
            url_regex: url_regex.into(),
            label: label.into(),
            builtin: None,
        });
    }

    /// `updatePattern`: never the built-in.
    pub fn update_pattern(&mut self, id: &str, patch: &PatternPatch) {
        if let Some(p) = self.patterns.iter_mut().find(|p| p.id == id && !p.is_builtin()) {
            for (slot, v) in
                [(&mut p.name, &patch.name), (&mut p.kind, &patch.kind), (&mut p.url_regex, &patch.url_regex), (&mut p.label, &patch.label)]
            {
                if let Some(v) = v {
                    slot.clone_from(v);
                }
            }
        }
    }

    /// `removePattern`: never the built-in.
    pub fn remove_pattern(&mut self, id: &str) {
        self.patterns.retain(|p| p.id != id || p.is_builtin());
    }

    /// `setCaptures`: true when something changed (an empty list drops the key).
    pub fn set_captures(&mut self, sid: &str, captures: Vec<Capture>) -> bool {
        match (self.captures_by_sid.get(sid), captures.is_empty()) {
            (Some(prev), _) if *prev == captures => false,
            (None, true) => false,
            (_, true) => {
                self.captures_by_sid.remove(sid);
                true
            }
            _ => {
                self.captures_by_sid.insert(sid.to_string(), captures);
                true
            }
        }
    }

    /// `pruneCaptures`: true when something was dropped.
    pub fn prune(&mut self, live: &HashSet<String>) -> bool {
        let n = self.captures_by_sid.len();
        self.captures_by_sid.retain(|k, _| live.contains(k));
        n != self.captures_by_sid.len()
    }

    /// The Electron import (PLAN §2.4): Electron's patterns replace the same
    /// id and new ones are appended (as characters are); a session's captures
    /// are Electron's only for sessions the Rust app has none for (it
    /// recomputes them whenever it opens a session). True when changed.
    pub fn merge_from(&mut self, src: &CaptureStore) -> bool {
        let before = self.clone();
        for p in src.patterns.iter().filter(|p| !p.is_builtin()) {
            match self.patterns.iter_mut().find(|x| x.id == p.id) {
                Some(x) => *x = p.clone(),
                None => self.patterns.push(p.clone()),
            }
        }
        for (sid, list) in &src.captures_by_sid {
            self.captures_by_sid.entry(sid.clone()).or_insert_with(|| list.clone());
        }
        *self != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base36_ids() {
        assert_eq!(new_pattern_id(0, 1), "user:0-1");
        assert_eq!(new_pattern_id(36 * 36 + 35, 2), "user:10z-2");
    }

    #[test]
    fn tld_rule() {
        assert!(has_tld("a.example") && has_tld("x.co.uk") && !has_tld("example") && !has_tld("a.b") && !has_tld("x.123"));
        assert!(has_tld(".ab") && !has_tld(".a") && !has_tld("ab"));
    }

    #[test]
    fn merge_keeps_rust_sessions_and_takes_electron_patterns() {
        let mut rust = CaptureStore::default();
        let cap = |id: &str| Capture {
            pattern_id: GITHUB_PR_ID.into(),
            kind: "pr".into(),
            id: id.into(),
            label: format!("#{id}"),
            url: String::new(),
        };
        rust.set_captures("s1", vec![cap("1")]);
        let mut src = CaptureStore::default();
        src.add_pattern("user:j".into(), "Jira – Việt", "ticket", "browse/([A-Z]+-\\d+)", "$1");
        src.set_captures("s1", vec![cap("9")]);
        src.set_captures("s2", vec![cap("2")]);
        assert!(rust.merge_from(&src));
        assert_eq!(rust.patterns.len(), 2);
        assert_eq!(rust.captures_by_sid["s1"][0].id, "1");
        assert_eq!(rust.captures_by_sid["s2"][0].id, "2");
        assert!(!rust.merge_from(&src));
    }
}
