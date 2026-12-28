//! `AGENT_STUDIO_PROBE=load` with `AGENT_STUDIO_DEMO=resume` (no `--demo`):
//! the first open of a long suspended session — the engine resumes it and the
//! adapter replays ~4,600 events (~2,600 rows, ~20 MB: long outputs, 130 KB
//! logs, diffs, images, code, non-ASCII) — then a re-open from the engine's
//! in-memory history (the snapshot path). Checks what the open shows (every
//! item once, in order, the same as a fresh build from the engine's history;
//! following the end; selection; streaming afterwards) and, in a release
//! build, that the app's own share of the load stays within budget:
//!
//! - `app`: UI-thread time spent on the open (model, rows, the rest),
//! - `tail`: from the engine's last byte to the settled frame,
//! - `behind`: the most an event waited for the UI thread.
//!
//! Engine and transfer time are reported (the `[load]` lines), not judged.
//! Debug builds print the budgets as INFO only.

use super::P;
use crate::load_trace::{fmt_dur, LoadSummary};
use crate::workspace::{resume_demo_rounds, RESUME_SESSION, SMALL_SESSION};
use gpui::AsyncApp;
use std::time::Duration;
use studio_core::thread::build_thread;

/// Release-build budgets for the 500-round resume demo (README "Session
/// load"), Apple Silicon MacBook, 2026-12-28. Measured after the fix: replay
/// app 62–66 ms, tail 14–57 ms, behind 6–23 ms; snapshot app 27–30 ms, tail
/// 55–68 ms. Before (one update per event, basename index per update): replay
/// app 1.10 s, behind 1.01 s, tail ~1.0 s — far over these.
const REPLAY_APP: Duration = Duration::from_millis(250);
const REPLAY_TAIL: Duration = Duration::from_millis(300);
const REPLAY_BEHIND: Duration = Duration::from_millis(250);
const SNAPSHOT_APP: Duration = Duration::from_millis(150);
const SNAPSHOT_TAIL: Duration = Duration::from_millis(300);
/// A wait for the UI thread this long is the OS not scheduling it (see `latency`).
const UNSCHEDULED: Duration = Duration::from_secs(2);
/// The engine's history cap (ENGINE-PROTOCOL §5.2).
const HISTORY_CAP: usize = 5000;

impl P {
    /// Wait (up to `secs`) for the open just started to finish.
    async fn load_done(&mut self, cx: &mut AsyncApp, what: &str, secs: u64) -> Option<LoadSummary> {
        let tv = cx.update(|cx| self.ws.read(cx).probe_thread_view());
        for _ in 0..secs * 10 {
            if let Some(s) = cx.update(|cx| tv.update(cx, |tv, _| tv.take_last_load())) {
                self.check(&format!("{what}: load finished ({} rows, {} events)", s.rows, s.events), true, "");
                for l in &s.lines {
                    eprintln!("[probe] {l}");
                }
                return Some(s);
            }
            self.wait(cx, 100).await;
        }
        self.check(&format!("{what}: load finished"), false, "no [load] line");
        None
    }

    fn budget(&mut self, what: &str, got: Duration, max: Duration) {
        let line = format!("{what} {} (budget {})", fmt_dur(got), fmt_dur(max));
        if cfg!(debug_assertions) {
            eprintln!("[probe] INFO {line} — debug build, not judged");
        } else {
            self.check(&line, got <= max, "over budget");
        }
    }

    /// Wall-clock latency: the engine's last byte → settled, and how far the UI
    /// fell behind the socket. These also count time the main thread wasn't
    /// scheduled at all: macOS sometimes leaves a background probe window
    /// unscheduled for seconds (seen ~9 s with no long update or draw, with or
    /// without this change). Such a gap, while the app's own UI time stayed in
    /// budget, is reported, not failed — `app` is the CPU budget that guards
    /// the code.
    fn latency(&mut self, what: &str, s: &LoadSummary, tail: Duration, behind: Duration) {
        if s.behind > UNSCHEDULED && s.app <= REPLAY_APP {
            eprintln!(
                "[probe] INFO {what}: main thread unscheduled for up to {} (app UI time only {}): latency not judged",
                fmt_dur(s.behind),
                fmt_dur(s.app)
            );
            return;
        }
        self.budget(&format!("{what}: engine's last byte → settled"), s.tail, tail);
        self.budget(&format!("{what}: UI behind the socket at most"), s.behind, behind);
    }

