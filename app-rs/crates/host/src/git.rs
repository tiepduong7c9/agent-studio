//! Git facts about a session folder, through the `git` CLI (P2-M7): its
//! worktree identity (GIT-011, `src/main/git/worktree.ts`
//! `localWorktreeInfo`) and its remote URL (GIT-012, `providers/local.ts`
//! `gitRemoteUrl`). Local folders only until SSH (Phase 3). Blocking: call
//! from a background thread.

use std::path::Path;
use std::process::{Command, Stdio};
use studio_core::git_info::{parse_worktree_info, GitWorktreeInfo, REV_PARSE};

/// `git -C <dir> <args>`: stdout when it exits 0. Never prompts.
fn git(dir: &str, args: &[&str]) -> Option<String> {
    if dir.is_empty() || !Path::new(dir).is_dir() {
        return None;
    }
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `localWorktreeInfo`: None when `cwd` isn't in a repo (or git is missing).
pub fn worktree_info(cwd: &str) -> Option<GitWorktreeInfo> {
    let out = git(cwd, &REV_PARSE)?;
    // A repo with no commits yet has no short sha.
    let short = git(cwd, &["rev-parse", "--short", "HEAD"]).unwrap_or_default();
    parse_worktree_info(&out, &short)
}

/// `gitRemoteUrl`: `origin`'s URL, else the first listed remote's, else None.
pub fn remote_url(root: &str) -> Option<String> {
    let run = |args: &[&str]| git(root, args).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if let Some(origin) = run(&["remote", "get-url", "origin"]) {
        return Some(origin);
    }
    let remotes = run(&["remote"])?;
    let first = remotes.lines().next()?.trim().to_string();
    if first.is_empty() {
        return None;
    }
    run(&["remote", "get-url", &first])
}
