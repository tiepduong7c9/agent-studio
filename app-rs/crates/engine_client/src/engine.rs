//! Finding/starting the LOCAL engine daemon (ENGINE-PROTOCOL.md §1.3):
//! `node <engine>/dist/cli.js connect-info` with AGENT_STUDIO_MCP=1 ensures the
//! daemon (retiring other builds of the SAME state dir) and prints
//! `{"socket": "...", "version": "<ENGINE_ID>"}`.

use anyhow::{anyhow, bail, Context, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command;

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
    let path = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&path) {
        let cand = dir.join("node");
        if cand.is_file() {
            return Ok(cand);
        }
    }
    bail!("Node.js (>= 18) not found: put `node` on PATH or set AGENT_STUDIO_NODE")
}

/// Parse connect-info stdout: the last line starting with `{`.
pub fn parse_connect_info(stdout: &str) -> Result<ConnectInfo> {
    let line = stdout
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with('{'))
        .last()
        .ok_or_else(|| anyhow!("connect-info printed no JSON line"))?;
    Ok(serde_json::from_str(line)?)
}

/// Run `<node> <engine_dir>/dist/cli.js <args>` with the given environment
/// tweaks (`None` value = remove). Returns stdout.
pub fn run_cli(node: &Path, engine_dir: &Path, args: &[&str], env: &[(&str, Option<&str>)]) -> Result<String> {
    let cli = engine_dir.join("dist").join("cli.js");
    if !cli.is_file() {
        bail!("{} not found — build the engine first (cd engine && npm run build)", cli.display());
    }
    let mut cmd = Command::new(node);
    cmd.arg(&cli).args(args);
    for (k, v) in env {
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        };
    }
    let out = cmd.output().with_context(|| format!("running {}", node.display()))?;
    if !out.status.success() {
        bail!(
            "engine {} failed ({}): {}",
            args.join(" "),
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Ensure the local daemon runs and return where to connect.
pub fn connect_info(node: &Path, engine_dir: &Path) -> Result<ConnectInfo> {
    let out = run_cli(node, engine_dir, &["connect-info"], &[("AGENT_STUDIO_MCP", Some("1")), ("ELECTRON_RUN_AS_NODE", Some("1"))])?;
    parse_connect_info(&out)
}

/// `cli.js version` → ENGINE_ID.
pub fn engine_id(node: &Path, engine_dir: &Path) -> Result<String> {
    Ok(run_cli(node, engine_dir, &["version"], &[])?.trim().to_string())
}
