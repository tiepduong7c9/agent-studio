//! Opening links outside the app (BROW-003, CHAT-010 "Open in New Window").
//! Port of `src/main/browsers.ts` `openInWindow` / `defaultBrowserBin`:
//! resolve the system default browser through `xdg-settings` (Linux) to a
//! binary on PATH and launch it with `--new-window`; anywhere that fails
//! (macOS, no xdg default) the caller falls back to the OS handler.

use std::path::Path;
use std::process::{Command, Stdio};

/// Known browsers, in Electron's order.
pub const CANDIDATES: [&str; 10] = [
    "firefox",
    "google-chrome-stable",
    "google-chrome",
    "chromium",
    "chromium-browser",
    "brave-browser",
    "brave",
    "microsoft-edge",
    "vivaldi",
    "opera",
];

/// Only http(s) URLs go to a browser process.
pub fn is_web_url(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

/// Map `xdg-settings get default-web-browser` output (`firefox.desktop`) to a
/// binary (`defaultBrowserBin`). `on_path` says whether a binary exists.
pub fn default_browser_bin(xdg_output: &str, on_path: impl Fn(&str) -> bool) -> Option<String> {
    let stem = xdg_output.trim();
    let stem = stem.strip_suffix(".desktop").unwrap_or(stem);
    if stem.is_empty() {
        return None;
    }
    for c in CANDIDATES {
        if (stem == c || stem.starts_with(c) || c.starts_with(stem)) && on_path(c) {
            return Some(c.to_string());
        }
    }
    on_path(stem).then(|| stem.to_string())
}

fn on_path(bin: &str) -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).any(|d| Path::new(&d).join(bin).is_file())
}

/// What happened to an "Open in New Window" request.
#[derive(Debug, PartialEq, Eq)]
pub enum NewWindow {
    /// Launched `<browser> --new-window <url>`.
    Spawned(String),
    /// No default browser binary: open it with the OS handler instead.
    Fallback,
}

/// `openInWindow`. Errors for a non-http URL ("Refusing to open non-http URL").
pub fn open_in_new_window(url: &str) -> Result<NewWindow, String> {
    if !is_web_url(url) {
        return Err(format!("Refusing to open non-http URL: {url}"));
    }
    let out = Command::new("xdg-settings").args(["get", "default-web-browser"]).stderr(Stdio::null()).output();
    let Some(bin) = out.ok().filter(|o| o.status.success()).and_then(|o| default_browser_bin(&String::from_utf8_lossy(&o.stdout), on_path))
    else {
        return Ok(NewWindow::Fallback);
    };
    match Command::new(&bin).arg("--new-window").arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        Ok(_) => Ok(NewWindow::Spawned(bin)),
        Err(_) => Ok(NewWindow::Fallback),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_desktop_ids() {
        let has = |b: &str| matches!(b, "firefox" | "google-chrome" | "my-browser");
        assert_eq!(default_browser_bin("firefox.desktop\n", has).as_deref(), Some("firefox"));
        assert_eq!(default_browser_bin("firefox-esr.desktop", has).as_deref(), Some("firefox"));
        assert_eq!(default_browser_bin("google-chrome.desktop", has).as_deref(), Some("google-chrome"));
        assert_eq!(default_browser_bin("my-browser.desktop", has).as_deref(), Some("my-browser"));
        assert_eq!(default_browser_bin("unknown.desktop", has), None);
        assert_eq!(default_browser_bin("", has), None);
    }

    #[test]
    fn refuses_non_http() {
        assert!(open_in_new_window("file:///etc/passwd").is_err());
        assert!(open_in_new_window("javascript:alert(1)").is_err());
    }
}
