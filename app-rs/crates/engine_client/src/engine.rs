//! Finding/starting the LOCAL engine daemon (ENGINE-PROTOCOL.md §1.3):
//! `node <engine>/dist/cli.js connect-info` with AGENT_STUDIO_MCP=1 ensures the
//! daemon (retiring other builds of the SAME state dir!) and prints
//! `{"socket": "...", "version": "<ENGINE_ID>"}`.
//!
//! The app runs connect-info only through `crate::guard::LocalEngine`, which
//! first checks that no daemon of another build would be retired.

use anyhow::{anyhow, bail, Result};
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct ConnectInfo {
    pub socket: PathBuf,
    pub version: String,
}

/// Locate a `node` binary: $AGENT_STUDIO_NODE, else the first `node` on PATH.
pub fn find_node() -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("AGENT_STUDIO_NODE") {
        return Ok(PathBuf::from(p));
    }
    node_on_path().ok_or_else(|| anyhow!("Node.js (>= 18) not found: put `node` on PATH or set AGENT_STUDIO_NODE"))
}

/// The first `node` on PATH.
pub fn node_on_path() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).map(|dir| dir.join("node")).find(|c| c.is_file())
}

/// Parse connect-info stdout: the last line starting with `{`.
pub fn parse_connect_info(stdout: &str) -> Result<ConnectInfo> {
    let line = stdout.lines().map(str::trim).rfind(|l| l.starts_with('{')).ok_or_else(|| anyhow!("connect-info printed no JSON line"))?;
    let info: ConnectInfo = serde_json::from_str(line)?;
    if info.version.is_empty() {
        bail!("connect-info printed no engine version");
    }
    Ok(info)
}
