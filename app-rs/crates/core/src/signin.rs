//! Sign-in without a visible terminal, and an expired login in a session
//! (PLAN D19). The rules are `tests/unit/sign-in.mjs` (the Electron app has
//! none: an expired login is only an error line in its chat), checked against
//! `docs/rewrite/fixtures/sign-in.json`.
//!
//! An expired login reaches the app as the ACP adapter's "Authentication
//! required[: <CLI text>]" (JSON-RPC -32000, an `acp_error` event from the
//! engine), as the CLI's own "… run /login …" text from older adapters, or as
//! a raw 401 / "OAuth token has expired".

use crate::thread::ThreadItem;
use serde::Serialize;

/// Byte offset of the first ASCII-case-insensitive match of `needle`
/// (lowercase ASCII) in `hay`.
fn find_ci(hay: &str, needle: &str) -> Option<usize> {
    let (h, n) = (hay.as_bytes(), needle.as_bytes());
    if n.is_empty() || h.len() < n.len() {
        return None;
    }
    (0..=h.len() - n.len()).find(|&i| h[i..i + n.len()].iter().zip(n).all(|(a, b)| a.to_ascii_lowercase() == *b))
}

fn has_ci(hay: &str, needle: &str) -> bool {
    find_ci(hay, needle).is_some()
}

/// JS `\w` (non-unicode).
fn word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Every match of `needle` with a word boundary before it (and after it when
/// `after` is set), as byte offsets.
fn find_word_ci(hay: &str, needle: &str, after: bool) -> Option<usize> {
    let h = hay.as_bytes();
    let mut from = 0;
    while from <= h.len() {
        let i = from + find_ci(&hay[from..], needle)?;
        let end = i + needle.len();
        let first_word = word(needle.as_bytes()[0]);
        let before_ok = !first_word || i == 0 || !word(h[i - 1]);
        let last_word = word(needle.as_bytes()[needle.len() - 1]);
        let after_ok = !after || !last_word || end == h.len() || !word(h[end]);
        if before_ok && after_ok {
            return Some(i);
        }
        from = i + 1;
        while from < h.len() && !hay.is_char_boundary(from) {
            from += 1;
        }
    }
    None
}

fn usage_limit(t: &str) -> bool {
    ["usage limit", "hit your limit", "rate limit", "limit reached"].iter().any(|p| has_ci(t, p))
        || ["reset at", "resets at", "reset in", "resets in"].iter().any(|p| find_word_ci(t, p, true).is_some())
}

/// `loginProblem`: the short reason when an error or a reply says the login
/// is gone, else None.
pub fn login_problem(text: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    let auth = has_ci(t, "authentication required");
    let run_login = find_word_ci(t, "run /login", true).is_some() && !usage_limit(t);
    let http = find_word_ci(t, "401", true).is_some() && ["auth", "invalid", "token", "credential"].iter().any(|p| has_ci(t, p));
    let token = [
        "authentication_error",
        "oauth token has expired",
        "invalid api key",
        "invalid x-api-key",
        "not logged in",
        "login expired",
        "session expired",
    ]
    .iter()
    .any(|p| has_ci(t, p))
        && !usage_limit(t);
    if !auth && !run_login && !http && !token {
        return None;
    }
    Some(reason_of(t))
}

fn strip_prefix_ci<'a>(s: &'a str, p: &str) -> Option<&'a str> {
    (s.len() >= p.len() && s.as_bytes()[..p.len()].eq_ignore_ascii_case(p.as_bytes())).then(|| &s[p.len()..])
}

fn reason_of(t: &str) -> String {
    let mut s: &str = t.split('\n').next().unwrap_or("");
    for p in ["failed to start claude (acp):", "failed to resume claude (acp):"] {
        if let Some(r) = strip_prefix_ci(s, p) {
            s = r.trim_start();
        }
    }
    if let Some(r) = strip_prefix_ci(s, "api error:") {
        s = r.trim_start();
    }
    if let Some(r) = strip_prefix_ci(s, "authentication required:") {
        let r = r.trim_start();
        if !r.is_empty() {
            s = r;
        }
    }
    let s = s.split(" · ").next().unwrap_or("");
    // "… Please run /login …" and everything after it.
    let mut s = match find_word_ci(s, "run /login", true) {
        Some(i) => {
            let mut j = i;
            if j >= 7 && s.is_char_boundary(j - 7) && s[j - 7..j].eq_ignore_ascii_case("please ") {
                j -= 7;
            }
            let head = s[..j].trim_end();
            let head = head.strip_suffix(['.', '!']).unwrap_or(head);
            head.to_string()
        }
        None => s.to_string(),
    };
    if let Some(i) = s.find('{') {
        s.truncate(i);
    }
    let s = s.trim();
    // The first sentence ("OAuth token has expired. Please …").
    let mut cut = s.len();
    let mut prev: Option<char> = None;
    for (i, c) in s.char_indices() {
        if c == '.' && prev.is_some_and(char::is_lowercase) && s[i + 1..].starts_with(' ') {
            cut = i;
            break;
        }
        prev = Some(c);
    }
    let s = &s[..cut];
    let s = s.strip_suffix(['.', ':']).unwrap_or(s);
    let s = if s.is_empty() || find_word_ci(s, "401", true) == Some(0) {
        "Authentication failed (401)".to_string()
    } else if s.eq_ignore_ascii_case("authentication required") {
        "Authentication required".to_string()
    } else {
        s.to_string()
    };
    clip(&s, 80)
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() > max {
        let mut out: String = s.chars().take(max - 1).collect();
        out.push('…');
        out
    } else {
        s.to_string()
    }
}

