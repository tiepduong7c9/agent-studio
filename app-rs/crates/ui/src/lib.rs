//! Reusable GPUI widgets for Agent Studio: selectable rich text and the
//! markdown view. Never talks to the engine.

pub mod assets;
pub mod avatar;
pub mod code;
pub mod markdown_view;
pub mod menu;
pub mod probe;
pub mod selectable_text;
pub mod theme;

pub use selectable_text::{FragKey, SelectableText, TextRegistry};
