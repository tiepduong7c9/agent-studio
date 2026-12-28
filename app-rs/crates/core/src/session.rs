//! Sessions as the app shows them: `SessionMeta` (ENGINE-PROTOCOL §5), the
//! display helpers of `session-format.ts` (`sessionActivity`, `relTime`,
//! `projectLabel`, `hostLabel`; fixture `session-format.json`), the title-bar
//! pill status and lane (`TitleBar.tsx sessionStatus`, `needs-you.ts laneOf`),
//! and the connection state behind the "Connection lost" banner with its
//! reconnect backoff (`acp-ipc.ts`, `App.tsx onEngineStatus`). Fixture:
//! `title-bar.json`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionMeta {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub title_locked: Option<bool>,
    pub cwd: String,
    /// The SSH host (`user@host`) for a remote session; None = local.
    #[serde(default)]
    pub host: Option<String>,
    pub status: String,
    #[serde(default)]
    pub claude_status: Option<String>,
    /// Armed wake-ups (`{loop?, crons?}`); only its presence matters here.
    #[serde(default)]
    pub schedule: Option<Value>,
    #[serde(default)]
    pub acp_session_id: Option<String>,
    pub created_at: String,
    #[serde(default)]
    pub last_attached_at: Option<String>,
    #[serde(default)]
    pub controller: Option<bool>,
    #[serde(default)]
    pub agent_id: Option<String>,
    #[serde(default)]
    pub agent_task: Option<String>,
    #[serde(default)]
    pub account_id: Option<String>,
}

/// `normRoot`: trailing slashes off (but keep "/").
pub fn norm_root(p: &str) -> &str {
    let t = p.trim_end_matches('/');
    if t.is_empty() {
        "/"
    } else {
        t
    }
}

/// `projectLabel`: the folder basename of a cwd.
pub fn project_label(cwd: &str) -> String {
    norm_root(cwd).rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or(cwd).to_string()
}

/// `hostLabel`: the hostname of `user@host`, "local" for None.
pub fn host_label(host: Option<&str>) -> String {
    match host {
        Some(h) if !h.is_empty() => h.rsplit('@').next().unwrap_or(h).to_string(),
        _ => "local".into(),
    }
}

