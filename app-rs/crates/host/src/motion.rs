//! The OS "reduce motion" setting (CHAR-002: avatars stand still under it,
//! like Electron's `prefers-reduced-motion`). Read once at start:
//! macOS `defaults read com.apple.universalaccess reduceMotion` (1 = on),
//! Linux GNOME `gsettings get org.gnome.desktop.interface enable-animations`
//! (false = reduce). `AGENT_STUDIO_REDUCED_MOTION=1|0` overrides both.

use std::process::Command;

/// Parses the setting tools' output.
pub fn parse(os: &str, out: &str) -> bool {
    let v = out.trim();
    match os {
        "macos" => v == "1" || v.eq_ignore_ascii_case("true"),
        _ => v == "false",
    }
}

pub fn reduced_motion() -> bool {
    if let Ok(v) = std::env::var("AGENT_STUDIO_REDUCED_MOTION") {
        return v == "1" || v.eq_ignore_ascii_case("true");
    }
    let (os, out) = if cfg!(target_os = "macos") {
        ("macos", Command::new("defaults").args(["read", "com.apple.universalaccess", "reduceMotion"]).output())
    } else {
        ("linux", Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "enable-animations"]).output())
    };
    out.ok().filter(|o| o.status.success()).is_some_and(|o| parse(os, &String::from_utf8_lossy(&o.stdout)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses() {
        assert!(parse("macos", "1\n"));
        assert!(!parse("macos", "0\n"));
        assert!(!parse("macos", ""));
        assert!(parse("linux", "false\n"));
        assert!(!parse("linux", "true\n"));
    }
}
