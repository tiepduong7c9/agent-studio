//! Client for the Agent Studio engine daemon — no UI dependency.
//! See docs/rewrite/ENGINE-PROTOCOL.md.

pub mod api;
pub mod attach;
pub mod client;
pub mod engine;
pub mod sandbox;
pub mod thread;
pub mod wire;

pub use api::{SessionMeta, Snapshot};
pub use attach::SessionThread;
pub use client::{Client, EngineError, Subscription};
pub use thread::{build_thread, ThreadItem};
