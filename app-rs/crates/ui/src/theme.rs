//! Colours (a fixed dark palette until the theme port in Phase 0/2).

pub const BG: u32 = 0x1e1e2e;
pub const PANEL: u32 = 0x181825;
pub const SURFACE: u32 = 0x313244;
pub const BORDER: u32 = 0x45475a;
pub const TEXT: u32 = 0xcdd6f4;
pub const DIM: u32 = 0x9399b2;
pub const FAINT: u32 = 0x585b70;
pub const QUOTE: u32 = 0xa6adc8;
pub const ACCENT: u32 = 0x89b4fa;
pub const GREEN: u32 = 0xa6e3a1;
pub const RED: u32 = 0xf38ba8;
pub const ORANGE: u32 = 0xfab387;
pub const YELLOW: u32 = 0xf9e2af;
pub const CODE_FG: u32 = 0xf5c2e7;
/// RGBA.
pub const SELECTION: u32 = 0x89b4fa59;

// Syntax colours (code blocks).
pub const SYN_COMMENT: u32 = 0x7f849c;
pub const SYN_KEYWORD: u32 = 0xcba6f7;
pub const SYN_OPERATOR: u32 = 0x89dceb;
pub const SYN_VARIABLE: u32 = 0xeba0ac;

// Diff rows (TOOL-004), RGBA tints over the panel.
pub const DIFF_ADD_BG: u32 = 0xa6e3a126;
pub const DIFF_DEL_BG: u32 = 0xf38ba826;
/// Failed tool card tint (TOOL-002).
pub const FAILED_BG: u32 = 0xf38ba814;
