//! Claude accounts, sign-in and subscription usage as the app shows them
//! (P2-M5): the "Add account…" field (ACCT-002), the sign-in dialog's texts and
//! code field (ACCT-003, `login-code.ts`), the status bar's usage item and
//! plan label (ACCT-004, STATUS-001/004), its popover (ACCT-005, STATUS-005),
//! the polling targets (ACCT-006) and the threshold warnings (ACCT-007,
//! STATUS-006). Port of `usage-store.ts`, `login-code.ts` and the inline logic
//! transcribed in `tests/unit/accounts.mjs`; fixtures `accounts.json` and
//! `login-code.json`.

use crate::session::parse_iso_ms;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One rate-limit window (`AcpUsageWindow`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct UsageWindow {
    #[serde(default)]
    pub utilization: f64,
    #[serde(default)]
    pub resets_at: Option<String>,
}

/// Paid extra usage (`AcpUsageData.extra_usage`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct ExtraUsage {
    #[serde(default)]
    pub is_enabled: bool,
    #[serde(default)]
    pub monthly_limit: Option<f64>,
    #[serde(default)]
    pub used_credits: f64,
    #[serde(default)]
    pub utilization: Option<f64>,
    #[serde(default)]
    pub currency: String,
    #[serde(default)]
    pub disabled_reason: Option<String>,
}

/// `AcpUsageData`: the windows present (null / missing = not shown).
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct UsageData {
    #[serde(default)]
    pub five_hour: Option<UsageWindow>,
    #[serde(default)]
    pub seven_day: Option<UsageWindow>,
    #[serde(default)]
    pub seven_day_opus: Option<UsageWindow>,
    #[serde(default)]
    pub seven_day_sonnet: Option<UsageWindow>,
    #[serde(default)]
    pub extra_usage: Option<ExtraUsage>,
}

/// `AcpAccount` (`claude auth status --json`; other fields ignored).
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageAccount {
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub subscription_type: Option<String>,
    #[serde(default)]
    pub auth_method: Option<String>,
    #[serde(default)]
    pub org_name: Option<String>,
}

/// `AcpUsageDetail`: the engine's `getUsage` answer (both null when the host
/// has no credentials or can't reach the endpoint).
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct UsageDetail {
    #[serde(default)]
    pub account: Option<UsageAccount>,
    #[serde(default)]
    pub usage: Option<UsageData>,
}

/// What the store holds for one login (`byKey.get(key)` in Electron).
#[derive(Clone, Debug, Default, PartialEq)]
pub enum UsageState {
    /// Never fetched (`undefined`).
    #[default]
    Unfetched,
    /// The first fetch is in flight (`null`).
    Loading,
    Loaded(Box<UsageDetail>),
}

impl UsageState {
    pub fn detail(&self) -> Option<&UsageDetail> {
        match self {
            UsageState::Loaded(d) => Some(&**d),
            _ => None,
        }
    }
}

/// JS `Math.round` (half up, also for negatives).
pub fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// A number as JS prints it (`${n}`): integers without ".0".
pub fn js_number(x: f64) -> String {
    if x.is_finite() && x == x.trunc() && x.abs() < 1e21 {
        format!("{}", x as i64)
    } else {
        format!("{x}")
    }
}

/// `usageKey`: '' = the local host's own login, "user@host" a remote's own,
/// plus "#<accountId>" for one of a host's Claude accounts.
pub fn usage_key(host: Option<&str>, account_id: Option<&str>) -> String {
    let h = host.unwrap_or("");
    match account_id.filter(|a| !a.is_empty()) {
        Some(a) => format!("{h}#{a}"),
        None => h.to_string(),
    }
}

/// A login: its host (None = this machine) and account (None = the host
/// user's own login).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageTarget {
    pub host: Option<String>,
    pub account_id: Option<String>,
}

impl UsageTarget {
    pub fn key(&self) -> String {
        usage_key(self.host.as_deref(), self.account_id.as_deref())
    }
}

/// `usageTargetOf`: the login a session's usage comes from; no session falls
/// back to `fallback_host`'s own login.
pub fn usage_target_of(session: Option<(Option<&str>, Option<&str>)>, fallback_host: Option<&str>) -> UsageTarget {
    match session {
        None => UsageTarget { host: fallback_host.map(str::to_string), account_id: None },
        Some((host, account)) => UsageTarget { host: host.map(str::to_string), account_id: account.map(str::to_string) },
    }
}

