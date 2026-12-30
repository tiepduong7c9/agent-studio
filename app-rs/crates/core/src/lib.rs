//! Pure app logic and models for the Agent Studio app: no GPUI, no IO.
//! Everything here is covered by `cargo test` (unit tests + the shared JSON
//! fixtures in docs/rewrite/fixtures).

pub mod accounts;
pub mod agents;
pub mod app_messages;
pub mod attention;
pub mod board;
pub mod bookmarks;
pub mod cards;
pub mod characters;
pub mod composer;
pub mod electron_data;
pub mod engine_guard;
pub mod file_refs;
pub mod fuzzy;
pub mod git_info;
#[cfg(feature = "highlight")]
pub mod highlight;
pub mod html;
pub mod links;
pub mod markdown;
pub mod media;
pub mod models;
pub mod motion;
pub mod navigation;
pub mod new_session;
pub mod notify;
pub mod overlay;
pub mod recent;
pub mod remote;
pub mod resume;
pub mod roster;
pub mod safe;
pub mod selection;
pub mod session;
pub mod signin;
pub mod ssh;
pub mod studio;
pub mod terminal;
pub mod text;
pub mod theme;
pub mod thread;
pub mod transfer;
pub mod view_prefs;
