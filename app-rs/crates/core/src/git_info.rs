//! A session folder's git identity (GIT-011): repo root and name, main
//! worktree, branch, short HEAD and whether it is a linked `git worktree`,
//! and the board card's worktree chip. Port of `src/main/git/worktree.ts`
//! (`parseWorktreeInfo`; fixture `git-parse.json`) and `WorktreeChip`
//! (SessionsPanel.tsx; fixture `session-links.json`). Running git is
//! `host::git`.

use serde::{Deserialize, Serialize};

/// `git -C <cwd> rev-parse …` (the paths and branch in one call;
/// `--path-format=absolute` so worktrees can be compared).
pub const REV_PARSE: [&str; 7] =
    ["rev-parse", "--path-format=absolute", "--show-toplevel", "--git-common-dir", "--git-dir", "--abbrev-ref", "HEAD"];

/// `GitWorktreeInfo`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitWorktreeInfo {
    /// The worktree root (the cwd's top level).
    pub root: String,
    /// The repository's name: the main worktree's folder name.
    pub repo: String,
    /// The main worktree's root (the git dir itself for a bare repo).
    pub repo_root: String,
    /// None in detached HEAD.
    pub branch: Option<String>,
    /// The short HEAD sha ("" before the first commit).
    pub head: String,
    /// A linked worktree rather than the main checkout.
    pub linked: bool,
}

/// `path.posix.basename`.
fn basename(p: &str) -> &str {
    let p = p.trim_end_matches('/');
    p.rsplit('/').next().unwrap_or(p)
}

/// `path.posix.dirname`.
fn dirname(p: &str) -> String {
    let t = p.trim_end_matches('/');
    match t.rfind('/') {
        Some(i) => match t[..i].trim_end_matches('/') {
            "" => "/".into(),
            d => d.to_string(),
        },
        None if p.starts_with('/') => "/".into(),
        None => ".".into(),
    }
}

/// `mainRoot`: `<main>/.git` → `<main>`; a bare `<repo>.git` stays.
fn main_root(common_dir: &str) -> String {
    let dir = common_dir.replace('\\', "/");
    let dir = dir.trim_end_matches('/');
    if basename(dir) == ".git" {
        dirname(dir)
    } else {
        dir.to_string()
    }
}

/// `parseWorktreeInfo(revParse, shortSha)`: None unless the three paths are there.
pub fn parse_worktree_info(rev_parse: &str, short_sha: &str) -> Option<GitWorktreeInfo> {
    let lines: Vec<&str> = rev_parse.trim().split('\n').map(str::trim).collect();
    let at = |i: usize| lines.get(i).copied().filter(|s| !s.is_empty());
    let (root, common, git_dir) = (at(0)?, at(1)?, at(2)?);
    let main = main_root(common);
    let repo = match basename(&main) {
        "" => main.clone(),
        b => b.to_string(),
    };
    Some(GitWorktreeInfo {
        root: root.to_string(),
        repo,
        repo_root: main,
        branch: at(3).filter(|r| *r != "HEAD").map(str::to_string),
        head: short_sha.trim().to_string(),
        linked: git_dir != common,
    })
}

/// The board card's worktree chip "(⑂ repo)" with its tooltip.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WorktreeChip {
    pub repo: String,
    pub title: String,
}

/// `WorktreeChip`: only for a linked worktree (its folder names the task, not the repo).
pub fn worktree_chip(info: Option<&GitWorktreeInfo>) -> Option<WorktreeChip> {
    let i = info.filter(|i| i.linked)?;
    let last = match &i.branch {
        Some(b) => format!("On {b}"),
        None => format!("Detached at {}", i.head),
    };
    Some(WorktreeChip {
        repo: i.repo.clone(),
        title: format!("Worktree of {}\n{}\nMain worktree: {}\n{last}", i.repo, i.root, i.repo_root),
    })
}

/// `gitInfoKey`: the cache key of a folder on a host ("local" when not remote).
pub fn git_info_key(cwd: &str, host: Option<&str>) -> String {
    format!("{} {cwd}", host.filter(|h| !h.is_empty()).unwrap_or("local"))
}

/// How often cached git info is probed again (an agent may switch branch).
pub const REFRESH_MS: u64 = 60_000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posix_paths() {
        assert_eq!(dirname("/a/b/.git"), "/a/b");
        assert_eq!(dirname("/.git"), "/");
        assert_eq!(dirname(".git"), ".");
        assert_eq!(basename("/a/b/"), "b");
        assert_eq!(main_root("C:\\w\\x\\.git\\"), "C:/w/x");
        assert_eq!(git_info_key("/w", None), "local /w");
        assert_eq!(git_info_key("/w", Some("me@vm")), "me@vm /w");
    }
}
