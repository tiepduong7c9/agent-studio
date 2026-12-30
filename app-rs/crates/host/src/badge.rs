//! NOTIF-005 / ROSTER-014: the app icon's badge (Electron's
//! `app.setBadgeCount`). macOS: the dock tile's badge label. Linux: nothing
//! yet — Electron sets the Unity launcher count over D-Bus, which needs a
//! D-Bus crate (ask first); the in-app badge on the board button stays.

/// Show `label` on the app icon (None clears it). Must run on the main thread
/// (a no-op elsewhere). Returns whether the platform has a badge.
pub fn set_badge(label: Option<&str>) -> bool {
    imp::set(label)
}

#[cfg(target_os = "macos")]
mod imp {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    use objc2_foundation::NSString;

    pub fn set(label: Option<&str>) -> bool {
        let Some(mtm) = MainThreadMarker::new() else { return false };
        let app = NSApplication::sharedApplication(mtm);
        let tile = app.dockTile();
        let text = label.map(NSString::from_str);
        tile.setBadgeLabel(text.as_deref());
        true
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    pub fn set(_label: Option<&str>) -> bool {
        false
    }
}