    /// The view's items equal a fresh build from the engine's history: every
    /// event once, nothing lost, nothing doubled.
    async fn same_as_engine(&mut self, cx: &mut AsyncApp, what: &str) {
        let (client, sid) = cx.update(|cx| {
            let ws = self.ws.read(cx);
            (ws.client.clone(), ws.selected.clone().unwrap_or_default())
        });
        let events = cx.background_executor().spawn(async move { client.snapshot(&sid).ok().flatten().map(|s| s.events) }).await;
        let events = events.unwrap_or_default();
        if events.len() >= HISTORY_CAP {
            // The engine keeps the newest 5,000 events: its history starts mid-thread.
            eprintln!("[probe] INFO {what}: engine history capped ({} events), not compared", events.len());
            return;
        }
        let fresh: Vec<String> = build_thread(&events).iter().map(|i| i.id().to_string()).collect();
        let shown: Vec<String> = cx.update(|cx| self.items(cx)).iter().map(|i| i.id().to_string()).collect();
        let unique = shown.iter().collect::<std::collections::HashSet<_>>().len() == shown.len();
        let first_diff = fresh.iter().zip(&shown).position(|(a, b)| a != b);
        self.check(
            &format!("{what}: items = a fresh build from the engine's history ({} items, unique)", shown.len()),
            unique && fresh == shown,
            &format!("fresh={} shown={} unique={unique} first diff at {first_diff:?}", fresh.len(), shown.len()),
        );
    }
}

pub async fn steps(p: &mut P, cx: &mut AsyncApp) {
    let rounds = resume_demo_rounds();
    let tv = cx.update(|cx| p.ws.read(cx).probe_thread_view());

    // 1. First open: the engine resumes the session, the adapter replays it.
    p.open(cx, RESUME_SESSION).await;
    let Some(s) = p.load_done(cx, "first open", 180).await else { return };
    p.check("first open went through the replay (snapshot.loading)", s.replay, &s.lines[0]);
    let want = rounds * 5;
    p.check(&format!("replayed thread has ≥{want} rows ({})", s.rows), s.rows >= want, "");
    p.wait(cx, 300).await;
    p.same_as_engine(cx, "after the replay").await;
    let (following, _, rows, _, _) = cx.update(|cx| tv.read(cx).probe_scroll());
    p.check("lands at the end (following the tail)", following, &format!("rows={rows}"));
    p.budget("replay: app UI time", s.app, REPLAY_APP);
    p.latency("replay", &s, REPLAY_TAIL, REPLAY_BEHIND);

    // 2. Selection over the whole thread still works (rows built lazily included).
    let text = p
        .tv_do(cx, |tv, _, cx| {
            tv.probe_select_all(cx);
            let t = tv.selected_text();
            tv.set_selection(None, cx);
            t
        })
        .unwrap_or_default();
    p.check(
        &format!("select all copies the whole thread ({} KB)", text.len() >> 10),
        text.contains("Fix every module")
            && text.contains("Round 1 – ")
            && text.contains(&format!("Round {rounds} – "))
            && text.contains("Echo: Thanks"),
        &text.chars().take(200).collect::<String>(),
    );

    // 3. Re-open from the engine's memory: the snapshot path.
    p.open(cx, SMALL_SESSION).await;
    let _ = p.load_done(cx, "small session", 30).await;
    p.open(cx, RESUME_SESSION).await;
    let Some(s2) = p.load_done(cx, "re-open", 60).await else { return };
    // Past the engine's cap the snapshot holds only the newest 5,000 events.
    let same_rows = s2.rows == s.rows || s.events > HISTORY_CAP;
    p.check("re-open came from the snapshot", !s2.replay && same_rows, &format!("rows {} vs {}", s2.rows, s.rows));
    p.same_as_engine(cx, "after the re-open").await;
    p.budget("snapshot: app UI time", s2.app, SNAPSHOT_APP);
    p.latency("snapshot", &s2, SNAPSHOT_TAIL, REPLAY_BEHIND);

    // 4. Streaming after the load: a new turn lands at the end, once.
    p.ws_do(cx, |ws, _, cx| ws.probe_prompt("after load – xin chào", cx));
    p.until(cx, "a prompt after the load is answered at the end", |p, cx| {
        let items = p.items(cx);
        matches!(items.last(), Some(studio_core::thread::ThreadItem::Assistant { text, .. }) if text == "Echo: after load – xin chào")
    })
    .await;
    p.until(cx, "turn finished", |p, cx| p.ws.read(cx).probe_status().as_deref() == Some("idle")).await;
    p.same_as_engine(cx, "after streaming").await;
    let (following, _, _, _, _) = cx.update(|cx| tv.read(cx).probe_scroll());
    p.check("still following the end", following, "");
}
