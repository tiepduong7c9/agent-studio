//! Moving agents between hosts (P2-M8: AGENT-008 Export, AGENT-009 Import,
//! AGENT-010 Copy to host). Port of `src/renderer/src/agent-transfer.ts` and
//! the inline logic of `AgentTransferDialog.tsx` / `acp-ipc.ts` (transcribed
//! in `tests/unit/agent-transfer.mjs`); fixture `agent-transfer.json`. The
//! engine's reply types live here too, so the dialogs' logic can read them.
//! No IO: the chunked transport is `engine_client::transfer`.

use crate::agents::{ipc_error, AgentInfo};
use crate::characters::{to_animal, Character};
use crate::links::js_space;
use crate::session::{host_label, SessionMeta};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// The archive's file extension (without the dot).
pub const FILE_EXT: &str = "agent-studio-agent";

/// Bytes per `readTransfer` / `writeImport` call (Electron's TRANSFER_CHUNK).
pub const CHUNK: usize = 1024 * 1024;

pub const WHAT_MOVES: &str = "Its role, memory, state/, skills and CLAUDE.md move. Clones in repos/ are cloned again on its first task. Task worktrees, open tasks, caches, credentials and chat history (session transcripts) stay behind.";

pub const HISTORY_LABEL: &str = "Include history";
pub const HISTORY_HELP: &str =
    " — the git history of its home (every change to its role and memory). Without it, the import starts a fresh history.";

pub const NO_FOLDERS: &str = "None: it can only use its own home.";
pub const DELETE_ORIGINAL_HELP: &str = " — asks to confirm; its home goes to the trash there.";
pub const NO_OTHER_HOST: &str = "There is no other host to copy it to. Connect an SSH host first.";
pub const TOO_OLD: &str = "This host's Agent Studio engine is too old to move agents. Reconnect it to update the engine.";
pub const NOT_FOUND: &str = "This agent was not found. Is its host connected?";
/// The Rust app until Phase 3 (SSH): "Copy to host…" has no other host to offer.
pub const REMOTE_LATER: &str = "Remote hosts come with Phase 3";

// ── the engine's replies (ENGINE-PROTOCOL §3.3) ─────────────────────────────

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestSource {
    #[serde(default)]
    pub hostname: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub home: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestAgent {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub allowed_folders: Vec<String>,
    #[serde(default)]
    pub allow_gh: bool,
    #[serde(default)]
    pub account_id: Option<String>,
    #[serde(default)]
    pub account_name: Option<String>,
    #[serde(default)]
    pub setup_done: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Permissions {
    #[serde(default)]
    pub ask: Vec<String>,
    #[serde(default)]
    pub deny: Vec<String>,
}

/// `manifest.json` of an archive (format 1, `engine/src/acp/agent-archive.ts`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub exported_at: String,
    #[serde(default)]
    pub engine_version: String,
    #[serde(default)]
    pub source: ManifestSource,
    #[serde(default)]
    pub includes_history: bool,
    #[serde(default)]
    pub agent: ManifestAgent,
    #[serde(default)]
    pub permissions: Permissions,
    /// The app's data: `{ character?: { name, role, look } }`.
    #[serde(default)]
    pub app: Option<Value>,
}

/// `exportAgent`'s reply.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub token: String,
    pub size: u64,
    #[serde(default)]
    pub file_name: String,
    #[serde(default)]
    pub manifest: Manifest,
    /// `<path> — <why>` per left-out entry.
    #[serde(default)]
    pub skipped: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct FolderCheck {
    pub path: String,
    #[serde(default)]
    pub exists: bool,
}

/// `inspectImport`'s reply: the archive previewed on the target host.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    pub manifest: Manifest,
    #[serde(default)]
    pub suggested_name: String,
    #[serde(default)]
    pub name_taken: bool,
    #[serde(default)]
    pub folders: Vec<FolderCheck>,
    #[serde(default)]
    pub account_match: Option<String>,
    #[serde(default)]
    pub files: u64,
    #[serde(default)]
    pub bytes: u64,
}

// ── agent-transfer.ts ───────────────────────────────────────────────────────

/// One allowed folder of the source agent, remapped to the target host.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct FolderRow {
    /// The folder on the source host.
    pub source: String,
    /// The folder to allow on the target host (editable).
    pub target: String,
    /// Whether `source` exists as a folder on the target host.
    pub exists: bool,
    /// Dropped: the imported agent won't get it.
    pub removed: bool,
}

