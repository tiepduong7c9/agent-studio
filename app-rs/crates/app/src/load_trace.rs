//! Always-on timing of a session open, logged as two lines on stderr (the app
//! log when launched from the `.app`), for problem reports:
//!
//! ```text
//! [load] 1a2b3c4d replay · 4,812 events 61.2 MB → 2,410 rows · snapshot 1.92 s (engine 1.92 s, transfer 0.1 ms, 2 KB, decode 0.1 ms) · replay +1.92…+9.80 s · ui behind ≤ 12 ms · app 310 ms (model 40, rows 180: markdown 60 cards 90, other 90)
//! [load] 1a2b3c4d first paint +1.95 s · settled +9.84 s · highlight 14 blocks 6.1 ms · 3 images · files 12 ms
//! ```
//!
//! - **snapshot**: `snapshot` request → reply. `engine` is until the reply's
//!   first bytes arrived (the engine's time: on a suspended session it starts
//!   the adapter first), `transfer` until the last, `decode` the wire + JSON
//!   decoding. Size of the reply.
//! - **replay** (`snapshot.loading`: the engine resumed the session and the
//!   adapter replays the conversation as live events): when the first and
//!   last replayed events reached the socket, counted from the open. `ui
//!   behind`: the most a replayed event waited between the socket and the UI.
//! - **app**: UI-thread time for the open: the thread model, the rows
//!   (markdown + file links, tool cards) and the rest of the per-update work.
//! - **first paint**: the first frame with rows; **settled**: the first frame
//!   after the load in which no visible code block or image was still pending.
//!   `files`: linking file paths in all rows once the project index arrives.
//!
//! Times are from the open (click). Pure bookkeeping: the workspace and the
//! thread view feed it, the thread view's paint pass finishes it.

use std::time::{Duration, Instant};

/// A finished open (see [`LoadTrace::summary`]); read by the load probe.
#[derive(Clone, Debug)]
#[cfg_attr(not(feature = "screenshot"), allow(dead_code))]
pub struct LoadSummary {
    pub replay: bool,
    pub events: usize,
    pub rows: usize,
    /// UI-thread time spent on the open.
    pub app: Duration,
    /// The most an event waited for the UI thread.
    pub behind: Duration,
    /// Engine's last byte → settled frame.
    pub tail: Duration,
    pub lines: [String; 2],
}

#[derive(Debug)]
pub struct LoadTrace {
    pub sid: String,
    pub started: Instant,
    bytes_at_start: u64,
    pub bytes_now: u64,
    snapshot: Option<engine_client::api::SnapshotTiming>,
    snapshot_events: usize,
    pub snapshot_done: bool,
    /// The snapshot said `loading`: the conversation replays as live events.
    pub replay: bool,
    pub replay_done: bool,
    replay_events: usize,
    first_rx: Option<Instant>,
    last_rx: Option<Instant>,
    max_behind: Duration,
    pub model: Duration,
    pub markdown: Duration,
    pub cards: Duration,
    pub rows_total: Duration,
    /// Whole UI-thread handling of the open's messages (model and rows included).
    pub handled: Duration,
    pub files: Duration,
    pub rows: usize,
    first_paint: Option<Instant>,
    hl_at_start: (usize, Duration),
    images_at_start: usize,
}

/// `1.23 s`, `45 ms`, `0.4 ms`.
pub fn fmt_dur(d: Duration) -> String {
    let ms = d.as_secs_f64() * 1000.;
    if ms >= 1000. {
        format!("{:.2} s", ms / 1000.)
    } else if ms >= 10. {
        format!("{ms:.0} ms")
    } else {
        format!("{ms:.1} ms")
    }
}

fn fmt_ms(d: Duration) -> String {
    format!("{:.0}", d.as_secs_f64() * 1000.)
}

pub fn fmt_bytes(b: u64) -> String {
    if b >= 1 << 20 {
        format!("{:.1} MB", b as f64 / (1u64 << 20) as f64)
    } else if b >= 1 << 10 {
        format!("{} KB", b >> 10)
    } else {
        format!("{b} B")
    }
}

fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

impl LoadTrace {
    pub fn new(sid: &str, bytes_at_start: u64, hl: (usize, Duration), images: usize) -> Self {
        LoadTrace {
            sid: sid.chars().take(8).collect(),
            started: Instant::now(),
            bytes_at_start,
            bytes_now: bytes_at_start,
            snapshot: None,
            snapshot_events: 0,
            snapshot_done: false,
            replay: false,
            replay_done: false,
            replay_events: 0,
            first_rx: None,
            last_rx: None,
            max_behind: Duration::ZERO,
            model: Duration::ZERO,
            markdown: Duration::ZERO,
            cards: Duration::ZERO,
            rows_total: Duration::ZERO,
            handled: Duration::ZERO,
            files: Duration::ZERO,
            rows: 0,
            first_paint: None,
            hl_at_start: hl,
            images_at_start: images,
        }
    }

    pub fn snapshot(&mut self, t: engine_client::api::SnapshotTiming, events: usize, loading: bool) {
        self.snapshot = Some(t);
        self.snapshot_events = events;
        self.snapshot_done = true;
        self.replay = loading;
    }

    /// A live event of this session reached the socket at `rx` and the UI now.
    pub fn event(&mut self, rx: Instant, thread_event: bool) {
        self.max_behind = self.max_behind.max(rx.elapsed());
        if self.replay && !self.replay_done && thread_event {
            self.replay_events += 1;
            self.first_rx.get_or_insert(rx);
            self.last_rx = Some(rx);
        }
    }

