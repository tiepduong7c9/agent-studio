//! Side effects behind traits (PLAN.md §2.1), no GPUI. M4 starts it with
//! media reads: [`media::MediaProvider`] is what the chat reads image files
//! through (Electron's `ProjectProvider.mediaFileSize/createMediaStream`
//! behind `studio-media://stream`), so an SSH provider (Phase 3) slots in
//! next to [`media::LocalFs`]; [`media::fetch_https`] loads web images.

pub mod awake;
pub mod badge;
pub mod electron_data;
pub mod git;
pub mod media;
pub mod motion;

pub mod opener;
pub mod pty;
pub mod quiet;