/// JS `String.prototype.trim`.
pub fn js_trim(s: &str) -> &str {
    s.trim_matches(js_space)
}

/// The rows the dialog starts with: same path on the target, kept.
pub fn folder_rows(folders: &[FolderCheck]) -> Vec<FolderRow> {
    folders.iter().map(|f| FolderRow { source: f.path.clone(), target: f.path.clone(), exists: f.exists, removed: false }).collect()
}

/// A kept row whose target is empty, or still the source path that doesn't
/// exist on the target host.
pub fn row_flagged(r: &FolderRow) -> bool {
    if r.removed {
        return false;
    }
    let t = js_trim(&r.target);
    t.is_empty() || (t == r.source && !r.exists)
}

/// Why Import is disabled ([] = ready). `taken` = the target host's agent
/// names (compared case-insensitively).
pub fn import_blockers(name: &str, taken: &[String], rows: &[FolderRow]) -> Vec<String> {
    let mut out = Vec::new();
    let n = js_trim(name);
    if n.is_empty() {
        out.push("Give the agent a name.".to_string());
    } else {
        let low = n.to_lowercase();
        if taken.iter().any(|t| js_trim(t).to_lowercase() == low) {
            out.push(format!("An agent named “{n}” already exists there."));
        }
    }
    let flagged = rows.iter().filter(|r| row_flagged(r)).count();
    if flagged == 1 {
        out.push("A folder doesn’t exist on the target host: change its path or remove it.".into());
    } else if flagged > 1 {
        out.push(format!("{flagged} folders don’t exist on the target host: change their paths or remove them."));
    }
    out
}

/// What `importAgent` gets.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportOptions {
    pub name: String,
    pub account_id: Option<String>,
    pub allow_gh: bool,
    pub allowed_folders: Vec<String>,
}

/// Kept folders' targets: trimmed, no trailing slash (`/` stays), de-duplicated.
pub fn import_options(name: &str, account_id: Option<&str>, allow_gh: bool, rows: &[FolderRow]) -> ImportOptions {
    let mut folders: Vec<String> = Vec::new();
    for r in rows.iter().filter(|r| !r.removed) {
        let t = js_trim(&r.target);
        let stripped = t.trim_end_matches('/');
        let t = if !stripped.is_empty() {
            stripped
        } else if !t.is_empty() {
            "/"
        } else {
            ""
        };
        if !t.is_empty() && !folders.iter().any(|f| f == t) {
            folders.push(t.to_string());
        }
    }
    ImportOptions { name: js_trim(name).to_string(), account_id: account_id.map(str::to_string), allow_gh, allowed_folders: folders }
}

/// Hosts an agent on `source` (None = this computer) can be copied to.
pub fn copy_targets(source: Option<&str>, remote_hosts: &[String]) -> Vec<Option<String>> {
    std::iter::once(None).chain(remote_hosts.iter().map(|h| Some(h.clone()))).filter(|h| h.as_deref() != source).collect()
}

/// Why the agent can't be exported / copied now (a session of it on its host
/// is mid-turn or waiting), or None.
pub fn busy_reason(id: &str, name: &str, host: Option<&str>, sessions: &[SessionMeta]) -> Option<String> {
    let busy: Vec<&SessionMeta> = sessions
        .iter()
        .filter(|s| s.agent_id.as_deref() == Some(id) && s.host.as_deref() == host && s.status == "running")
        .filter(|s| matches!(s.claude_status.as_deref(), Some("working" | "waiting")))
        .collect();
    if busy.is_empty() {
        return None;
    }
    let tasks = busy.iter().filter(|s| s.agent_task.is_some()).count();
    let what = if busy.len() > tasks {
        if tasks > 0 {
            "its chat and tasks are".to_string()
        } else {
            "its chat is".to_string()
        }
    } else if tasks == 1 {
        "a task is".to_string()
    } else {
        format!("{tasks} tasks are")
    };
    Some(format!("{name} is busy ({what} running). Wait until it is idle, then try again."))
}

// ── the dialogs' inline logic ───────────────────────────────────────────────

/// `HOST_NAME`.
pub fn host_name(host: Option<&str>) -> String {
    match host {
        Some(h) if !h.is_empty() => host_label(Some(h)),
        _ => "this computer".into(),
    }
}