    /// Whether the open is complete (the snapshot is in, and a replay ended).
    pub fn loaded(&self) -> bool {
        self.snapshot_done && (!self.replay || self.replay_done)
    }

    /// Paint pass: the first frame with rows.
    pub fn painted(&mut self) {
        if self.first_paint.is_none() && self.rows > 0 {
            self.first_paint = Some(Instant::now());
        }
    }

    fn at(&self, t: Instant) -> String {
        format!("+{}", fmt_dur(t.saturating_duration_since(self.started)))
    }

    /// The two log lines, at the settled frame. `hl`/`images`: the counters now.
    pub fn lines(&self, hl: (usize, Duration), images: usize) -> [String; 2] {
        let events = self.snapshot_events + self.replay_events;
        let bytes = self.bytes_now.saturating_sub(self.bytes_at_start);
        let mut a = format!(
            "[load] {} {} · {} events {} → {} rows",
            self.sid,
            if self.replay { "replay" } else { "snapshot" },
            thousands(events),
            fmt_bytes(bytes),
            thousands(self.rows)
        );
        if let Some(t) = &self.snapshot {
            a += &format!(
                " · snapshot {} (engine {}, transfer {}, {}, decode {})",
                fmt_dur(t.call.engine() + t.call.transfer()),
                fmt_dur(t.call.engine()),
                fmt_dur(t.call.transfer()),
                fmt_bytes(t.bytes() as u64),
                fmt_dur(t.decode())
            );
        }
        if let (Some(f), Some(l)) = (self.first_rx, self.last_rx) {
            a += &format!(" · replay {}…{}", self.at(f), self.at(l));
        }
        a += &format!(" · ui behind ≤ {}", fmt_dur(self.max_behind));
        let app = self.app_time().saturating_sub(self.files);
        let row_other = self.rows_total.saturating_sub(self.markdown + self.cards);
        let other = app.saturating_sub(self.model + self.rows_total);
        a += &format!(
            " · app {} (model {}, rows {}: markdown {} cards {} rest {}, other {})",
            fmt_dur(app),
            fmt_ms(self.model),
            fmt_ms(self.rows_total),
            fmt_ms(self.markdown),
            fmt_ms(self.cards),
            fmt_ms(row_other),
            fmt_ms(other)
        );
        let now = Instant::now();
        let b = format!(
            "[load] {} first paint {} · settled {} · highlight {} blocks {} · {} images · files {}",
            self.sid,
            self.first_paint.map_or("–".into(), |t| self.at(t)),
            self.at(now),
            hl.0.saturating_sub(self.hl_at_start.0),
            fmt_dur(hl.1.saturating_sub(self.hl_at_start.1)),
            images.saturating_sub(self.images_at_start),
            fmt_dur(self.files)
        );
        [a, b]
    }

    /// The numbers a finished open is judged by (load probe).
    pub fn summary(&self, lines: [String; 2]) -> LoadSummary {
        LoadSummary {
            replay: self.replay,
            events: self.snapshot_events + self.replay_events,
            rows: self.rows,
            app: self.app_time(),
            behind: self.max_behind,
            // How long the app took after the engine's last byte (the replay's
            // last event, or the snapshot reply) until the rows were all painted.
            tail: self.last_rx.or(self.snapshot.and_then(|s| s.call.frame.map(|f| f.complete))).map_or(Duration::ZERO, |t| t.elapsed()),
            lines,
        }
    }

    /// UI-thread time for the open's messages (model, rows and the rest), plus
    /// linking file paths.
    pub fn app_time(&self) -> Duration {
        self.handled.max(self.model + self.rows_total) + self.files
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(fmt_dur(Duration::from_micros(400)), "0.4 ms");
        assert_eq!(fmt_dur(Duration::from_millis(45)), "45 ms");
        assert_eq!(fmt_dur(Duration::from_millis(1234)), "1.23 s");
        assert_eq!(fmt_bytes(512), "512 B");
        assert_eq!(fmt_bytes(2048), "2 KB");
        assert_eq!(fmt_bytes(3 << 20), "3.0 MB");
        assert_eq!(thousands(1234567), "1,234,567");
        assert_eq!(thousands(12), "12");
    }

    #[test]
    fn replay_counts_only_until_done() {
        let mut t = LoadTrace::new("0123456789", 100, (0, Duration::ZERO), 0);
        assert_eq!(t.sid, "01234567");
        assert!(!t.loaded());
        let call = engine_client::client::CallTiming { sent: Instant::now(), frame: None };
        t.snapshot(engine_client::api::SnapshotTiming { call, convert: Duration::ZERO }, 0, true);
        assert!(!t.loaded());
        t.event(Instant::now(), true);
        t.event(Instant::now(), false);
        t.replay_done = true;
        t.event(Instant::now(), true);
        assert!(t.loaded());
        t.rows = 3;
        t.bytes_now = 2148;
        let [a, b] = t.lines((2, Duration::from_millis(3)), 1);
        assert!(a.starts_with("[load] 01234567 replay · 1 events 2 KB → 3 rows · snapshot"), "{a}");
        assert!(a.contains(" · replay +"), "{a}");
        assert!(b.contains("highlight 2 blocks 3.0 ms · 1 images"), "{b}");
    }
}
