//! Keep a window probe out of the person's way: its window opens without
//! activating the app (the app's `WindowOptions { focus: false }`, no
//! `activate`), and this sends it behind every other window so it never
//! covers what the person is doing. Only the probes call this; the app itself
//! opens in front, focused, as always.

/// Order every window of this app to the back of the screen list, behind
/// other apps' windows. Must run on the main thread (a no-op elsewhere).
/// Returns how many windows were moved.
pub fn send_windows_back() -> usize {
    imp::send_back()
}

/// Whether this app is the active (frontmost) one — what a probe run checks
/// to show it never took focus. Main thread only (false elsewhere).
pub fn app_is_active() -> bool {
    imp::active()
}

#[cfg(target_os = "macos")]
mod imp {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;

    pub fn send_back() -> usize {
        let Some(mtm) = MainThreadMarker::new() else { return 0 };
        let windows = NSApplication::sharedApplication(mtm).windows();
        let n = windows.count();
        for i in 0..n {
            windows.objectAtIndex(i).orderBack(None);
        }
        n
    }

    pub fn active() -> bool {
        let Some(mtm) = MainThreadMarker::new() else { return false };
        NSApplication::sharedApplication(mtm).isActive()
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    // Linux: the window manager decides stacking; gpui's `focus: false` is
    // the only hint (the window may still appear on top, it just isn't
    // given the keyboard).
    pub fn send_back() -> usize {
        0
    }

    pub fn active() -> bool {
        false
    }
}
