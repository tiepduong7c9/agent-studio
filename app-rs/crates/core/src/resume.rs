//! The /resume command (CMD-005, CMD-006): matching what was typed against
//! the session's past conversations, and the picker's row labels. Port of
//! `src/renderer/src/resume-command.ts`; checked against
//! `docs/rewrite/fixtures/resume-command.json`. (`parse_resume` lives in
//! `composer`.)

pub use crate::composer::parse_resume;

/// The fields of a past conversation the picker uses (`AcpConversation`).
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeEntry {
    pub session_id: String,
    #[serde(default)]
    pub title: Option<String>,
    /// Epoch milliseconds.
    pub mtime: f64,
    #[serde(default)]
    pub size: Option<f64>,
    #[serde(default)]
    pub prompts: Option<f64>,
}

/// Most rows the picker lists; typing narrows it down.
pub const RESUME_MAX_ROWS: usize = 100;

/// Conversations whose title or id contains every word of `query`, newest first.
pub fn filter_conversations<'a>(list: &'a [ResumeEntry], query: &str) -> Vec<&'a ResumeEntry> {
    let q = query.to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    let mut out: Vec<&ResumeEntry> = list
        .iter()
        .filter(|c| {
            let hay = format!("{} {}", c.title.as_deref().unwrap_or(""), c.session_id).to_lowercase();
            words.iter().all(|w| hay.contains(w))
        })
        .collect();
    out.sort_by(|a, b| b.mtime.partial_cmp(&a.mtime).unwrap_or(std::cmp::Ordering::Equal));
    out
}

/// The conversation `/resume <arg>` names directly: an exact id, or an id
/// prefix only one conversation has.
pub fn resolve_resume_id<'a>(list: &'a [ResumeEntry], arg: &str) -> Option<&'a ResumeEntry> {
    let a = arg.trim().to_lowercase();
    if a.is_empty() {
        return None;
    }
    if let Some(exact) = list.iter().find(|c| c.session_id.to_lowercase() == a) {
        return Some(exact);
    }
    let mut by_prefix = list.iter().filter(|c| c.session_id.to_lowercase().starts_with(&a));
    match (by_prefix.next(), by_prefix.next()) {
        (Some(one), None) => Some(one),
        _ => None,
    }
}

/// A full UUID-shaped id (resumable even when not listed).
pub fn is_session_id(arg: &str) -> bool {
    let parts: Vec<&str> = arg.trim().split('-').collect();
    parts.len() == 5 && parts.iter().zip([8, 4, 4, 4, 12]).all(|(p, n)| p.len() == n && p.chars().all(|c| c.is_ascii_hexdigit()))
}

/// "just now", "5m ago", "3h ago", "2d ago", else a short date ("Nov 3, 2026", UTC).
pub fn time_ago(ms: f64, now: f64) -> String {
    let s = ((now - ms) / 1000.0).round().max(0.0) as i64;
    if s < 60 {
        return "just now".into();
    }
    let m = s / 60;
    if m < 60 {
        return format!("{m}m ago");
    }
    let h = m / 60;
    if h < 24 {
        return format!("{h}h ago");
    }
    let d = h / 24;
    if d < 30 {
        return format!("{d}d ago");
    }
    short_date(ms)
}

fn short_date(ms: f64) -> String {
    // Civil date from days since the epoch (Howard Hinnant's algorithm).
    let z = (ms / 86_400_000.0).floor() as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{} {day}, {year}", MONTHS[(month - 1) as usize])
}

/// The picker row's secondary text: "3h ago · 12 prompts · 1.4 MB".
pub fn resume_detail(c: &ResumeEntry, now: f64) -> String {
    let mut parts = vec![time_ago(c.mtime, now)];
    if let Some(p) = c.prompts {
        parts.push(format!("{p} prompt{}", if p == 1.0 { "" } else { "s" }));
    }
    if let Some(s) = c.size {
        parts.push(format_size(s));
    }
    parts.join(" · ")
}

pub fn format_size(bytes: f64) -> String {
    if bytes < 1024.0 {
        format!("{bytes} B")
    } else if bytes < 1024.0 * 1024.0 {
        format!("{} KB", (bytes / 1024.0).round())
    } else {
        // JS toFixed(1) rounds halves up (3.25 → "3.3"); Rust's {:.1} rounds to even.
        format!("{:.1} MB", (bytes / (1024.0 * 1024.0) * 10.0).round() / 10.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_dates() {
        // 2026-11-03T12:00:00Z
        assert_eq!(time_ago(1_793_707_200_000.0, 1_798_200_000_000.0), "Nov 3, 2026");
        assert_eq!(short_date(0.0), "Jan 1, 1970");
        assert_eq!(short_date(951_782_400_000.0), "Feb 29, 2000");
    }
}
