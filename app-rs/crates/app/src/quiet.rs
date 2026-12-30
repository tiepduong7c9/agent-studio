//! Window probes (`AGENT_STUDIO_PROBE=…`, `screenshot` builds) stay out of
//! the person's way: the window opens without activating the app or taking
//! the keyboard, goes behind every other window (host::quiet), and a
//! notification click doesn't pull it forward. Inside the app the probe
//! window counts as focused, as if the person were looking at it: the
//! "seen = on screen + focused" rule, D12's animation and NOTIF-004 behave as
//! in a focused window, and the probes that check the unfocused side set it
//! with `roster.probe_focus` / `roster_on_focus(false)` as before. Keys and
//! clicks were always dispatched straight into the window
//! (`dispatch_keystroke` / `dispatch_event`) and screenshots rendered
//! off-screen (`render_to_image`), so neither needs the OS focus.
//!
//! Without the `screenshot` feature (the app people run) this is always off.

use gpui::Window;

/// Whether this process is a window probe.
pub fn probe_window() -> bool {
    #[cfg(feature = "screenshot")]
    {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ON.get_or_init(|| std::env::var_os("AGENT_STUDIO_PROBE").is_some_and(|v| !v.is_empty()))
    }
    #[cfg(not(feature = "screenshot"))]
    {
        false
    }
}

/// The window's focus as the app should treat it: the OS's answer, or
/// always focused in a probe window (simulated focus).
pub fn window_active(window: &Window) -> bool {
    probe_window() || window.is_window_active()
}