/// `shortEmail`: "averylongname@example.com" → "averylongna…@example.com"
/// (lengths in characters; Electron counts UTF-16 units, the same for
/// anything outside emoji).
pub fn short_email(email: &str, max: usize) -> String {
    let chars: Vec<char> = email.chars().collect();
    if chars.len() <= max {
        return email.to_string();
    }
    let at = chars.iter().rposition(|&c| c == '@').filter(|&i| i > 0);
    let domain: String = at.map(|i| chars[i..].iter().collect()).unwrap_or_default();
    let dlen = domain.chars().count();
    if !domain.is_empty() && dlen + 4 <= max {
        let head: String = chars[..max - dlen - 1].iter().collect();
        return format!("{head}…{domain}");
    }
    let head: String = chars[..max.saturating_sub(1)].iter().collect();
    format!("{head}…")
}

/// The windows in display order with the warnings' labels (`USAGE_WINDOWS`).
pub fn windows_of(u: &UsageData) -> Vec<(&'static str, &UsageWindow)> {
    [("5-hour", &u.five_hour), ("7-day", &u.seven_day), ("7-day Opus", &u.seven_day_opus), ("7-day Sonnet", &u.seven_day_sonnet)]
        .into_iter()
        .filter_map(|(l, w)| w.as_ref().map(|w| (l, w)))
        .collect()
}

/// `peakUtil`: the highest utilisation across the windows (0 without any).
pub fn peak_util(u: Option<&UsageData>) -> f64 {
    u.map_or(0., |u| windows_of(u).iter().fold(0., |m, (_, w)| f64::max(m, w.utilization)))
}

/// `peakWindowLabel`: the window at peak (the first on a tie).
pub fn peak_window_label(u: Option<&UsageData>) -> Option<&'static str> {
    let mut best: Option<(&'static str, f64)> = None;
    for (l, w) in windows_of(u?) {
        if best.is_none_or(|(_, b)| w.utilization > b) {
            best = Some((l, w.utilization));
        }
    }
    best.map(|(l, _)| l)
}

/// The meter / dot colour: "danger" ≥ 90, "warn" ≥ 75, else "".
pub fn level(pct: f64) -> &'static str {
    if pct >= 90. {
        "danger"
    } else if pct >= 75. {
        "warn"
    } else {
        ""
    }
}

/// `fmtResets`: "Resets in 3h" / "Resets now"; '' without a time. An
/// unparseable time reads '' (Electron prints "Resets in NaNd").
pub fn fmt_resets(iso: Option<&str>, now_ms: f64) -> String {
    let Some(at) = iso.filter(|s| !s.is_empty()).and_then(parse_iso_ms) else { return String::new() };
    let ms = at - now_ms;
    if ms <= 0. {
        return "Resets now".into();
    }
    let m = (ms / 60000.).floor() as i64;
    if m < 60 {
        return format!("Resets in {m}m");
    }
    let h = m / 60;
    if h < 24 {
        return format!("Resets in {h}h");
    }
    format!("Resets in {}d", h / 24)
}

/// STATUS-001: "Claude Max" from the subscription type.
pub fn plan_label(t: Option<&str>) -> Option<String> {
    let t = t.filter(|t| !t.is_empty())?;
    let mut c = t.chars();
    let first = c.next()?;
    Some(format!("Claude {}{}", first.to_uppercase(), c.as_str()))
}

/// What the usage button shows (STATUS-004 / ACCT-004).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct UsageButton {
    pub plan: Option<String>,
    pub email: Option<String>,
    pub tooltip: String,
    /// The dot's level ("" green, "warn", "danger"); None without numbers.
    pub dot: Option<&'static str>,
    /// "5h N% · 7d M%".
    pub summary: Option<String>,
    /// "Usage…" while the first fetch runs, "Usage —" without data.
    pub placeholder: Option<&'static str>,
}