/// The save dialog's default file name (`acp-ipc.ts` agents:export).
pub fn export_file_name(name: &str) -> String {
    let mut safe = String::new();
    let mut in_run = false;
    for c in js_trim(name).chars() {
        let bad = matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || (c as u32) < 0x20;
        if bad {
            if !in_run {
                safe.push('-');
            }
            in_run = true;
        } else {
            safe.push(c);
            in_run = false;
        }
    }
    let safe = safe.trim_start_matches('.');
    format!("{}.{FILE_EXT}", if safe.is_empty() { "agent" } else { safe })
}

/// `n / unit` to one decimal, a tie rounded up (JS `toFixed(1)`).
fn tenths(n: u64, unit: u64) -> String {
    let t = (n as u128 * 20 + unit as u128) / (unit as u128 * 2);
    format!("{}.{}", t / 10, t % 10)
}

/// `sizeLabel`.
pub fn size_label(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{} KB", tenths(n, 1024))
    } else {
        format!("{} MB", tenths(n, 1024 * 1024))
    }
}

/// `transferTooOld` then `ipcError`: an engine without the transfer commands
/// answers "unknown command".
pub fn transfer_error(msg: &str) -> String {
    if msg.to_lowercase().contains("unknown command") {
        return TOO_OLD.into();
    }
    ipc_error(msg)
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SkippedRow {
    pub path: String,
    pub why: String,
}

/// `SkippedList`: "<path> — <why>".
pub fn skipped_row(s: &str) -> SkippedRow {
    match s.split_once(" — ") {
        Some((p, w)) => SkippedRow { path: p.into(), why: w.into() },
        None => SkippedRow { path: s.into(), why: String::new() },
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ExportTexts {
    pub title: String,
    pub detail: String,
}

/// The export dialog's title and line (`done` = saved path and size).
pub fn export_texts(name: Option<&str>, host: Option<&str>, done: Option<(&str, u64)>) -> ExportTexts {
    ExportTexts {
        title: name.map_or("Export agent".into(), |n| format!("Export “{n}”")),
        detail: match done {
            Some((path, size)) => {
                format!("Saved to {path} ({}). Import it on any host with Team → Import agent….", size_label(size))
            }
            None => format!("Saves the agent from {} to one .{FILE_EXT} file you can import on another host.", host_name(host)),
        },
    }
}

/// The line under a flagged row (None when not flagged).
pub fn flag_text(r: &FolderRow, host: Option<&str>, flagged: bool) -> Option<String> {
    flagged.then(|| {
        if js_trim(&r.target).is_empty() {
            "Enter a folder, or remove it.".into()
        } else {
            format!("Not a folder on {}.", host_name(host))
        }
    })
}

/// Where the import / copy dialog is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Picking a file / exporting the original.
    Source,
    /// Uploading to the target host and previewing there.
    Staging,
    Form,
    Importing,
    Done,
}

impl Phase {
    pub fn parse(s: &str) -> Phase {
        match s {
            "source" => Phase::Source,
            "staging" => Phase::Staging,
            "importing" => Phase::Importing,
            "done" => Phase::Done,
            _ => Phase::Form,
        }
    }
    pub fn busy(self) -> bool {
        matches!(self, Phase::Source | Phase::Staging | Phase::Importing)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportChrome {
    pub title: String,
    pub host_label: String,
    pub button: String,
    pub source_line: String,
    pub done_title: String,
}

/// The import / copy dialog's title, host label, button and waiting line.
pub fn import_chrome(copy_name: Option<&str>, copying: bool, phase: Phase) -> ImportChrome {
    let verb = if copying { "Copy" } else { "Import" };
    ImportChrome {
        title: if copying { format!("Copy “{}” to another host", copy_name.unwrap_or("…")) } else { "Import agent".into() },
        host_label: if copying { "Copy to" } else { "Import to" }.into(),
        button: if phase == Phase::Importing { format!("{}…", if copying { "Copying" } else { "Importing" }) } else { verb.into() },
        source_line: if copying { format!("Exporting {}…", copy_name.unwrap_or("the agent")) } else { "Choose an agent file…".into() },
        done_title: if copying { "Copied" } else { "Imported" }.into(),
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportNotes {
    pub name_taken: Option<String>,
    pub account: Option<String>,
    pub permissions: String,
}

/// The notes under the name and the account picker.
pub fn import_notes(
    manifest_name: &str,
    account_name: Option<&str>,
    account_match: Option<&str>,
    name_taken: bool,
    host: Option<&str>,
) -> ImportNotes {
    let h = host_name(host);
    ImportNotes {
        name_taken: name_taken
            .then(|| format!("“{manifest_name}” already exists on {h}: it gets a new name, and the existing agent is left alone.")),
        account: match (account_name.filter(|a| !a.is_empty()), account_match) {
            (Some(a), None) => Some(format!("It ran on the account “{a}”, which {h} doesn’t have.")),
            _ => None,
        },
        permissions: format!("Its permission files are made fresh on {h} (as for a new agent), keeping its own deny and ask rules."),
    }
}

/// The source line: "<file> · from <source> · exported <when> · with history · N files".
pub fn source_line(file_name: Option<&str>, p: &ImportPreview, exported: Option<&str>) -> String {
    let m = &p.manifest;
    let from = m.source.label.as_deref().filter(|l| !l.is_empty()).unwrap_or(if m.source.hostname.is_empty() {
        "another host"
    } else {
        &m.source.hostname
    });
    let mut s = file_name.map(|f| format!("{f} · ")).unwrap_or_default();
    s.push_str(&format!("from {from}"));
    if let Some(e) = exported {
        s.push_str(&format!(" · exported {e}"));
    }
    s.push_str(&format!(" · {} · {} files", if m.includes_history { "with history" } else { "without history" }, p.files));
    s
}

/// The done step's line.
pub fn done_text(agent: &AgentInfo, host: Option<&str>) -> String {
    format!(
        "“{}” now lives on {} (home {}).{}",
        agent.name,
        host_name(host),
        agent.home,
        if agent.setup_done { "" } else { " It has no ROLE.md yet: its chat starts with the setup interview." }
    )
}

/// The character re-created for an imported agent (fixture shape; `look`
/// None = the caller picks a random face).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ImportedCharacter {
    pub name: String,
    pub role: String,
    pub look: Option<&'static str>,
    pub agent: crate::characters::AgentRef,
}

pub fn imported_character(agent: &AgentInfo, host: Option<&str>, app: Option<&Value>) -> ImportedCharacter {
    let saved = app.and_then(|a| a.get("character")).filter(|c| !c.is_null());
    let role = saved.and_then(|c| c.get("role")).and_then(Value::as_str).map_or(agent.role.clone(), str::to_string);
    let look = saved.and_then(|c| c.get("look")).map(to_animal);
    ImportedCharacter {
        name: agent.name.clone(),
        role,
        look,
        agent: crate::characters::AgentRef { id: agent.id.clone(), host: host.map(str::to_string) },
    }
}

/// The preview face: the saved look, else one derived from the name.
pub fn preview_look(app: Option<&Value>, name: &str) -> &'static str {
    match app.and_then(|a| a.get("character")).and_then(|c| c.get("look")).filter(|l| !l.is_null()) {
        Some(l) => to_animal(l),
        None => to_animal(&Value::String(name.to_string())),
    }
}

/// What an export carries of the agent's character.
pub fn app_data(c: Option<&Character>) -> Option<Value> {
    c.map(|c| json!({ "character": { "name": c.name, "role": c.role, "look": c.look } }))
}

/// Standard base64 (with or without padding; whitespace ignored) → bytes;
/// None on a character outside the alphabet.
pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let mut acc: u32 = 0;
    let mut bits = 0u32;
    for b in s.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::composer::base64_encode;

    #[test]
    fn base64_round_trip() {
        for n in 0..70usize {
            let bytes: Vec<u8> = (0..n).map(|i| (i * 37 + 11) as u8).collect();
            assert_eq!(base64_decode(&base64_encode(&bytes)).unwrap(), bytes, "{n}");
        }
        assert_eq!(base64_decode("aGk=").unwrap(), b"hi");
        assert_eq!(base64_decode("aGk").unwrap(), b"hi");
        assert!(base64_decode("a$b").is_none());
    }

    #[test]
    fn sizes() {
        assert_eq!(size_label(1280), "1.3 KB");
        assert_eq!(size_label(u64::MAX / 4).split(' ').nth(1), Some("MB"));
    }
}