/// `Date.parse` for the engine's ISO timestamps (`2026-12-27T10:00:00.000Z`,
/// also `±hh:mm` offsets and no fraction). None = NaN.
pub fn parse_iso_ms(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    let num = |r: std::ops::Range<usize>| -> Option<i64> { s.get(r)?.parse().ok() };
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || !matches!(b[10], b'T' | b't' | b' ') || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let (y, mo, d, h, mi, sec) = (num(0..4)?, num(5..7)?, num(8..10)?, num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || sec > 60 {
        return None;
    }
    let mut i = 19;
    let mut ms = 0.0;
    if b.get(i) == Some(&b'.') {
        let start = i + 1;
        i = start;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        let frac = s.get(start..i)?;
        if frac.is_empty() {
            return None;
        }
        ms = format!("0.{frac}").parse::<f64>().ok()? * 1000.0;
        ms = ms.trunc();
    }
    let offset_min = match s.get(i..) {
        Some("Z" | "z") => 0,
        // Bytes, not str slices: a non-ASCII char in the offset must not panic.
        Some(rest) if rest.len() == 6 && (rest.starts_with('+') || rest.starts_with('-')) && rest.as_bytes()[3] == b':' => {
            let sign = if rest.starts_with('-') { -1 } else { 1 };
            sign * (rest.get(1..3)?.parse::<i64>().ok()? * 60 + rest.get(4..6)?.parse::<i64>().ok()?)
        }
        _ => return None,
    };
    // Days from the civil date (Howard Hinnant's algorithm).
    let (yy, mm) = if mo <= 2 { (y - 1, mo + 9) } else { (y, mo - 3) };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let doy = (153 * mm + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + h * 3600 + mi * 60 + sec - offset_min * 60;
    Some(secs as f64 * 1000.0 + ms)
}

/// `sessionActivity`: last attach, else creation (epoch ms; None = NaN).
pub fn session_activity(s: &SessionMeta) -> Option<f64> {
    let t = s.last_attached_at.as_deref().filter(|t| !t.is_empty()).unwrap_or(&s.created_at);
    parse_iso_ms(t)
}

/// `relTime`: "now" / "5m" / "3h" / "2d"; empty for a missing time.
pub fn rel_time(ms: Option<f64>, now_ms: f64) -> String {
    let Some(ms) = ms.filter(|m| *m != 0.0 && !m.is_nan()) else { return String::new() };
    let m = ((now_ms - ms) / 60_000.0).floor();
    if m < 1.0 {
        return "now".into();
    }
    if m < 60.0 {
        return format!("{m}m");
    }
    let h = (m / 60.0).floor();
    if h < 24.0 {
        return format!("{h}h");
    }
    format!("{}d", (h / 24.0).floor())
}

/// `Math.round`: halves round up (towards +∞).
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// `untilLabel`: "in 5m" / "in 3h" / "in 2d" / "now" for a future time; empty
/// without one (None, 0).
pub fn until_label(at: Option<f64>, now_ms: f64) -> String {
    let Some(at) = at.filter(|a| *a != 0.0 && !a.is_nan()) else { return String::new() };
    let m = js_round((at - now_ms) / 60_000.0);
    if m <= 0.0 {
        return "now".into();
    }
    if m < 60.0 {
        return format!("in {m}m");
    }
    let h = js_round(m / 60.0);
    if h < 24.0 {
        format!("in {h}h")
    } else {
        format!("in {}d", js_round(h / 24.0))
    }
}

/// A JS truthy number field (`loop.at`, `cron.at`).
fn at_of(v: &Value) -> Option<f64> {
    v.get("at").and_then(Value::as_f64).filter(|a| *a != 0.0 && !a.is_nan())
}

fn truthy_str<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

fn crons(schedule: &Value) -> &[Value] {
    schedule.get("crons").and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn has_loop(schedule: &Value) -> bool {
    schedule.get("loop").is_some_and(|l| !l.is_null())
}

/// `scheduleLabel`: what a session has armed, one line each (tooltips).
pub fn schedule_label(schedule: &Value, now_ms: f64) -> String {
    let mut parts = Vec::new();
    if has_loop(schedule) {
        let l = &schedule["loop"];
        let when = until_label(at_of(l), now_ms);
        let mut s = "Looping".to_string();
        if !when.is_empty() {
            s += &format!(" — next check {when}");
        }
        if let Some(r) = truthy_str(l, "reason") {
            s += &format!(": {r}");
        }
        parts.push(s);
    }
    for c in crons(schedule) {
        let recurring = c.get("recurring").and_then(Value::as_bool).unwrap_or(false);
        let sched = c.get("schedule").and_then(Value::as_str).unwrap_or("");
        let when = if recurring {
            sched.to_string()
        } else {
            let u = until_label(at_of(c), now_ms);
            if u.is_empty() {
                sched.to_string()
            } else {
                u
            }
        };
        let mut s = format!("{} {when}", if recurring { "Scheduled" } else { "Reminder" });
        if let Some(p) = truthy_str(c, "prompt") {
            s += &format!(": {p}");
        }
        parts.push(s);
    }
    parts.join("\n")
}

/// `scheduleShort`: "Looping · next in 5m" / "Scheduled · next in 2h".
pub fn schedule_short(schedule: &Value, now_ms: f64) -> String {
    let lp = has_loop(schedule);
    let times = lp.then(|| at_of(&schedule["loop"])).flatten().into_iter().chain(crons(schedule).iter().filter_map(at_of));
    let soonest = times.fold(None, |m: Option<f64>, t| Some(m.map_or(t, |m| m.min(t))));
    let when = until_label(soonest, now_ms);
    let head = if lp { "Looping" } else { "Scheduled" };
    if when.is_empty() {
        head.to_string()
    } else {
        format!("{head} · next {when}")
    }
}

/// A session with something armed (`schedule` present).
pub fn is_scheduled(s: &SessionMeta) -> bool {
    s.schedule.as_ref().is_some_and(|v| !v.is_null())
}

pub fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Lane {
    Needs,
    Running,
    Scheduled,
    Idle,
}

/// `laneOf` (needs-you.ts): the pill's dot colour.
pub fn lane_of(s: &SessionMeta, done: bool, seen_exited: bool) -> Lane {
    if s.claude_status.as_deref() == Some("waiting") {
        return Lane::Needs;
    }
    if s.agent_task.as_deref().is_none_or(str::is_empty) && (done || (s.status == "exited" && !seen_exited)) {
        return Lane::Needs;
    }
    if s.claude_status.as_deref() == Some("working") {
        return Lane::Running;
    }
    if s.schedule.as_ref().is_some_and(|v| !v.is_null()) {
        return Lane::Scheduled;
    }
    Lane::Idle
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PillStatus {
    /// `needs` | `running` | `scheduled` | `idle` (colour class).
    pub cls: &'static str,
    pub text: String,
}

/// `sessionStatus` (TitleBar.tsx).
pub fn session_status(s: &SessionMeta, done: bool, now_ms: f64) -> PillStatus {
    let p = |cls, text: &str| PillStatus { cls, text: text.to_string() };
    if s.status == "exited" {
        return p("needs", "exited");
    }
    match s.claude_status.as_deref() {
        Some("waiting") => return p("needs", "needs you"),
        Some("working") => return p("running", "running"),
        _ => {}
    }
    if done {
        return p("needs", "done");
    }
    if s.schedule.as_ref().is_some_and(|v| !v.is_null()) {
        return p("scheduled", "scheduled");
    }
    let t = rel_time(session_activity(s), now_ms);
    let word = if s.status == "suspended" { "suspended" } else { "idle" };
    PillStatus { cls: "idle", text: if t.is_empty() { word.to_string() } else { format!("{word} · {t}") } }
}

/// The pill while a session action runs: "restarting…" / "generating title…".
pub fn pill_status(s: &SessionMeta, done: bool, busy: Option<&str>, now_ms: f64) -> PillStatus {
    match busy {
        Some(b) => PillStatus { cls: "idle", text: format!("{b}…") },
        None => session_status(s, done, now_ms),
    }
}

/// A host's transport health (`EngineStatus`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EngineStatus {
    #[default]
    Connected,
    /// Dropped; retrying with backoff.
    Reconnecting,
    /// Gave up after the last attempt.
    Lost,
}

/// `onEngineStatus({connected, permanent})`.
pub fn engine_status(connected: bool, permanent: bool) -> EngineStatus {
    if connected {
        EngineStatus::Connected
    } else if permanent {
        EngineStatus::Lost
    } else {
        EngineStatus::Reconnecting
    }
}

/// CHAT-005: the banner over the thread (None = no banner).
pub fn connection_banner(status: EngineStatus) -> Option<&'static str> {
    match status {
        EngineStatus::Connected => None,
        EngineStatus::Lost => Some("Connection lost."),
        EngineStatus::Reconnecting => Some("Connection lost — reconnecting…"),
    }
}

/// `acp-ipc.ts reconnect()`: waits before attempt n (plus 0–400 ms jitter).
pub const RECONNECT_DELAYS_MS: [u64; 5] = [500, 1000, 2000, 4000, 8000];
pub const MAX_RECONNECT_ATTEMPTS: u32 = 10;
pub const RECONNECT_JITTER_MS: u64 = 400;

pub fn reconnect_delay_ms(attempt: u32) -> u64 {
    RECONNECT_DELAYS_MS[(attempt as usize).min(RECONNECT_DELAYS_MS.len() - 1)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_parse() {
        assert_eq!(parse_iso_ms("1970-01-01T00:00:00.000Z"), Some(0.0));
        assert_eq!(parse_iso_ms("2026-12-27T00:00:00Z"), Some(1_798_329_600_000.0));
        assert_eq!(parse_iso_ms("2026-12-27T01:00:00.5+01:00"), Some(1_798_329_600_500.0));
        assert_eq!(parse_iso_ms("nope"), None);
        assert_eq!(parse_iso_ms("2026-13-01T00:00:00Z"), None);
    }
}