/// What `turnLoginProblem` sees of a thread item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnItem<'a> {
    User,
    Assistant(&'a str),
    Error(&'a str),
    Other,
}

/// Items `turn_login_problem` looks back at most (it runs on every thread change).
pub const TURN_LOOKBACK: usize = 64;
/// Longer replies are not the CLI's one-line login texts.
pub const REPLY_MAX: usize = 400;

/// `turnLoginProblem`: the login problem of the last turn.
pub fn turn_login_problem<'a>(items: impl DoubleEndedIterator<Item = TurnItem<'a>>) -> Option<String> {
    for it in items.rev().take(TURN_LOOKBACK) {
        match it {
            TurnItem::User => return None,
            TurnItem::Assistant(t) if t.len() > REPLY_MAX && t.chars().count() > REPLY_MAX => {}
            TurnItem::Assistant(t) | TurnItem::Error(t) => {
                if let Some(r) = login_problem(t) {
                    return Some(r);
                }
            }
            TurnItem::Other => {}
        }
    }
    None
}

/// The thread items as `turn_login_problem` reads them.
pub fn turn_item(i: &ThreadItem) -> TurnItem<'_> {
    match i {
        ThreadItem::User { .. } => TurnItem::User,
        ThreadItem::Assistant { text, .. } => TurnItem::Assistant(text),
        ThreadItem::Error { message, .. } => TurnItem::Error(message),
        _ => TurnItem::Other,
    }
}

/// The phases of the sign-in dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Starting,
    Waiting,
    CodeSent,
    SignedIn,
    Failed,
}

/// `signInView`'s input: the hidden terminal and the dialog's state.
pub struct SignInState<'a> {
    pub text: &'a str,
    pub links: &'a [String],
    pub started: bool,
    /// None: still running; Some(None): exited without a code.
    pub exited: Option<Option<i64>>,
    pub sent: bool,
    pub error: Option<&'a str>,
}

/// What the dialog shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignInView {
    pub phase: Phase,
    pub line: String,
    pub url: Option<String>,
    pub can_open: bool,
}

/// `Login successful.[ Logged in as <who>]` → Some(who?).
fn success(text: &str) -> Option<Option<String>> {
    let i = find_ci(text, "login successful")?;
    let mut rest = &text[i + "login successful".len()..];
    rest = rest.strip_prefix('.').unwrap_or(rest);
    let rest = rest.trim_start();
    let who = strip_prefix_ci(rest, "logged in as ").and_then(|r| {
        let w: String = r.chars().take_while(|c| !c.is_whitespace()).collect();
        (!w.is_empty()).then_some(w)
    });
    Some(who)
}

/// The first line with a failure marker (word boundary before it).
fn failure_line(text: &str) -> Option<&str> {
    text.split('\n').find(|l| ["oauth error", "login failed", "invalid code", "error:"].iter().any(|p| find_word_ci(l, p, false).is_some()))
}

/// `signInView`.
pub fn sign_in_view(s: &SignInState) -> SignInView {
    let url = s
        .links
        .iter()
        .find(|l| ["oauth", "authorize", "login"].iter().any(|p| has_ci(l, p)))
        .or_else(|| s.links.iter().find(|l| has_ci(l, "claude.ai") || has_ci(l, "claude.com")))
        .cloned();
    let (phase, line) = if let Some(e) = s.error {
        (Phase::Failed, e.to_string())
    } else if let Some(who) = success(s.text) {
        (Phase::SignedIn, who.map_or("Signed in.".to_string(), |w| format!("Signed in as {w}.")))
    } else if let Some(l) = failure_line(s.text) {
        let l = l.trim();
        let l = strip_prefix_ci(l, "error:").map(str::trim_start).unwrap_or(l);
        (Phase::Failed, format!("Sign-in failed: {}", clip(l, 100)))
    } else if let Some(code) = s.exited {
        (Phase::Failed, format!("The sign-in stopped{}. Start again.", code.map(|c| format!(" (exit code {c})")).unwrap_or_default()))
    } else if s.sent {
        (Phase::CodeSent, "Code sent — waiting for Claude to confirm…".to_string())
    } else if url.is_some() {
        (Phase::Waiting, "Open the sign-in page, sign in, then paste the code it shows here.".to_string())
    } else if s.started {
        (Phase::Starting, "Starting Claude’s sign-in…".to_string())
    } else {
        (Phase::Starting, "Preparing the sign-in…".to_string())
    };
    let can_open = url.is_some() && phase != Phase::SignedIn;
    SignInView { phase, line, url, can_open }
}

/// The card in a chat whose login is gone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Card {
    pub title: String,
    pub detail: String,
    pub actions: Vec<&'static str>,
}

/// `signedOutCard`.
pub fn signed_out_card(account: Option<&str>, reason: &str, signed_in: bool) -> Card {
    let who = account.filter(|a| !a.is_empty()).unwrap_or("Your Claude login");
    if signed_in {
        Card {
            title: format!("{who} is signed in again"),
            detail: "Send the last prompt again, or restart the session if it still fails.".into(),
            actions: vec!["Retry", "Restart session"],
        }
    } else {
        Card { title: format!("{who} is signed out — Sign in"), detail: reason.to_string(), actions: vec!["Sign in"] }
    }
}

/// `ownLoginCommand`: this machine's own login (a session without an
/// account) — the engine's `accountLoginCommand` without CLAUDE_CONFIG_DIR.
pub fn own_login_command(binary: &str) -> String {
    format!("'{}' auth login --claudeai", binary.replace('\'', "'\\''"))
}

/// The engine's `claudeBinary()` path for a platform (Node names: darwin /
/// linux, arm64 / x64), relative to the engine folder.
pub fn bundled_claude_rel(platform: &str, arch: &str) -> String {
    format!("node_modules/@anthropic-ai/claude-agent-sdk-{platform}-{arch}/claude")
}