pub fn usage_button(state: &UsageState) -> UsageButton {
    let detail = state.detail();
    let usage = detail.and_then(|d| d.usage.as_ref());
    let account = detail.and_then(|d| d.account.as_ref());
    let email = account.and_then(|a| a.email.as_deref()).filter(|e| !e.is_empty());
    let pct = |w: &Option<UsageWindow>| w.as_ref().map_or(0., |w| js_round(w.utilization));
    UsageButton {
        plan: plan_label(account.and_then(|a| a.subscription_type.as_deref())),
        email: email.map(|e| short_email(e, 24)),
        tooltip: email.map_or_else(|| "Subscription usage".to_string(), |e| format!("Subscription usage — {e}")),
        dot: usage.map(|u| level(peak_util(Some(u)))),
        summary: usage.map(|u| format!("5h {}% · 7d {}%", js_number(pct(&u.five_hour)), js_number(pct(&u.seven_day)))),
        placeholder: match (usage, state) {
            (Some(_), _) => None,
            (None, UsageState::Loading) => Some("Usage…"),
            (None, _) => Some("Usage —"),
        },
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct UsageRow {
    pub label: &'static str,
    /// 0–100.
    pub pct: i64,
    pub level: &'static str,
    pub resets: String,
}

/// The popover (STATUS-005 / ACCT-005).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct UsagePopover {
    pub title: &'static str,
    pub email: Option<String>,
    pub rows: Vec<UsageRow>,
    /// "Extra usage" credits ("12.5 USD") when above zero.
    pub extra: Option<String>,
    /// "Usage data unavailable." without numbers.
    pub empty: Option<&'static str>,
}

pub fn usage_popover(state: &UsageState, now_ms: f64) -> UsagePopover {
    let detail = state.detail();
    let usage = detail.and_then(|d| d.usage.as_ref());
    let email = detail.and_then(|d| d.account.as_ref()).and_then(|a| a.email.clone()).filter(|e| !e.is_empty());
    let rows = usage
        .map(|u| {
            [
                ("Session (5h)", &u.five_hour),
                ("Weekly (7d)", &u.seven_day),
                ("Weekly Opus", &u.seven_day_opus),
                ("Weekly Sonnet", &u.seven_day_sonnet),
            ]
            .into_iter()
            .filter_map(|(label, w)| {
                let w = w.as_ref()?;
                let pct = js_round(w.utilization).clamp(0., 100.);
                Some(UsageRow { label, pct: pct as i64, level: level(pct), resets: fmt_resets(w.resets_at.as_deref(), now_ms) })
            })
            .collect()
        })
        .unwrap_or_default();
    let extra = usage
        .and_then(|u| u.extra_usage.as_ref())
        .filter(|x| x.used_credits > 0.)
        .map(|x| format!("{} {}", js_number(x.used_credits), x.currency));
    UsagePopover { title: "Subscription usage", email, rows, extra, empty: usage.is_none().then_some("Usage data unavailable.") }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct UsageToast {
    /// "warn" (50 %) or "danger" (75 %).
    pub kind: &'static str,
    pub text: String,
}

/// ACCT-007 / STATUS-006: each login's band last seen (usageKey → 0 / 50 / 75).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct UsageWarnings {
    pub warned: BTreeMap<String, u32>,
}

const THRESHOLDS: [u32; 2] = [75, 50];

impl UsageWarnings {
    /// One pass over the store (`byKey` in its order): a toast for each login
    /// whose peak first reaches a higher band; falling below re-arms it.
    pub fn check<'a>(&mut self, by_key: impl IntoIterator<Item = (&'a str, Option<&'a UsageDetail>)>) -> Vec<UsageToast> {
        let mut out = Vec::new();
        for (key, detail) in by_key {
            let Some(usage) = detail.and_then(|d| d.usage.as_ref()) else { continue };
            let pct = js_round(peak_util(Some(usage)));
            let crossed = THRESHOLDS.into_iter().find(|&t| pct >= t as f64).unwrap_or(0);
            let prev = self.warned.insert(key.to_string(), crossed).unwrap_or(0);
            if crossed <= prev {
                continue;
            }
            let host = key.split('#').next().unwrap_or("");
            let email = if key.contains('#') { detail.and_then(|d| d.account.as_ref()).and_then(|a| a.email.as_deref()) } else { None };
            let email = email.filter(|e| !e.is_empty());
            let who = format!(
                "Claude usage{}{}",
                email.map(|e| format!(" for {e}")).unwrap_or_default(),
                if host.is_empty() { String::new() } else { format!(" on {host}") }
            );
            let label = peak_window_label(Some(usage)).map(|l| format!(" of the {l} limit")).unwrap_or_default();
            out.push(UsageToast {
                kind: if crossed >= 75 { "danger" } else { "warn" },
                text: format!("{who} has reached {}%{label}.", js_number(pct)),
            });
        }
        out
    }
}

/// ACCT-006 (`usageTargets`): the local login, each remote host's own login,
/// then every (host, account) a session runs on — once each, in that order.
pub fn poll_targets<'a>(
    remote_hosts: &[String],
    sessions: impl IntoIterator<Item = (Option<&'a str>, Option<&'a str>)>,
) -> Vec<UsageTarget> {
    let mut out: Vec<UsageTarget> = Vec::new();
    let mut add = |host: Option<&str>, account: Option<&str>| {
        let t = UsageTarget { host: host.map(str::to_string), account_id: account.map(str::to_string) };
        if !out.iter().any(|o| o.key() == t.key()) {
            out.push(t);
        }
    };
    add(None, None);
    for h in remote_hosts {
        add(Some(h), None);
    }
    for (host, account) in sessions {
        if let Some(a) = account.filter(|a| !a.is_empty()) {
            add(host, Some(a));
        }
    }
    out
}

