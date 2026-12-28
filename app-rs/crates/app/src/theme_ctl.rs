//! P2-M6: the colour theme (THEME-001…003). The choice is kept in
//! `studio.colorTheme.json` (a JSON string, Electron's `studio.colorTheme`
//! value; the Electron import fills it while the Rust app has none), applied
//! before the first frame, and changed live from the activity bar's sun/moon
//! button. Besides Light Modern and Dark Modern the Rust app offers "System",
//! which follows the OS appearance (stored as `"system"`).

use crate::workspace::Workspace;
use gpui::{px, App, Context, Pixels, Point, Window, WindowAppearance};
use std::path::{Path, PathBuf};
use studio_core::theme::{builtin, ThemeManifest, SYSTEM_ID};
use ui::menu::{MenuEvent, MenuItem, OpenMenu};

pub const THEME_FILE: &str = "studio.colorTheme.json";

/// The theme choice and what it resolved to.
pub struct ThemeCtl {
    path: Option<PathBuf>,
    /// The stored value (None: nothing stored → Light Modern).
    pub choice: Option<String>,
    /// The OS is in dark mode (for "System").
    pub os_dark: bool,
}

pub fn is_dark(a: WindowAppearance) -> bool {
    matches!(a, WindowAppearance::Dark | WindowAppearance::VibrantDark)
}

/// The stored choice in `data_dir`.
pub fn read_choice(data_dir: Option<&Path>) -> Option<String> {
    let t = std::fs::read_to_string(data_dir?.join(THEME_FILE)).ok()?;
    serde_json::from_str::<String>(&t).ok()
}

impl ThemeCtl {
    pub fn load(data_dir: Option<&Path>, os_dark: bool) -> ThemeCtl {
        ThemeCtl { path: data_dir.map(|d| d.join(THEME_FILE)), choice: read_choice(data_dir), os_dark }
    }

    /// The theme the choice stands for now.
    pub fn manifest(&self) -> &'static ThemeManifest {
        builtin().theme_for_choice(self.choice.as_deref(), self.os_dark)
    }

    pub fn is_system(&self) -> bool {
        self.choice.as_deref() == Some(SYSTEM_ID)
    }

    /// Use the chosen theme everywhere from the next frame (true: it changed).
    pub fn apply(&self, cx: &mut App) -> bool {
        let changed = ui::theme::set_theme(self.manifest());
        apply_component_theme(cx);
        if changed {
            cx.refresh_windows();
        }
        changed
    }

    fn save(&self) {
        if let (Some(p), Some(c)) = (&self.path, &self.choice) {
            crate::roster::write_atomic(p, &serde_json::to_string(c).unwrap_or_default());
        }
    }
}

/// gpui-component's theme (the composer, inputs, popovers) in the app's palette.
pub fn apply_component_theme(cx: &mut App) {
    use gpui::rgb;
    use gpui_component::{Theme, ThemeMode};
    use ui::theme::*;
    let p = palette();
    Theme::change(if p.dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
    Theme::update(cx, |t| {
        t.font_size = px(13.5);
        t.colors.background = rgb(SURFACE()).into();
        t.colors.input = rgb(BORDER()).into();
        t.colors.foreground = rgb(TEXT()).into();
        t.colors.muted_foreground = rgb(DIM()).into();
        t.colors.caret = rgb(TEXT()).into();
        t.colors.selection = gpui::rgba(SELECTION()).into();
        t.colors.border = rgb(BORDER()).into();
        t.colors.ring = rgb(FOCUS()).into();
        t.colors.popover = rgb(PANEL()).into();
        t.colors.popover_foreground = rgb(TEXT()).into();
    });
}

impl Workspace {
    /// THEME-001: the theme menu beside the activity bar's button.
    pub(crate) fn open_theme_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.theme.manifest().id.clone();
        let system = self.theme.is_system();
        let mut items: Vec<MenuItem> = builtin()
            .available()
            .into_iter()
            .map(|t| MenuItem::action(t.id.clone(), t.label).checked(!system && t.id == current))
            .collect();
        items.push(MenuItem::Separator);
        items.push(MenuItem::action(SYSTEM_ID, "System (Light / Dark Modern)").checked(system));
        self.chrome.menu = Some(OpenMenu::new(items, at, "theme", window, cx, |this: &mut Self, _, ev, _, cx| {
            this.chrome.menu = None;
            if let MenuEvent::Chose(id) = ev {
                this.choose_theme(id, cx);
            }
            cx.notify();
        }));
        cx.notify();
    }

    /// Apply and remember a theme id (or "system").
    pub(crate) fn choose_theme(&mut self, id: &str, cx: &mut Context<Self>) {
        self.theme.choice = Some(id.to_string());
        self.theme.save();
        self.theme.apply(cx);
        cx.notify();
    }

    /// The OS appearance changed (matters for "System").
    pub(crate) fn theme_on_appearance(&mut self, appearance: WindowAppearance, cx: &mut Context<Self>) {
        self.theme.os_dark = is_dark(appearance);
        if self.theme.is_system() && self.theme.apply(cx) {
            cx.notify();
        }
    }

    /// The Electron import may have set the theme.
    pub(crate) fn theme_reload(&mut self, cx: &mut Context<Self>) {
        let choice = read_choice(self.import.data_dir.as_deref());
        if choice != self.theme.choice {
            self.theme.choice = choice;
            self.theme.apply(cx);
            cx.notify();
        }
    }
}
