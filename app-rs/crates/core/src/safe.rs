//! Fail-safe processing of one message. A panic that unwinds into GPUI's
//! platform callbacks (Objective-C / `extern "C"` frames) cannot unwind any
//! further and aborts the whole app ("failed to initiate panic"). The work
//! done per thread item (markdown parse, file links, tool cards) is pure, so
//! a panic there is caught here, before that boundary, and the item is shown
//! in a simpler form instead.
//!
//! The panic itself is still reported by the panic hook (stderr, i.e. the
//! app log), followed by one line saying which item fell back.

use std::panic::{catch_unwind, AssertUnwindSafe};

/// `f()`, or `fallback()` if `f` panics. `what` names the work for the log.
/// Only for pure computations: whatever `f` was mutating is dropped or
/// replaced by the fallback, never used half-done.
pub fn or_fallback<T>(what: &str, f: impl FnOnce() -> T, fallback: impl FnOnce() -> T) -> T {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(v) => v,
        Err(e) => {
            let msg = e.downcast_ref::<&str>().copied().or_else(|| e.downcast_ref::<String>().map(String::as_str)).unwrap_or("panic");
            eprintln!("agent-studio: {what} failed ({msg}); showing a plain fallback");
            fallback()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catches_a_panic_and_falls_back() {
        assert_eq!(or_fallback("ok", || 1, || 2), 1);
        let v = or_fallback(
            "slice",
            || {
                let s = String::from("a⌘");
                let n = std::hint::black_box(2);
                s[..n].to_string()
            },
            || "fallback".to_string(),
        );
        assert_eq!(v, "fallback");
    }
}