/// Usage is polled once at start and then every 5 minutes (ACCT-006).
pub const POLL_MS: u64 = 5 * 60 * 1000;

// ── ACCT-003: the sign-in dialog ─────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LoginTexts {
    pub title: String,
    pub detail: String,
    pub placeholder: &'static str,
}

pub fn login_dialog(host: Option<&str>, account_name: &str) -> LoginTexts {
    let on = host.map(|h| format!(" on {h}")).unwrap_or_default();
    let link = if host.is_some() { ", or gives you a link to open" } else { "" };
    LoginTexts {
        title: format!("Sign in: {account_name}"),
        detail: format!(
            "Claude's login runs below{on}. Sign in with the Claude account this should use — it opens your browser{link}. If the page shows a code, paste it in the box below the terminal and press Send. When it says you're logged in, close this."
        ),
        placeholder: "Paste the code from the sign-in page",
    }
}

/// JS `\s` plus the C0 controls and DEL (`loginCodeInput`'s character class).
fn code_junk(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}' || (c as u32) < 0x20 || c == '\u{7f}'
}

/// `loginCodeInput`: what to type into the login for a pasted code — the code
/// without bracketed-paste markers, spaces, line breaks and control characters,
/// plus the CR a raw-mode terminal sends for Enter; None when nothing is left.
pub fn login_code_input(raw: &str) -> Option<String> {
    let cleaned = raw.replace("\x1b[200~", "").replace("\x1b[201~", "");
    let code: String = cleaned.chars().filter(|&c| !code_junk(c)).collect();
    (!code.is_empty()).then(|| format!("{code}\r"))
}

/// `looksLikeLoginCode`: Claude's code is `<code>#<state>`.
pub fn looks_like_login_code(raw: &str) -> bool {
    let Some(input) = login_code_input(raw) else { return false };
    let parts: Vec<&str> = input[..input.len() - 1].split('#').collect();
    parts.len() == 2 && !parts[0].is_empty() && !parts[1].is_empty()
}

pub const CODE_HINT: &str = "That doesn't look like the whole code — copy all of it (it has a # in the middle).";
pub const CODE_SENT: &str = "Sent. The terminal says whether it worked.";

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeState {
    pub hint: Option<&'static str>,
    pub can_send: bool,
    pub input: Option<String>,
}

/// The line under the code field and whether Send works (`started` = the
/// terminal is running).
pub fn login_code_state(code: &str, sent: bool, started: bool) -> CodeState {
    let input = login_code_input(code);
    let hint = if !code.trim().is_empty() && !looks_like_login_code(code) {
        Some(CODE_HINT)
    } else if sent {
        Some(CODE_SENT)
    } else {
        None
    };
    CodeState { hint, can_send: started && input.is_some(), input }
}

// ── ACCT-002: "Add account…" ─────────────────────────────────────────────────

pub const ADD_PLACEHOLDER: &str = "Account name, e.g. Work";
pub const TOO_OLD: &str = "This host's Agent Studio engine is too old for Claude accounts. Reconnect it to update the engine.";

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddAccount {
    pub can_add: bool,
    pub name: String,
}

pub fn add_account(name: &str) -> AddAccount {
    let n = name.trim();
    AddAccount { can_add: !n.is_empty(), name: n.to_string() }
}

/// What an account call's error shows: an engine without accounts says so.
pub fn account_error(message: &str) -> String {
    if message.to_lowercase().contains("unknown command") {
        return TOO_OLD.to_string();
    }
    crate::agents::ipc_error(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn js_numbers() {
        assert_eq!(js_number(3.), "3");
        assert_eq!(js_number(12.5), "12.5");
        assert_eq!(js_number(-0.), "0");
        assert_eq!(js_round(2.5), 3.);
        assert_eq!(js_round(-2.5), -2.);
    }

    #[test]
    fn short_email_keeps_whole_characters() {
        // Vietnamese and an emoji: never a broken character.
        let e = "tiếng.việt.người.dùng🚀@example.com";
        let s = short_email(e, 24);
        assert!(s.ends_with("…@example.com"), "{s}");
        assert_eq!(s.chars().count(), 24);
    }
}
