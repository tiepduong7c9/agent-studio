//! Reading chat images (MEDIA-001…MEDIA-004).
//!
//! A failed read returns `Err(Some(reason))` with the text Electron's
//! placeholder shows after "Couldn't load the image (…)": the media
//! protocol's status and body, e.g. `404 ENOENT: no such file or directory,
//! stat '/p/x.png'` or `404 Path is outside the project folder`;
//! `Err(None)` when Electron would have no reason to show (a web image).

use std::io::{ErrorKind, Read};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Cap on an image's bytes (Electron's `MAX_IMAGE_FILE_SIZE`, 25 MB): the
/// chat never holds a bigger file in memory.
pub const MAX_IMAGE_BYTES: u64 = 25 * 1024 * 1024;

pub type ReadResult = Result<Vec<u8>, Option<String>>;

/// The folder a session's files are read through: confined to `root`, local
/// or (Phase 3) on an SSH host. `Send + Sync`: reads run on background threads.
pub trait MediaProvider: Send + Sync {
    /// The folder reads are confined to (absolute, posix, no trailing slash).
    fn root(&self) -> &str;
    /// Local files can be revealed in the OS file manager (MEDIA-006).
    fn is_local(&self) -> bool;
    /// Read a whole file of at most `max` bytes.
    fn read(&self, abs: &str, max: u64) -> ReadResult;
}

/// A local folder (port of `providers/local.ts` `confine` + `mediaFileSize`).
pub struct LocalFs {
    root: String,
}

impl LocalFs {
    pub fn new(root: &str) -> Self {
        let t = root.trim_end_matches('/');
        LocalFs { root: if t.is_empty() { "/".into() } else { t.into() } }
    }

    /// `path.resolve(p)` (lexical: `.`/`..` collapsed, symlinks not followed),
    /// then it must be the root or under it.
    fn confine(&self, p: &str) -> Result<PathBuf, String> {
        let mut out = PathBuf::from("/");
        for c in Path::new(p).components() {
            match c {
                Component::ParentDir => {
                    out.pop();
                }
                Component::Normal(s) => out.push(s),
                _ => {}
            }
        }
        let root = Path::new(&self.root);
        if out == root || out.starts_with(root) {
            Ok(out)
        } else {
            Err("Path is outside the project folder".into())
        }
    }
}

/// Node's `fs.stat` error text for an io error: `ENOENT: no such file or
/// directory, stat '<path>'`.
pub fn node_stat_error(e: &std::io::Error, path: &Path) -> String {
    let (code, msg) = match e.kind() {
        ErrorKind::NotFound => ("ENOENT", "no such file or directory"),
        ErrorKind::PermissionDenied => ("EACCES", "permission denied"),
        ErrorKind::NotADirectory => ("ENOTDIR", "not a directory"),
        _ => return format!("{e}, stat '{}'", path.display()),
    };
    format!("{code}: {msg}, stat '{}'", path.display())
}

/// "File is too large to display (30.0 MB)" (`readFileBase64`'s text).
pub fn too_large(size: u64) -> String {
    format!("File is too large to display ({:.1} MB)", size as f64 / 1024.0 / 1024.0)
}

impl MediaProvider for LocalFs {
    fn root(&self) -> &str {
        &self.root
    }

    fn is_local(&self) -> bool {
        true
    }

    fn read(&self, abs: &str, max: u64) -> ReadResult {
        let path = self.confine(abs).map_err(|e| Some(format!("404 {e}")))?;
        let meta = std::fs::metadata(&path).map_err(|e| Some(format!("404 {}", node_stat_error(&e, &path))))?;
        // Electron streams a directory's "bytes" and the stream errors: no reason.
        if !meta.is_file() {
            return Err(None);
        }
        if meta.len() > max {
            return Err(Some(too_large(meta.len())));
        }
        let mut buf = Vec::with_capacity(meta.len() as usize);
        let f = std::fs::File::open(&path).map_err(|e| Some(format!("500 {e}")))?;
        f.take(max + 1).read_to_end(&mut buf).map_err(|e| Some(format!("500 {e}")))?;
        if buf.len() as u64 > max {
            return Err(Some(too_large(buf.len() as u64)));
        }
        Ok(buf)
    }
}

/// Download an https image (redirects to https only, 20 s, at most `max`
/// bytes). Uses the system `curl` (macOS and Linux desktops ship it), so the
/// app carries no TLS stack of its own yet; errors carry no reason, as in
/// Electron, and are logged.
pub fn fetch_https(url: &str, max: u64) -> ReadResult {
    if !url.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("https://")) {
        return Err(None);
    }
    let out = Command::new("curl")
        .args(["--silent", "--show-error", "--fail", "--location", "--proto", "=https", "--proto-redir", "=https"])
        .args(["--max-time", &REMOTE_TIMEOUT.as_secs().to_string(), "--max-filesize", &max.to_string()])
        .args(["--user-agent", "Mozilla/5.0 (AgentStudio)", "--output", "-", "--", url])
        .stdin(Stdio::null())
        .output();
    match out {
        Ok(o) if o.status.success() && o.stdout.len() as u64 <= max => Ok(o.stdout),
        Ok(o) => {
            eprintln!("[images] {url}: {}", String::from_utf8_lossy(&o.stderr).trim());
            Err(None)
        }
        Err(e) => {
            eprintln!("[images] {url}: can't run curl: {e}");
            Err(None)
        }
    }
}

const REMOTE_TIMEOUT: Duration = Duration::from_secs(20);

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("host-media-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn local_reads_are_confined_and_explain_failures() {
        let d = tmp("local");
        let root = d.to_str().unwrap();
        std::fs::write(d.join("a.png"), b"png").unwrap();
        std::fs::create_dir(d.join("dir")).unwrap();
        let fs = LocalFs::new(&format!("{root}/"));
        assert_eq!(fs.root(), root);
        assert_eq!(fs.read(&format!("{root}/a.png"), 100), Ok(b"png".to_vec()));
        assert_eq!(fs.read(&format!("{root}/dir/../a.png"), 100), Ok(b"png".to_vec()));
        let missing = format!("{root}/missing.png");
        assert_eq!(fs.read(&missing, 100), Err(Some(format!("404 ENOENT: no such file or directory, stat '{missing}'"))));
        assert_eq!(fs.read(&format!("{root}/../x.png"), 100), Err(Some("404 Path is outside the project folder".into())));
        assert_eq!(fs.read(&format!("{root}x/a.png"), 100), Err(Some("404 Path is outside the project folder".into())));
        assert_eq!(fs.read(&format!("{root}/dir"), 100), Err(None));
        assert_eq!(fs.read(&format!("{root}/a.png"), 2), Err(Some("File is too large to display (0.0 MB)".into())));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn only_https_is_fetched() {
        assert_eq!(fetch_https("http://example.com/a.png", 10), Err(None));
        assert_eq!(too_large(30 * 1024 * 1024), "File is too large to display (30.0 MB)");
    }
}
