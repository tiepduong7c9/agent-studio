//! File paths in chat text → project files (CHAT-011/012). Port of
//! src/renderer/src/acp/file-refs.ts, checked against
//! docs/rewrite/fixtures/file-refs.json. Offsets are byte offsets (the TS
//! version uses UTF-16 units; they agree for ASCII text).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FileMatch {
    pub rel: String,
    pub abs: String,
}

/// Collapse "." and ".." segments in a posix path, keeping it absolute.
pub fn normalize_posix(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            s => out.push(s),
        }
    }
    format!("/{}", out.join("/"))
}

fn is_path_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "_@+.~/-".contains(c)
}

fn strip_trailing(s: &str) -> &str {
    s.trim_end_matches(|c: char| ").,;:'\"`]}!?".contains(c))
}

/// `\.[A-Za-z0-9]+$`
fn ends_with_extension(s: &str) -> bool {
    match s.rfind('.') {
        Some(d) => d + 1 < s.len() && s[d + 1..].bytes().all(|b| b.is_ascii_alphanumeric()),
        None => false,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathToken {
    pub index: usize,
    pub text: String,
}

/// Path-like tokens in a run of text with their byte offsets: tokens that
/// contain a "/" or end in an extension. A token right after ":" (the
/// "//host/…" of a URL) is skipped.
pub fn path_tokens(value: &str) -> Vec<PathToken> {
    let mut out = Vec::new();
    let mut it = value.char_indices().peekable();
    while let Some((start, c)) = it.next() {
        if !is_path_char(c) {
            continue;
        }
        let mut end = start + c.len_utf8();
        while let Some(&(j, d)) = it.peek() {
            if !is_path_char(d) {
                break;
            }
            end = j + d.len_utf8();
            it.next();
        }
        let core = strip_trailing(&value[start..end]);
        if core.is_empty() || (!core.contains('/') && !ends_with_extension(core)) {
            continue;
        }
        let prev = value[..start].chars().next_back();
        if prev == Some(':') || core.starts_with("//") {
            continue;
        }
        out.push(PathToken { index: start, text: core.to_string() });
    }
    out
}

/// `^[^/]*[^./]\.[A-Za-z][A-Za-z0-9]{0,9}$`
fn is_file_name(seg: &str) -> bool {
    let Some(dot) = seg.rfind('.') else { return false };
    let (stem, ext) = (&seg[..dot], &seg[dot + 1..]);
    let ext_ok =
        !ext.is_empty() && ext.len() <= 10 && ext.as_bytes()[0].is_ascii_alphabetic() && ext.bytes().all(|b| b.is_ascii_alphanumeric());
    let stem_ok = stem.chars().next_back().is_some_and(|c| c != '.' && c != '/');
    ext_ok && stem_ok
}

/// Whether a path is file-shaped enough to check on disk when it isn't in
/// the project index: a "/", no empty segments, a last segment with an
/// extension, not "~"-relative.
pub fn is_file_shaped(p: &str) -> bool {
    if p.starts_with('~') {
        return false;
    }
    let body = p.strip_prefix('/').unwrap_or(p);
    if !body.contains('/') {
        return false;
    }
    let segs: Vec<&str> = body.split('/').collect();
    if segs.iter().any(|s| s.is_empty()) {
        return false;
    }
    is_file_name(segs[segs.len() - 1])
}

/// Drop a trailing `:line[:col]`.
fn strip_line_ref(t: &str) -> &str {
    let digits_before = |s: &str| -> Option<usize> {
        let n = s.len() - s.trim_end_matches(|c: char| c.is_ascii_digit()).len();
        // Lazy: for an all-digit `s` the cut would underflow.
        (n > 0 && s[..s.len() - n].ends_with(':')).then(|| s.len() - n - 1)
    };
    match digits_before(t) {
        Some(cut) => {
            let head = &t[..cut];
            match digits_before(head) {
                Some(cut2) => &t[..cut2],
                None => head,
            }
        }
        None => t,
    }
}

type ExistsFn<'a> = Box<dyn Fn(&str) -> bool + 'a>;
type ProbeFn<'a> = Box<dyn Fn(&str) + 'a>;

/// Resolves raw path tokens to project files. See `makeMatcher` in file-refs.ts.
pub struct FileMatcher<'a> {
    files: &'a HashSet<String>,
    root: String,
    cwd: Option<String>,
    by_base: std::borrow::Cow<'a, BaseIndex>,
    exists: Option<ExistsFn<'a>>,
    probe: Option<ProbeFn<'a>>,
}

/// Basename → the one indexed file with it (None: ambiguous).
pub type BaseIndex = HashMap<String, Option<String>>;

/// The basename lookup of a file index. O(files): build it once per index
/// and reuse it with [`FileMatcher::with_base_index`] (a matcher is made for
/// every thread update).
pub fn base_index(files: &HashSet<String>) -> BaseIndex {
    let mut by_base = BaseIndex::new();
    // Insertion order doesn't matter: an ambiguous basename maps to None.
    for rel in files {
        let base = rel.rsplit('/').next().unwrap_or(rel).to_string();
        by_base.entry(base).and_modify(|v| *v = None).or_insert_with(|| Some(rel.clone()));
    }
    by_base
}

impl<'a> FileMatcher<'a> {
    pub fn new(files: &'a HashSet<String>, root: &str, cwd: Option<&str>) -> Self {
        Self::make(files, std::borrow::Cow::Owned(base_index(files)), root, cwd)
    }

    /// Like [`FileMatcher::new`] with a prebuilt [`base_index`] of `files`.
    pub fn with_base_index(files: &'a HashSet<String>, by_base: &'a BaseIndex, root: &str, cwd: Option<&str>) -> Self {
        Self::make(files, std::borrow::Cow::Borrowed(by_base), root, cwd)
    }

    fn make(files: &'a HashSet<String>, by_base: std::borrow::Cow<'a, BaseIndex>, root: &str, cwd: Option<&str>) -> Self {
        FileMatcher {
            files,
            root: root.trim_end_matches('/').to_string(),
            cwd: cwd.map(str::to_string),
            by_base,
            exists: None,
            probe: None,
        }
    }

    /// Files outside the index known to exist (absolute path).
    pub fn with_exists(mut self, f: impl Fn(&str) -> bool + 'a) -> Self {
        self.exists = Some(Box::new(f));
        self
    }

    /// Asked to check an absolute path on disk (async, best-effort).
    pub fn with_probe(mut self, f: impl Fn(&str) + 'a) -> Self {
        self.probe = Some(Box::new(f));
        self
    }

    fn rel_of(&self, abs: &str) -> Option<String> {
        abs.strip_prefix(&self.root)?.strip_prefix('/').filter(|r| !r.is_empty()).map(str::to_string)
    }

    fn hit(&self, rel: &str) -> Option<FileMatch> {
        self.files.contains(rel).then(|| FileMatch { rel: rel.to_string(), abs: format!("{}/{}", self.root, rel) })
    }

    pub fn resolve(&self, token: &str) -> Option<FileMatch> {
        let p = strip_line_ref(token);
        if p.is_empty() {
            return None;
        }
        let mut tries = Vec::new();
        if p.starts_with('/') {
            tries.push(normalize_posix(p));
        } else {
            if let Some(cwd) = &self.cwd {
                tries.push(normalize_posix(&format!("{cwd}/{p}")));
            }
            tries.push(normalize_posix(&format!("{}/{p}", self.root)));
        }
        for abs in &tries {
            if let Some(m) = self.rel_of(abs).and_then(|r| self.hit(&r)) {
                return Some(m);
            }
        }
        if !p.starts_with('/') && !p.contains('/') {
            if let Some(Some(rel)) = self.by_base.get(p) {
                return self.hit(rel);
            }
        }
        if !is_file_shaped(p) {
            return None;
        }
        for abs in &tries {
            let Some(rel) = self.rel_of(abs) else { continue };
            if self.exists.as_ref().is_some_and(|f| f(abs)) {
                return Some(FileMatch { rel, abs: abs.clone() });
            }
            if let Some(probe) = &self.probe {
                probe(abs);
            }
        }
        None
    }
}

/// Convenience for tests and callers that want the probed paths back.
pub fn resolve_all(
    files: &HashSet<String>,
    root: &str,
    cwd: Option<&str>,
    existing: &HashSet<String>,
    tokens: &[&str],
) -> Vec<(Option<FileMatch>, Vec<String>)> {
    let probed = RefCell::new(Vec::new());
    let m =
        FileMatcher::new(files, root, cwd).with_exists(|a| existing.contains(a)).with_probe(|a| probed.borrow_mut().push(a.to_string()));
    tokens
        .iter()
        .map(|t| {
            let r = m.resolve(t);
            (r, std::mem::take(&mut *probed.borrow_mut()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prebuilt_base_index_resolves_the_same() {
        let files: HashSet<String> = ["src/a.rs", "src/b.rs", "lib/b.rs", "README.md"].iter().map(|s| s.to_string()).collect();
        let by_base = base_index(&files);
        let fresh = FileMatcher::new(&files, "/p", Some("/p/src"));
        let shared = FileMatcher::with_base_index(&files, &by_base, "/p", Some("/p/src"));
        for t in ["a.rs", "b.rs", "README.md", "src/a.rs:3", "/p/lib/b.rs", "nope.rs", "../README.md"] {
            assert_eq!(fresh.resolve(t), shared.resolve(t), "{t}");
        }
        assert_eq!(by_base.get("b.rs"), Some(&None), "ambiguous basename");
    }

    #[test]
    fn line_refs() {
        assert_eq!(strip_line_ref("a.ts:10:2"), "a.ts");
        assert_eq!(strip_line_ref("a.ts:10"), "a.ts");
        assert_eq!(strip_line_ref("a.ts"), "a.ts");
        assert_eq!(strip_line_ref("a:b"), "a:b");
    }
}
