//! Side effects behind traits (PLAN.md §2.1), no GPUI. M4 starts it with
//! media reads: [`media::MediaProvider`] is what the chat reads image files
//! through (Electron's `ProjectProvider.mediaFileSize/createMediaStream`
//! behind `studio-media://stream`), so an SSH provider (Phase 3) slots in
//! next to [`media::LocalFs`]; [`media::fetch_https`] loads web images.

pub mod askpass;
pub mod awake;
pub mod badge;
pub mod electron_data;
pub mod git;
pub mod media;
pub mod motion;

pub mod opener;
pub mod pty;
pub mod quiet;
/// P3-M2: the engine on an SSH host (provisioning, the remote guard, the tunnel).
pub mod remote;
pub mod secrets;
/// P3-M1: SSH through the system OpenSSH client (Unix only: no ControlMaster
/// on Windows, which stays on Electron, D6).
pub mod ssh;
pub mod ssh_auth;
