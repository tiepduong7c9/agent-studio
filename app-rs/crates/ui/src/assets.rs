//! Embedded assets: a small set of Lucide icons (ISC licence, `assets/icons/LICENSE`;
//! the same icons the Electron app draws through lucide-react), served at
//! `icons/<name>.svg`. gpui-component's controls (checkbox tick, chevrons) ask
//! for the same paths, so they render too. The 54 kawaii animal faces of the
//! characters (CHAR-001; Vecteezy Free License, `assets/animals/CREDITS.md`,
//! the same PNGs as the Electron app's `src/renderer/src/assets/animals`) are
//! served at `animals/<name>.png`.

use gpui::{svg, AssetSource, Hsla, Pixels, SharedString, Styled, Svg};
use std::borrow::Cow;

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        const ICONS: &[(&str, &[u8])] = &[$(($name, include_bytes!(concat!("../assets/icons/", $name, ".svg")))),*];
    };
}

icons!(
    // P2-M4: board, pins, unread, activity bar.
    "alarm-clock",
    "mail",
    "monitor",
    "pin",
    "pin-filled",
    "server",
    "palette",
    "arrow-down",
    "bookmark",
    "bookmark-check",
    "bookmark-plus",
    "brain",
    "brain-circuit",
    "ellipsis",
    "folder",
    "plus",
    "unplug",
    "zap",
    "check",
    "chevron-left",
    "chevron-down",
    "chevron-right",
    "circle",
    "circle-check",
    "circle-question-mark",
    "circle-slash",
    "copy",
    "cpu",
    "file-text",
    "folder-open",
    "folder-tree",
    "gauge",
    "globe",
    "image-off",
    "info",
    "list-todo",
    "loader-circle",
    "minus",
    "pencil",
    "search",
    "shield-question-mark",
    "sparkle",
    "square-arrow-out-up-right",
    "terminal",
    "trash",
    "triangle-alert",
    "wrench",
    "x",
    "panel-right",
    "square-kanban",
    "arrow-up",
    // P2-M2: gear menu, agent / characters dialogs.
    "settings",
    "dices",
    "users",
    "square",
    "square-check",
    "folder-plus",
    "lock",
    "refresh-cw",
    // P2-M3: controller badge, task-update cards.
    "network",
    "list-checks",
    // P2-M7: session links, worktree chip, ticket patterns.
    "link",
    "git-branch",
    "hash",
    // P2-M8: agent export / import / copy.
    "rotate-ccw",
    "download",
    "upload",
);

macro_rules! animals {
    ($($name:literal),* $(,)?) => {
        const ANIMAL_PNGS: &[(&str, &[u8])] = &[$(($name, include_bytes!(concat!("../assets/animals/", $name, ".png")))),*];
    };
}

animals!(
    "horse",
    "cow",
    "duck",
    "chicken",
    "hippo",
    "bear",
    "alpaca",
    "frog",
    "lion",
    "chick",
    "fox",
    "raccoon",
    "sheep",
    "zebra",
    "hamster",
    "pig",
    "penguin",
    "polar-bear",
    "giraffe",
    "rhino",
    "meerkat",
    "yak",
    "monkey",
    "llama",
    "bat",
    "eagle",
    "panda",
    "capybara",
    "bison",
    "beaver",
    "squirrel",
    "otter",
    "sunflower-lion",
    "parrot",
    "red-squirrel",
    "elephant",
    "deer",
    "moose",
    "koala",
    "fennec",
    "leopard",
    "owl",
    "serval",
    "sloth",
    "turkey",
    "crocodile",
    "turtle",
    "alligator",
    "rabbit",
    "mouse",
    "mandrill",
    "orangutan",
    "ostrich",
    "peacock",
);

/// The asset path of an animal's face (`animals/<name>.png`).
pub fn animal_path(name: &str) -> SharedString {
    SharedString::from(format!("animals/{name}.png"))
}

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if let Some(n) = path.strip_prefix("animals/").and_then(|p| p.strip_suffix(".png")) {
            return Ok(ANIMAL_PNGS.iter().find(|(k, _)| *k == n).map(|(_, b)| Cow::Borrowed(*b)));
        }
        let name = path.strip_prefix("icons/").and_then(|p| p.strip_suffix(".svg"));
        Ok(name.and_then(|n| ICONS.iter().find(|(k, _)| *k == n)).map(|(_, b)| Cow::Borrowed(*b)))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(if path.trim_end_matches('/') == "icons" {
            ICONS.iter().map(|(k, _)| format!("icons/{k}.svg").into()).collect()
        } else {
            Vec::new()
        })
    }
}

/// Whether an icon is embedded.
pub fn has_icon(name: &str) -> bool {
    ICONS.iter().any(|(k, _)| *k == name)
}

/// A Lucide icon by name (see `ICONS`), tinted `color`.
pub fn icon(name: &str, size: Pixels, color: impl Into<Hsla>) -> Svg {
    svg().path(SharedString::from(format!("icons/{name}.svg"))).size(size).flex_none().text_color(color.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_loads_and_tool_icons_exist() {
        for (k, b) in ICONS {
            assert!(std::str::from_utf8(b).unwrap().contains("<svg"), "{k}");
            assert!(Assets.load(&format!("icons/{k}.svg")).unwrap().is_some());
        }
        for kind in ["read", "edit", "delete", "move", "search", "execute", "fetch", "think", "x"] {
            assert!(has_icon(studio_core::cards::tool_meta(Some(kind)).icon), "{kind}");
        }
        assert!(Assets.load("icons/nope.svg").unwrap().is_none());
    }

    #[test]
    fn every_character_face_is_embedded() {
        assert_eq!(ANIMAL_PNGS.len(), studio_core::characters::ANIMALS.len());
        for a in studio_core::characters::ANIMALS {
            let png = Assets.load(&animal_path(a)).unwrap().unwrap_or_else(|| panic!("{a}"));
            assert_eq!(&png[1..4], b"PNG", "{a}");
        }
    }
}
