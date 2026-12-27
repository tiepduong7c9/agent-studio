//! Pure app logic and models for the Agent Studio app: no GPUI, no IO.
//! Everything here is covered by `cargo test` (unit tests + the shared JSON
//! fixtures in docs/rewrite/fixtures).

pub mod cards;
pub mod composer;
pub mod file_refs;
#[cfg(feature = "highlight")]
pub mod highlight;
pub mod html;
pub mod markdown;
pub mod media;
pub mod resume;
pub mod selection;
pub mod thread;
