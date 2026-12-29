//! Keep a window probe's timers on time: macOS App Nap throttles the timers
//! of an app whose window is in the background, so a probe started while
//! other heavy work owns the screen could stall for many minutes with 0 % CPU
//! (the roster probe in P2-M7, the transfer probe in P2-M8). Only the probes
//! call this; the app itself naps like any other.

/// Opt this process out of App Nap until the returned guard is dropped.
pub fn keep_awake(reason: &str) -> Guard {
    imp::begin(reason)
}

pub use imp::Guard;

#[cfg(target_os = "macos")]
mod imp {
    use objc2::rc::Retained;
    use objc2::runtime::{NSObjectProtocol, ProtocolObject};
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};

    pub struct Guard(#[allow(dead_code)] Retained<ProtocolObject<dyn NSObjectProtocol>>);

    pub fn begin(reason: &str) -> Guard {
        let info = NSProcessInfo::processInfo();
        let opts = NSActivityOptions::UserInitiated | NSActivityOptions::LatencyCritical;
        Guard(info.beginActivityWithOptions_reason(opts, &NSString::from_str(reason)))
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    pub struct Guard;

    pub fn begin(_reason: &str) -> Guard {
        Guard
    }
}
