//! CHAT-004: the loading overlay over a thread whose history is streaming in
//! (a snapshot with `loading`: a resumed / reconnected conversation replaying;
//! in the Rust app also right after a `/resume`). It lifts once the item count
//! has been stable for 500 ms, or 12 s after it showed.
//!
//! Electron restarts both timers whenever the item count changes (one
//! `useEffect` for both), so its "hard cap" never fires before the 500 ms
//! settle; here the cap counts from when the overlay appeared, as FEATURES.md
//! describes it. Time is passed in (ms) so this stays pure.

pub const SETTLE_MS: u64 = 500;
pub const CAP_MS: u64 = 12_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoadingOverlay {
    shown_at: Option<u64>,
    last_change: u64,
    count: usize,
}

impl LoadingOverlay {
    /// Cover the thread (now holding `count` items).
    pub fn show(&mut self, now: u64, count: usize) {
        self.shown_at = Some(now);
        self.last_change = now;
        self.count = count;
    }

    pub fn hide(&mut self) {
        self.shown_at = None;
    }

    /// The thread now has `count` items; a change restarts the settle timer.
    pub fn observe(&mut self, count: usize, now: u64) {
        if self.shown_at.is_some() && count != self.count {
            self.count = count;
            self.last_change = now;
        }
    }

    /// Whether it still covers the thread at `now` (it hides itself once a deadline passed).
    pub fn tick(&mut self, now: u64) -> bool {
        let Some(at) = self.shown_at else { return false };
        if now.saturating_sub(self.last_change) >= SETTLE_MS || now.saturating_sub(at) >= CAP_MS {
            self.shown_at = None;
            return false;
        }
        true
    }

    pub fn is_shown(&self) -> bool {
        self.shown_at.is_some()
    }

    /// When to look again (ms from `now`), while shown.
    pub fn next_check_in(&self, now: u64) -> Option<u64> {
        let at = self.shown_at?;
        let settle = (self.last_change + SETTLE_MS).saturating_sub(now);
        let cap = (at + CAP_MS).saturating_sub(now);
        Some(settle.min(cap).max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settles_after_quiet_period() {
        let mut o = LoadingOverlay::default();
        assert!(!o.tick(0));
        o.show(1000, 0);
        assert!(o.tick(1100));
        o.observe(5, 1400);
        assert!(o.tick(1800), "a change at 1400 restarts the 500 ms settle");
        assert_eq!(o.next_check_in(1800), Some(100));
        o.observe(5, 1850); // same count: no restart
        assert!(!o.tick(1900));
        assert!(!o.is_shown());
    }

    #[test]
    fn hard_cap_while_items_keep_arriving() {
        let mut o = LoadingOverlay::default();
        o.show(0, 0);
        let mut n = 0;
        let mut t = 0;
        while t < 11_900 {
            t += 300;
            n += 1;
            o.observe(n, t);
            if t < CAP_MS {
                assert!(o.tick(t), "still loading at {t}");
            }
        }
        assert!(!o.tick(12_000));
    }

    #[test]
    fn observe_without_overlay_is_ignored() {
        let mut o = LoadingOverlay::default();
        o.observe(3, 10);
        assert!(!o.tick(10));
        assert_eq!(o.next_check_in(10), None);
    }
}
