//! Client for the Agent Studio engine daemon — no UI dependency.
//! See docs/rewrite/ENGINE-PROTOCOL.md.

// EngineError carries the remote error (message, name, data) by value; every
// call returns it, and boxing would only add an allocation on the error path.
#![allow(clippy::result_large_err)]

pub mod api;
pub mod attach;
pub mod client;
pub mod engine;
pub mod guard;
pub mod hub;
pub mod sandbox;
pub mod studio;
pub mod transfer;
pub use studio_core::thread;
pub mod wire;

pub use api::{SessionMeta, Snapshot};
pub use attach::SessionThread;
pub use client::{Client, EngineError, Subscription};
pub use thread::{build_thread, ThreadItem};
