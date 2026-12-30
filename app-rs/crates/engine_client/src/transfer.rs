//! Moving agents (AGENT-008…010): the archive travels between a host's engine
//! and a file on this machine in 1 MB base64 chunks — Electron's
//! `downloadExport` / `uploadArchive` / `agents:stageImport` (acp-ipc.ts).
//! Blocking; callers run it on a background thread. Errors come back as the
//! text the dialogs show (`studio_core::transfer::transfer_error`).

use crate::api::{ExportResult, ImportPreview};
use crate::Client;
use serde_json::Value;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use studio_core::composer::base64_encode;
use studio_core::transfer::{base64_decode, transfer_error, CHUNK};

fn engine_err(e: crate::EngineError) -> String {
    transfer_error(&e.message)
}

fn io_err(what: &str, path: &Path, e: std::io::Error) -> String {
    format!("Couldn't {what} {}: {e}", path.display())
}

/// `dest` + ".part" (written first, renamed when complete).
fn part_of(dest: &Path) -> PathBuf {
    let mut s = dest.as_os_str().to_owned();
    s.push(".part");
    PathBuf::from(s)
}

/// Exports agent `id` on `c`'s host into `dest` on this machine. The engine's
/// transfer file is closed whatever happens; a half-written file is removed.
/// `progress(bytes so far, total)` after each chunk.
pub fn download_export(
    c: &Client,
    id: &str,
    include_history: bool,
    source_label: Option<&str>,
    app: Option<&Value>,
    dest: &Path,
    mut progress: impl FnMut(u64, u64),
) -> Result<ExportResult, String> {
    let res = c.export_agent(id, include_history, source_label, app).map_err(engine_err)?;
    let part = part_of(dest);
    let r = (|| {
        let mut f = std::fs::File::create(&part).map_err(|e| io_err("write", &part, e))?;
        let mut off = 0u64;
        while off < res.size {
            let b64 = c.read_transfer(&res.token, off, CHUNK).map_err(engine_err)?;
            if b64.is_empty() {
                return Err("The export ended early. Try again.".to_string());
            }
            let buf = base64_decode(&b64).ok_or_else(|| "The engine sent a damaged chunk. Try again.".to_string())?;
            f.write_all(&buf).map_err(|e| io_err("write", &part, e))?;
            off += buf.len() as u64;
            progress(off, res.size);
        }
        f.sync_all().map_err(|e| io_err("write", &part, e))?;
        std::fs::rename(&part, dest).map_err(|e| io_err("save", dest, e))
    })();
    let _ = c.close_transfer(&res.token);
    if let Err(e) = r {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    Ok(res)
}

/// Sends the archive `file` to `c`'s engine; returns its transfer token.
pub fn upload_archive(c: &Client, file: &Path) -> Result<String, String> {
    let mut f = std::fs::File::open(file).map_err(|e| io_err("read", file, e))?;
    let token = c.begin_import().map_err(engine_err)?;
    let r = (|| {
        let mut buf = vec![0u8; CHUNK];
        loop {
            let n = read_full(&mut f, &mut buf).map_err(|e| io_err("read", file, e))?;
            if n == 0 {
                return Ok(());
            }
            c.write_import(&token, &base64_encode(&buf[..n])).map_err(engine_err)?;
        }
    })();
    match r {
        Ok(()) => Ok(token),
        Err(e) => {
            let _ = c.close_transfer(&token);
            Err(e)
        }
    }
}

/// Fills `buf` as far as the file goes (a short read only at the end).
fn read_full(f: &mut std::fs::File, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

/// An archive staged on a target host: its token there, the engine's preview
/// and the host's agent names (for the name check).
#[derive(Clone, Debug)]
pub struct Staged {
    pub token: String,
    pub preview: ImportPreview,
    pub taken_names: Vec<String>,
}

/// Upload + preview (`agents:stageImport`); the staged copy is closed again
/// if the preview fails.
pub fn stage(c: &Client, file: &Path) -> Result<Staged, String> {
    let token = upload_archive(c, file)?;
    let r = c.inspect_import(&token).and_then(|p| Ok((p, c.list_agents()?)));
    match r {
        Ok((preview, agents)) => Ok(Staged { token, preview, taken_names: agents.into_iter().map(|a| a.name).collect() }),
        Err(e) => {
            let _ = c.close_transfer(&token);
            Err(engine_err(e))
        }
    }
}

/// A temp file for Copy's export (deleted when the dialog closes).
pub fn copy_temp_file(nonce: u64) -> PathBuf {
    std::env::temp_dir().join(format!("agent-studio-copy-{nonce:016x}.{}", studio_core::transfer::FILE_EXT))
}
