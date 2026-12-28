//! P2-M2: importing the Electron app's data (PLAN D10,
//! docs/rewrite/ELECTRON-DATA.md; CHAR-007's import, PREF-005). Reading is
//! `host::electron_data` (the export file, else a temp copy of the LevelDB),
//! the merge is `studio_core::electron_data::merge`; this file applies it to
//! the Rust app's files and remembers what was imported.
//!
//! Runs at startup before the stores load, then whenever the source's size or
//! modification time changes (checked every [`POLL`]), and on demand from the
//! gear menu.

use crate::roster::write_atomic;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use studio_core::bookmarks::BookmarkStore;
use studio_core::characters::CharacterStore;
use studio_core::composer::RecentCommands;
use studio_core::electron_data::{merge, read_values, ImportState, Report, RustData};
use studio_core::view_prefs::ViewPrefs;

/// How often the source is checked for changes.
pub const POLL: Duration = Duration::from_secs(30);

pub const CHARACTERS_FILE: &str = "agent-studio.characters.json";
pub const PREFS_FILE: &str = "agent-studio.view-prefs.json";
pub const BOOKMARKS_FILE: &str = "agent-studio.bookmarks.json";
pub const RECENT_FILE: &str = "recent-commands.json";
const STATE_FILE: &str = "electron-import.json";
const TAGS_FILE: &str = "agent-studio.tags.json";
const CAPTURES_FILE: &str = "agent-studio.captures.json";
const THEME_FILE: &str = "studio.colorTheme.json";

/// Where the Electron app's data is read from.
pub fn electron_dir(sandbox_root: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("AGENT_STUDIO_ELECTRON_DATA") {
        return Some(PathBuf::from(p));
    }
    match sandbox_root {
        // Never the real profile in the sandbox.
        Some(root) => Some(root.join("electron-userdata")),
        None => host::electron_data::default_user_data_dir(),
    }
}

pub fn load_state(data_dir: &Path) -> ImportState {
    std::fs::read_to_string(data_dir.join(STATE_FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// The workspace's import bookkeeping.
#[derive(Default)]
pub struct ImportCtl {
    /// The Rust app's data folder (the sandbox root in `--sandbox`).
    pub data_dir: Option<PathBuf>,
    /// The Electron app's userData folder.
    pub electron: Option<PathBuf>,
    /// The last import (from `electron-import.json`).
    pub state: ImportState,
    /// The source's stamp when last checked.
    pub stamp: Option<(SystemTime, u64)>,
}

impl ImportCtl {
    /// Imports at startup, before the stores load.
    pub fn startup(data_dir: Option<PathBuf>, electron: Option<PathBuf>) -> ImportCtl {
        if let (Some(d), Some(e)) = (&data_dir, &electron) {
            match import_files(d, e, false) {
                Outcome::Failed(err) => eprintln!("[import] failed: {err}"),
                Outcome::NoSource => eprintln!("[import] no Agent Studio (Electron) data in {}", e.display()),
                _ => {}
            }
        }
        let state = data_dir.as_deref().map(load_state).unwrap_or_default();
        let stamp = electron.as_deref().and_then(stamp);
        ImportCtl { data_dir, electron, state, stamp }
    }
}

/// The outcome of one import run.
pub enum Outcome {
    /// No Electron data found.
    NoSource,
    /// Same values as last time (nothing applied).
    Unchanged,
    Imported(Report),
    Failed(String),
}

/// Reads the Electron data and merges it into the Rust files in `data_dir`.
/// `force` re-applies an unchanged source (the gear menu's re-import).
pub fn import_files(data_dir: &Path, electron: &Path, force: bool) -> Outcome {
    let read = match host::electron_data::read(electron) {
        Ok(Some(r)) => r,
        Ok(None) => return Outcome::NoSource,
        Err(e) => return Outcome::Failed(e),
    };
    let mut state = load_state(data_dir);
    let fp = read.values.fingerprint();
    if !force && state.fingerprint == fp {
        return Outcome::Unchanged;
    }
    let text = |f: &str| std::fs::read_to_string(data_dir.join(f)).ok();
    let prefs_text = text(PREFS_FILE);
    let mut rust = RustData {
        characters: text(CHARACTERS_FILE).map(|t| CharacterStore::from_json(&t)).unwrap_or_default(),
        fresh_prefs: prefs_text.is_none(),
        prefs: prefs_text.map(|t| ViewPrefs::from_json(&t)).unwrap_or_default(),
        bookmarks: text(BOOKMARKS_FILE).map(|t| BookmarkStore::from_json(&t)).unwrap_or_default(),
        recent: text(RECENT_FILE).and_then(|t| serde_json::from_str::<RecentCommands>(&t).ok()).unwrap_or_default(),
        tags: text(TAGS_FILE),
        captures: text(CAPTURES_FILE),
        theme: text(THEME_FILE).and_then(|t| serde_json::from_str::<String>(&t).ok()),
    };
    let report = merge(&mut rust, &read_values(&read.values));
    let w = |f: &str, s: &str| write_atomic(&data_dir.join(f), s);
    if report.characters_added + report.characters_updated + report.assignments > 0 {
        w(CHARACTERS_FILE, &rust.characters.to_json());
    }
    if report.prefs {
        w(PREFS_FILE, &rust.prefs.to_json());
    }
    if report.bookmarks > 0 {
        w(BOOKMARKS_FILE, &rust.bookmarks.to_json());
    }
    if report.recent {
        w(RECENT_FILE, &serde_json::to_string(&rust.recent).unwrap_or_default());
    }
    for (on, file, value) in [(report.tags, TAGS_FILE, &rust.tags), (report.captures, CAPTURES_FILE, &rust.captures)] {
        if let (true, Some(v)) = (on, value) {
            w(file, v);
        }
    }
    if let (true, Some(t)) = (report.theme, &rust.theme) {
        w(THEME_FILE, &serde_json::to_string(t).unwrap_or_default());
    }
    state = ImportState {
        source: Some(read.kind),
        path: read.path.to_string_lossy().into_owned(),
        fingerprint: fp,
        imported_at: crate::workspace::now_ms_u64(),
        exported_at: read.values.exported_at.clone(),
        app_version: read.values.app_version.clone(),
        summary: report.summary(),
    };
    w(STATE_FILE, &serde_json::to_string_pretty(&state).unwrap_or_default());
    eprintln!("[import] {} from {} ({})", state.summary, read.kind.label(), state.path);
    Outcome::Imported(report)
}

/// The source's change stamp (see `host::electron_data::source_stamp`).
pub fn stamp(electron: &Path) -> Option<(SystemTime, u64)> {
    host::electron_data::source_stamp(electron)
}
