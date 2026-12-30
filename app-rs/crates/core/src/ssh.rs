//! P3-M1 (SSH-001…003, SSH-006; PLAN D25, D27): the pure half of the SSH
//! layer. The app drives the system OpenSSH client (`host::ssh`): one
//! ControlMaster process per host, every remote command a mux client over it.
//! Everything here is text in, text out — host identity, the port rule, shell
//! quoting, the `ssh` argument lists, what an askpass prompt is asking, what
//! ssh's stderr means, the Keychain tool's input / output, Electron's saved
//! hosts — and is checked by unit tests and the shared fixture `ssh.json`.

use serde::{Deserialize, Serialize};

pub const DEFAULT_PORT: u16 = 22;

/// TCP connect + banner timeout (Electron's ssh2 `readyTimeout` was 15 s).
pub const CONNECT_TIMEOUT_S: u32 = 15;
/// Keepalives on the master: a silently dead network is noticed after
/// interval × count seconds (the process dying is noticed at once).
pub const ALIVE_INTERVAL_S: u32 = 5;
pub const ALIVE_COUNT: u32 = 3;

/// Output caps of a remote command (Electron: 4 MB default, 16 MB git status,
/// 64 MB reads).
pub const CAP_DEFAULT: usize = 4 * 1024 * 1024;
pub const CAP_STATUS: usize = 16 * 1024 * 1024;
pub const CAP_READ: usize = 64 * 1024 * 1024;

/// The Keychain service name the app saves SSH secrets under.
pub const KEYCHAIN_SERVICE: &str = "Agent Studio SSH";

/// macOS caps a Unix socket path at 104 bytes (with the NUL); ssh binds the
/// ControlPath plus a 17-byte random suffix first, then renames it.
pub const SOCKET_PATH_MAX: usize = 103;
pub const CONTROL_SUFFIX: usize = 17;

// ── small rules (fixture ssh.json) ──────────────────────────────────────────

/// POSIX single quotes (ssh-exec.ts `shellQuote`).
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// A command run in a login shell on the host, so the user's PATH (node,
/// git, claude) is there (Electron's `sh -lc`).
pub fn sh_lc(command: &str) -> String {
    format!("sh -lc {}", shell_quote(command))
}

/// SshDialog's port rule, `parseInt(text, 10) || 22`, plus: outside 1…65535 → 22.
pub fn port_of(text: &str) -> u16 {
    let t = text.trim_start();
    let (neg, digits) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let n: String = digits.chars().take_while(|c| c.is_ascii_digit()).collect();
    if n.is_empty() || neg {
        return DEFAULT_PORT;
    }
    match n.parse::<u32>() {
        Ok(v) if (1..=65535).contains(&v) => v as u16,
        _ => DEFAULT_PORT,
    }
}

/// Electron's host key, "user@host" (remote-hosts.ts `keyFor`).
pub fn key_for(user: &str, host: &str) -> String {
    format!("{user}@{host}")
}

/// The Rust app's host identity: Electron's key for port 22 (so its pins,
/// board columns and session `host` fields still match), "user@host:port"
/// otherwise — two hosts differing only in port no longer collide (Electron
/// bug 4, PLAN Phase 3).
pub fn host_id(user: &str, host: &str, port: u16) -> String {
    if port == DEFAULT_PORT {
        key_for(user, host)
    } else {
        format!("{user}@{host}:{port}")
    }
}

/// ipc.ts `expandRemote`.
pub fn expand_remote(home: &str, p: &str) -> String {
    if p == "~" {
        return home.to_string();
    }
    match p.strip_prefix("~/") {
        Some(rest) => format!("{}/{rest}", home.trim_end_matches('/')),
        None => p.to_string(),
    }
}

/// providers/ssh.ts `joinPosix`.
pub fn join_posix(dir: &str, name: &str) -> String {
    if dir == "/" {
        format!("/{name}")
    } else {
        format!("{}/{name}", dir.trim_end_matches('/'))
    }
}

/// SSH-010's New folder name: one path segment.
pub fn folder_name_ok(name: &str) -> bool {
    !(name.is_empty() || name.contains('/') || name == "." || name == "..")
}

/// A local path typed in the dialog: `~` / `~/…` against the local home
/// (Electron's `expandHome`).
pub fn expand_local(path: &str, home: &str) -> String {
    let p = path.trim();
    if p == "~" {
        return home.to_string();
    }
    match p.strip_prefix("~/") {
        Some(rest) => format!("{}/{rest}", home.trim_end_matches('/')),
        None => p.to_string(),
    }
}

// ── saved hosts (SSH-006, D27) ──────────────────────────────────────────────

/// One saved host: Electron's `remote-hosts.json` record (minus the
/// encrypted password, D27) plus an optional `alias` — the `~/.ssh/config`
/// Host the user typed, which is what ssh is given (so ProxyJump etc. apply),
/// while `host` is its resolved HostName (Electron's key stays the same).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedHost {
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    pub username: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub private_key_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    /// P3-M2 (SSH-006/009): false after Disconnect — kept in the list, not
    /// reconnected on launch. Absent (Electron's records) = reconnect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_connect: Option<bool>,
}

impl SavedHost {
    /// SSH-006: reconnected on launch unless the user disconnected it.
    pub fn reconnects_on_launch(&self) -> bool {
        self.auto_connect != Some(false)
    }

    pub fn port(&self) -> u16 {
        self.port.unwrap_or(DEFAULT_PORT)
    }

    pub fn id(&self) -> String {
        host_id(&self.username, &self.host, self.port())
    }

    /// What ssh connects to.
    pub fn destination(&self) -> &str {
        self.alias.as_deref().unwrap_or(&self.host)
    }

    /// How the UI names it: the alias when there is one, else user@host[:port].
    pub fn label(&self) -> String {
        match &self.alias {
            Some(a) => a.clone(),
            None => self.id(),
        }
    }

    pub fn target(&self, home: &str) -> Target {
        Target {
            id: self.id(),
            label: self.label(),
            destination: self.destination().to_string(),
            user: Some(self.username.clone()),
            port: Some(self.port()),
            identity: self.private_key_path.as_deref().filter(|p| !p.trim().is_empty()).map(|p| expand_local(p, home)),
        }
    }
}

/// The records of a `remote-hosts.json` (Electron's or the Rust app's own):
/// not JSON or not an array → none; records without a host or username, or
/// with a port that isn't 1…65535, are dropped / lose the port; `passwordEnc`
/// is never read (Electron's key is Electron's, D27).
pub fn parse_saved_hosts(text: &str) -> Vec<SavedHost> {
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(text) else { return Vec::new() };
    let mut out = Vec::new();
    for h in items {
        let s = |k: &str| h.get(k).and_then(|v| v.as_str()).map(str::to_string);
        let (Some(host), Some(username)) = (s("host"), s("username")) else { continue };
        if host.trim().is_empty() || username.trim().is_empty() {
            continue;
        }
        let port = h.get("port").and_then(|v| v.as_u64()).filter(|p| (1..=65535).contains(p)).map(|p| p as u16);
        out.push(SavedHost {
            host,
            port,
            username,
            private_key_path: s("privateKeyPath").filter(|p| !p.is_empty()),
            alias: s("alias").filter(|a| !a.trim().is_empty()),
            auto_connect: h.get("autoConnect").and_then(|v| v.as_bool()),
        });
    }
    out
}

pub fn saved_hosts_json(hosts: &[SavedHost]) -> String {
    serde_json::to_string_pretty(hosts).unwrap_or_else(|_| "[]".into())
}

/// Remember a host after a successful connect: replaces the record with the
/// same identity (user, host, port), else appends.
pub fn upsert_host(hosts: &mut Vec<SavedHost>, h: SavedHost) {
    let id = h.id();
    match hosts.iter_mut().find(|x| x.id() == id) {
        Some(x) => *x = h,
        None => hosts.push(h),
    }
}

/// D27: Electron's saved hosts merged in — the ones the Rust app doesn't have
/// yet (by identity) are added, ours are never overwritten. Returns how many
/// were added.
pub fn import_hosts(hosts: &mut Vec<SavedHost>, electron: &[SavedHost]) -> usize {
    let mut added = 0;
    for h in electron {
        if !hosts.iter().any(|x| x.id() == h.id()) {
            hosts.push(h.clone());
            added += 1;
        }
    }
    added
}

// ── the Connect dialog (SSH-001) ────────────────────────────────────────────

/// What the dialog's fields say to connect to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormTarget {
    pub destination: String,
    pub user: Option<String>,
    pub port: Option<u16>,
    /// As typed (saved like this); `Target::identity` has it expanded.
    pub key_path: Option<String>,
}

/// Connect is enabled once Host is filled (Electron also wants Username; here
/// it may stay empty for a `~/.ssh/config` alias that names its User — ssh
/// then uses the config's or the local user name) and nothing is connecting.
pub fn connect_enabled(host: &str, connecting: bool) -> bool {
    !host.trim().is_empty() && !connecting
}

/// The dialog's fields as a destination. "user@host" in Host fills an empty
/// Username; an empty Port leaves it to the ssh config (22 by default),
/// anything else follows [`port_of`].
pub fn form_target(host: &str, port: &str, username: &str, key: &str) -> Result<FormTarget, String> {
    let mut dest = host.trim().to_string();
    let mut user = username.trim().to_string();
    if user.is_empty() {
        if let Some((u, h)) = dest.rsplit_once('@') {
            user = u.to_string();
            dest = h.to_string();
        }
    }
    if dest.is_empty() {
        return Err("Enter a host.".into());
    }
    if dest.chars().any(char::is_whitespace) || dest.starts_with('-') {
        return Err(format!("“{dest}” isn't a host name."));
    }
    if user.chars().any(char::is_whitespace) || user.starts_with('-') {
        return Err(format!("“{user}” isn't a user name."));
    }
    let port = if port.trim().is_empty() { None } else { Some(port_of(port)) };
    let key = key.trim();
    Ok(FormTarget {
        destination: dest,
        user: (!user.is_empty()).then_some(user),
        port,
        key_path: (!key.is_empty()).then(|| key.to_string()),
    })
}

/// `ssh -G` output: the user, host name and port ssh would really use.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Resolved {
    pub user: String,
    pub hostname: String,
    pub port: u16,
}

pub fn parse_resolved(text: &str) -> Option<Resolved> {
    let mut r = Resolved { port: DEFAULT_PORT, ..Default::default() };
    for line in text.lines() {
        let Some((k, v)) = line.split_once(' ') else { continue };
        match k {
            "user" => r.user = v.trim().to_string(),
            "hostname" => r.hostname = v.trim().to_string(),
            "port" => r.port = v.trim().parse().unwrap_or(DEFAULT_PORT),
            _ => {}
        }
    }
    (!r.user.is_empty() && !r.hostname.is_empty()).then_some(r)
}

/// The record a successful connect saves: Electron's key fields from what ssh
/// resolved, the alias when the user typed a config Host.
pub fn saved_from(form: &FormTarget, resolved: &Resolved) -> SavedHost {
    SavedHost {
        host: resolved.hostname.clone(),
        port: Some(resolved.port),
        username: resolved.user.clone(),
        private_key_path: form.key_path.clone(),
        alias: (form.destination != resolved.hostname).then(|| form.destination.clone()),
        auto_connect: None,
    }
}

// ── the ssh command lines ───────────────────────────────────────────────────

/// One host as ssh is asked to reach it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// The identity ([`host_id`]); the key of the connection.
    pub id: String,
    /// How the UI names it.
    pub label: String,
    pub destination: String,
    pub user: Option<String>,
    pub port: Option<u16>,
    /// A local private key path, already expanded.
    pub identity: Option<String>,
}

/// What every command line shares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Base {
    /// `-F` (tests and the sandbox; None = the user's own `~/.ssh/config`).
    pub config_file: Option<String>,
    /// The master's socket.
    pub control_path: String,
}

/// ControlPath and IdentityFile expand `%` tokens: a literal `%` is `%%`.
pub fn escape_tokens(path: &str) -> String {
    path.replace('%', "%%")
}

fn head(b: &Base) -> Vec<String> {
    let mut a = Vec::new();
    if let Some(f) = &b.config_file {
        a.extend(["-F".to_string(), f.clone()]);
    }
    // -S is taken as-is (no word splitting), so a path with spaces is fine.
    a.extend(["-S".to_string(), escape_tokens(&b.control_path)]);
    a
}

fn opts(a: &mut Vec<String>, kv: &[(&str, String)]) {
    for (k, v) in kv {
        a.push("-o".into());
        a.push(format!("{k}={v}"));
    }
}

fn tail(a: &mut Vec<String>, t: &Target) {
    if let Some(p) = t.port {
        a.extend(["-p".to_string(), p.to_string()]);
    }
    if let Some(u) = &t.user {
        a.extend(["-l".to_string(), u.clone()]);
    }
    a.extend(["--".to_string(), t.destination.clone()]);
}

/// The master: `ssh -M -N` kept as the app's own child (so its exit is seen at
/// once). The app's options come first, so they win over the user's config.
pub fn master_args(t: &Target, b: &Base) -> Vec<String> {
    let mut a = head(b);
    a.extend(["-M".to_string(), "-N".to_string()]);
    opts(
        &mut a,
        &[
            ("ControlMaster", "yes".into()),
            // The app owns the master process (it ends with the app or on
            // Disconnect); ssh must not detach it.
            ("ControlPersist", "no".into()),
            ("RemoteCommand", "none".into()),
            ("RequestTTY", "no".into()),
            ("ClearAllForwardings", "yes".into()),
            ("PermitLocalCommand", "no".into()),
            ("ConnectTimeout", CONNECT_TIMEOUT_S.to_string()),
            ("ServerAliveInterval", ALIVE_INTERVAL_S.to_string()),
            ("ServerAliveCountMax", ALIVE_COUNT.to_string()),
            // D27: an unknown host key is asked (through askpass, with its
            // fingerprint); a changed one is refused by ssh itself.
            ("StrictHostKeyChecking", "ask".into()),
            ("BatchMode", "no".into()),
        ],
    );
    if let Some(id) = &t.identity {
        a.extend(["-i".to_string(), escape_tokens(id)]);
    }
    tail(&mut a, t);
    a
}

/// A remote command over the master. Never prompts (BatchMode) and never opens
/// a connection of its own: if the master is gone, `ProxyCommand=false` makes
/// the fallback connect fail at once instead of dialling the host directly.
pub fn exec_args(t: &Target, b: &Base, remote_command: &str) -> Vec<String> {
    let mut a = head(b);
    a.push("-T".into());
    opts(
        &mut a,
        &[
            ("ControlMaster", "no".into()),
            ("BatchMode", "yes".into()),
            ("ProxyCommand", "false".into()),
            ("RemoteCommand", "none".into()),
            ("RequestTTY", "no".into()),
            ("PermitLocalCommand", "no".into()),
        ],
    );
    tail(&mut a, t);
    a.push(remote_command.to_string());
    a
}

/// `ssh -O <op>` (check / exit) against the master.
pub fn control_args(t: &Target, b: &Base, op: &str) -> Vec<String> {
    let mut a = head(b);
    a.extend(["-O".to_string(), op.to_string()]);
    tail(&mut a, t);
    a
}

/// P3-M2 (SSH-005): `ssh -O forward|cancel -L <local.sock>:<remote.sock>` —
/// the master listens on a local Unix socket and forwards each connection to
/// the remote daemon's socket (OpenSSH streamlocal), so the engine client
/// talks to it as to a local daemon. `StreamLocalBindUnlink` lets a stale
/// local socket file be replaced.
pub fn forward_args(t: &Target, b: &Base, op: &str, local: &str, remote: &str) -> Vec<String> {
    let mut a = head(b);
    opts(&mut a, &[("StreamLocalBindUnlink", "yes".into())]);
    a.extend(["-O".to_string(), op.to_string(), "-L".to_string(), format!("{local}:{remote}")]);
    tail(&mut a, t);
    a
}

/// `ssh -G`: what the config makes of a destination (no connection).
pub fn resolve_args(config_file: Option<&str>, form: &FormTarget) -> Vec<String> {
    let mut a = Vec::new();
    if let Some(f) = config_file {
        a.extend(["-F".to_string(), f.to_string()]);
    }
    a.push("-G".into());
    if let Some(p) = form.port {
        a.extend(["-p".to_string(), p.to_string()]);
    }
    if let Some(u) = &form.user {
        a.extend(["-l".to_string(), u.clone()]);
    }
    a.extend(["--".to_string(), form.destination.clone()]);
    a
}

/// A short, stable socket name for a host identity (FNV-1a, 16 hex digits).
pub fn control_name(id: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in id.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Whether a socket at `dir/<16 hex>` fits the platform limit (with ssh's
/// temporary suffix).
pub fn control_dir_fits(dir: &str) -> bool {
    dir.trim_end_matches('/').len() + 1 + 16 + CONTROL_SUFFIX <= SOCKET_PATH_MAX
}

// ── askpass prompts ─────────────────────────────────────────────────────────

/// An unknown host key, as ssh's question shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HostKeyPrompt {
    /// As ssh names it ("host", or "[host]:port").
    pub host: String,
    pub key_type: String,
    /// "SHA256:…" (ssh's FingerprintHash).
    pub fingerprint: String,
    /// Other names this key is already known by.
    pub other_names: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum Prompt {
    /// "user@host's password:".
    Password {
        who: String,
    },
    /// "Enter passphrase for key '<path>':" (ssh may cut a long path).
    Passphrase {
        key: String,
    },
    HostKey(HostKeyPrompt),
    /// A yes / no question (an agent's confirm, SSH_ASKPASS_PROMPT=confirm).
    Confirm {
        text: String,
    },
    /// Anything else (a PIN, a one-time code): asked as a secret.
    Other {
        text: String,
    },
}

impl Prompt {
    pub fn is_secret(&self) -> bool {
        matches!(self, Prompt::Password { .. } | Prompt::Passphrase { .. } | Prompt::Other { .. })
    }
}

/// What a prompt from ssh asks. `confirm`: ssh set SSH_ASKPASS_PROMPT=confirm.
pub fn classify_prompt(text: &str, confirm: bool) -> Prompt {
    let t = text.trim_end();
    if t.contains("Are you sure you want to continue connecting") {
        return Prompt::HostKey(parse_host_key(t));
    }
    if confirm {
        return Prompt::Confirm { text: t.to_string() };
    }
    if let Some(rest) = t.strip_prefix("Enter passphrase for key '").or_else(|| t.strip_prefix("Enter passphrase for key ")) {
        let key = rest.trim_end_matches(':').trim_end().trim_end_matches('\'').trim_end_matches(':').to_string();
        return Prompt::Passphrase { key };
    }
    if t.starts_with("Enter passphrase") {
        return Prompt::Passphrase { key: String::new() };
    }
    if let Some(who) = t.strip_suffix("'s password:") {
        return Prompt::Password { who: who.trim().to_string() };
    }
    if t.eq_ignore_ascii_case("password:") {
        return Prompt::Password { who: String::new() };
    }
    if t.ends_with("(yes/no)?") || t.ends_with("(yes/no):") {
        return Prompt::Confirm { text: t.to_string() };
    }
    Prompt::Other { text: t.to_string() }
}

fn parse_host_key(t: &str) -> HostKeyPrompt {
    let mut p = HostKeyPrompt { host: String::new(), key_type: String::new(), fingerprint: String::new(), other_names: Vec::new() };
    let mut in_names = false;
    for line in t.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("The authenticity of host '") {
            // 'name (address)' can't be established.
            let inner = rest.split("' can't").next().unwrap_or(rest);
            p.host = inner.split(" (").next().unwrap_or(inner).to_string();
            in_names = false;
        } else if let Some((ty, fp)) = l.split_once(" key fingerprint is ") {
            p.key_type = ty.trim().to_string();
            p.fingerprint = fp.trim().trim_end_matches('.').to_string();
            in_names = false;
        } else if l.starts_with("This host key is known by the following other names") {
            in_names = true;
        } else if in_names && line.starts_with(char::is_whitespace) && !l.is_empty() {
            // "~/.ssh/known_hosts:3: name"
            let name = l.rsplit(": ").next().unwrap_or(l);
            p.other_names.push(name.to_string());
        } else {
            in_names = false;
        }
    }
    p
}

/// What the host-key question shows (D27).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HostKeyView {
    pub title: String,
    pub lines: Vec<String>,
    /// "ED25519 SHA256:…".
    pub fingerprint: String,
    pub accept: String,
}

pub fn format_fingerprint(key_type: &str, fingerprint: &str) -> String {
    match (key_type.is_empty(), fingerprint.is_empty()) {
        (_, true) => "(no fingerprint)".into(),
        (true, false) => fingerprint.to_string(),
        (false, false) => format!("{key_type} {fingerprint}"),
    }
}

pub fn host_key_view(p: &HostKeyPrompt, label: &str) -> HostKeyView {
    let name = if p.host.is_empty() { label.to_string() } else { p.host.clone() };
    let mut lines = vec![
        format!("This computer hasn't connected to {name} before, so its identity can't be checked yet."),
        "Connect only if this fingerprint matches the host's key (ask its administrator, or run `ssh-keygen -lf` on the host's key file)."
            .into(),
    ];
    if !p.other_names.is_empty() {
        lines.push(format!("The same key is already trusted for: {}.", p.other_names.join(", ")));
    }
    HostKeyView {
        title: format!("Trust {name}?"),
        lines,
        fingerprint: format_fingerprint(&p.key_type, &p.fingerprint),
        accept: "Trust and connect".into(),
    }
}

/// What a secret / confirm question shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PromptView {
    pub title: String,
    pub detail: String,
    /// The answer is typed (masked); false = a yes / no question.
    pub secret: bool,
    /// Offer "Remember in Keychain".
    pub remember: bool,
    pub submit: String,
    /// The previous answer was refused.
    pub retry: Option<String>,
}

pub fn prompt_view(p: &Prompt, label: &str, retry: bool, can_remember: bool) -> PromptView {
    let wrong = |what: &str| retry.then(|| format!("That {what} didn't work. Try again."));
    match p {
        Prompt::Password { who } => PromptView {
            title: format!("Password for {}", if who.is_empty() { label } else { who }),
            detail: format!("{label} asks for a password."),
            secret: true,
            remember: can_remember,
            submit: "Connect".into(),
            retry: wrong("password"),
        },
        Prompt::Passphrase { key } => PromptView {
            title: "Key passphrase".into(),
            detail: if key.is_empty() {
                format!("The private key for {label} is protected by a passphrase.")
            } else {
                format!("{key} is protected by a passphrase.")
            },
            secret: true,
            remember: can_remember && !key.is_empty(),
            submit: "Unlock".into(),
            retry: wrong("passphrase"),
        },
        Prompt::Other { text } => PromptView {
            title: format!("{label} asks"),
            detail: text.clone(),
            secret: true,
            remember: false,
            submit: "Send".into(),
            retry: None,
        },
        Prompt::Confirm { text } => PromptView {
            title: format!("{label} asks"),
            detail: text.clone(),
            secret: false,
            remember: false,
            submit: "Yes".into(),
            retry: None,
        },
        Prompt::HostKey(h) => {
            let v = host_key_view(h, label);
            PromptView { title: v.title, detail: v.lines.join(" "), secret: false, remember: false, submit: v.accept, retry: None }
        }
    }
}

/// Which Keychain item a secret is saved as.
pub fn secret_account(p: &Prompt, host_id: &str) -> Option<String> {
    match p {
        Prompt::Password { .. } => Some(format!("password {host_id}")),
        Prompt::Passphrase { key } if !key.is_empty() => Some(format!("passphrase {key}")),
        _ => None,
    }
}

// ── errors ──────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum ErrorKind {
    AuthFailed,
    Unreachable,
    Timeout,
    HostKeyChanged,
    HostKeyRejected,
    KeyUnreadable,
    NoStreamLocal,
    /// A remote command's output passed its cap.
    TooLarge,
    /// The master connection ended.
    Lost,
    NotConnected,
    Cancelled,
    Other,
}

/// A clean error: one sentence for the UI, ssh's own last lines behind it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SshError {
    pub kind: ErrorKind,
    pub message: String,
    /// ssh's last stderr lines.
    pub detail: Option<String>,
}

impl SshError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> SshError {
        SshError { kind, message: message.into(), detail: None }
    }
}

impl std::fmt::Display for SshError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SshError {}

/// SSH-002 (Electron's message).
pub fn key_unreadable(path: &str) -> SshError {
    SshError::new(ErrorKind::KeyUnreadable, format!("Cannot read private key: {path}"))
}

fn noise(l: &str) -> bool {
    l.is_empty()
        || l.starts_with("Warning: Permanently added")
        || l.starts_with("@@@")
        || l.starts_with("** ")
        || l.starts_with("BSM audit")
        || l.starts_with("debug")
}

/// ssh's last meaningful stderr lines (at most `n`).
pub fn stderr_tail(stderr: &str, n: usize) -> String {
    let lines: Vec<&str> = stderr.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// What a failed ssh (connect, or a command's transport) means, from its
/// stderr. `label` names the host for the message.
pub fn error_from_stderr(stderr: &str, label: &str) -> SshError {
    let s = stderr;
    let detail = Some(stderr_tail(s, 14)).filter(|d| !d.is_empty());
    let mk = |kind, message: String| SshError { kind, message, detail: detail.clone() };
    if s.contains("REMOTE HOST IDENTIFICATION HAS CHANGED") || s.contains("has changed and you have requested strict checking") {
        let host = s
            .lines()
            .find_map(|l| l.trim().strip_prefix("Host key for ").and_then(|r| r.split(" has changed").next()))
            .unwrap_or(label)
            .to_string();
        return mk(
            ErrorKind::HostKeyChanged,
            format!(
                "The host key of {host} has changed, so Agent Studio refused to connect. Someone could be intercepting the connection, or the host was reinstalled. If you trust the new key, remove the old one with `ssh-keygen -R {}` in a terminal and connect again.",
                shell_word(&host)
            ),
        );
    }
    if s.contains("Host key verification failed") {
        return mk(ErrorKind::HostKeyRejected, format!("The host key of {label} was not accepted."));
    }
    if s.contains("Too many authentication failures") {
        return mk(
            ErrorKind::AuthFailed,
            format!(
                "Authentication failed for {label}: too many keys were tried (set a Private key, or IdentitiesOnly in your ssh config)."
            ),
        );
    }
    if let Some(i) = s.find("Permission denied (") {
        let methods = s[i + "Permission denied (".len()..].split(')').next().unwrap_or("");
        return mk(ErrorKind::AuthFailed, format!("Authentication failed for {label} ({methods})."));
    }
    if s.contains("Permission denied") {
        return mk(ErrorKind::AuthFailed, format!("Authentication failed for {label}."));
    }
    if let Some(l) = s.lines().find(|l| l.contains("Could not resolve hostname")) {
        let host = l.split("hostname ").nth(1).and_then(|r| r.split(':').next()).unwrap_or(label);
        return mk(ErrorKind::Unreachable, format!("Can't find the host {host}."));
    }
    if s.contains("Connection refused") {
        return mk(ErrorKind::Unreachable, format!("{label} refused the connection (is sshd running on that port?)."));
    }
    if s.contains("timed out") || s.contains("Operation timed out") {
        return mk(ErrorKind::Timeout, format!("Timed out connecting to {label}."));
    }
    if s.contains("No route to host") || s.contains("Network is unreachable") || s.contains("Host is down") {
        return mk(ErrorKind::Unreachable, format!("Can't reach {label}."));
    }
    if s.contains("open failed") && (s.contains("streamlocal") || s.contains("administratively prohibited")) {
        return mk(ErrorKind::NoStreamLocal, "The SSH server does not support Unix-socket forwarding (streamlocal).".into());
    }
    if s.contains("Connection closed by") || s.contains("Connection reset by") || s.contains("kex_exchange_identification") {
        return mk(ErrorKind::Unreachable, format!("{label} closed the connection."));
    }
    let last = s.lines().map(str::trim).rfind(|l| !noise(l)).unwrap_or("").to_string();
    if last.is_empty() {
        return mk(ErrorKind::Other, format!("Couldn't connect to {label}."));
    }
    mk(ErrorKind::Other, format!("Couldn't connect to {label}: {last}"))
}

/// A host name for a shell command line in a message: quoted only if needed.
fn shell_word(s: &str) -> String {
    if s.chars().all(|c| c.is_ascii_alphanumeric() || "@%+=:,./-_".contains(c)) {
        s.to_string()
    } else {
        shell_quote(s)
    }
}

// ── status (P3-M1's status bar item) ────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum HostState {
    Connecting,
    Connected,
    /// The connection ended by itself (a reconnect is tried).
    Lost,
}

pub fn state_label(s: HostState) -> &'static str {
    match s {
        HostState::Connecting => "connecting…",
        HostState::Connected => "connected",
        HostState::Lost => "lost",
    }
}

/// What the first remote command after connecting printed: `$HOME`, then
/// `uname -sm`.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize)]
pub struct HostInfo {
    pub home: String,
    pub system: String,
}

pub const INFO_COMMAND: &str = "printf '%s\\n' \"$HOME\"; uname -sm";

pub fn parse_info(stdout: &str) -> Option<HostInfo> {
    // A login shell's banner / MOTD may come first: the last two lines.
    let lines: Vec<&str> = stdout.lines().map(str::trim_end).filter(|l| !l.is_empty()).collect();
    let n = lines.len();
    (n >= 2 && lines[n - 2].starts_with('/')).then(|| HostInfo { home: lines[n - 2].to_string(), system: lines[n - 1].to_string() })
}

// ── the Keychain (`security`, D27) ──────────────────────────────────────────

/// A word for `security -i`'s command line: double quotes with `\` and `"`
/// escaped; None for text with a line break (one command per line).
pub fn security_quote(s: &str) -> Option<String> {
    if s.contains('\n') || s.contains('\r') || s.contains('\0') {
        return None;
    }
    Some(format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")))
}

/// The `security -i` line that saves (or updates) a generic password. The
/// secret goes through stdin this way, never on a command line `ps` shows.
pub fn security_add_line(service: &str, account: &str, secret: &str, keychain: Option<&str>) -> Option<String> {
    let mut l = format!(
        "add-generic-password -U -a {} -s {} -l {} -w {}",
        security_quote(account)?,
        security_quote(service)?,
        security_quote(service)?,
        security_quote(secret)?
    );
    if let Some(k) = keychain {
        l.push(' ');
        l.push_str(&security_quote(k)?);
    }
    Some(l)
}

/// The password in `security find-generic-password -g`'s output: `password:
/// "text"`, or `password: 0x<hex>  "…"` when it isn't plain ASCII.
pub fn parse_security_password(out: &str) -> Option<String> {
    let line = out.lines().find_map(|l| l.trim_start().strip_prefix("password:"))?.trim();
    if let Some(hex) = line.strip_prefix("0x") {
        let hex: String = hex.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
        if !hex.len().is_multiple_of(2) {
            return None;
        }
        let bytes: Option<Vec<u8>> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok()).collect();
        return String::from_utf8(bytes?).ok();
    }
    let inner = line.strip_prefix('"')?.strip_suffix('"')?;
    Some(inner.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target() -> Target {
        Target {
            id: "tiep@vm:2222".into(),
            label: "vm".into(),
            destination: "vm".into(),
            user: Some("tiep".into()),
            port: Some(2222),
            identity: Some("/Users/a b/key%1".into()),
        }
    }

    fn base() -> Base {
        Base { config_file: Some("/tmp/cfg".into()), control_path: "/tmp/x y/ctl".into() }
    }

    #[test]
    fn identity_includes_a_non_default_port() {
        assert_eq!(host_id("tiep", "vm", 22), "tiep@vm");
        assert_eq!(host_id("tiep", "vm", 2222), "tiep@vm:2222");
        let a =
            SavedHost { host: "h".into(), port: Some(22), username: "u".into(), private_key_path: None, alias: None, auto_connect: None };
        let b = SavedHost { port: Some(2200), ..a.clone() };
        let mut hosts = vec![a.clone()];
        upsert_host(&mut hosts, b.clone());
        assert_eq!(hosts.len(), 2, "port 2200 is another host");
        upsert_host(&mut hosts, SavedHost { private_key_path: Some("~/k".into()), ..b });
        assert_eq!(hosts.len(), 2);
        assert_eq!(hosts[1].private_key_path.as_deref(), Some("~/k"));
    }

    #[test]
    fn import_merges_without_overwriting() {
        let mine = SavedHost {
            host: "h".into(),
            port: None,
            username: "u".into(),
            private_key_path: Some("~/mine".into()),
            alias: None,
            auto_connect: None,
        };
        let mut hosts = vec![mine.clone()];
        let electron = parse_saved_hosts(
            r#"[{"host":"h","port":22,"username":"u","privateKeyPath":"~/theirs","passwordEnc":"x"},{"host":"other","username":"u"}]"#,
        );
        assert_eq!(import_hosts(&mut hosts, &electron), 1);
        assert_eq!(hosts[0], mine);
        assert_eq!(hosts[1].host, "other");
        assert!(!saved_hosts_json(&hosts).contains("passwordEnc"));
        assert_eq!(import_hosts(&mut hosts, &electron), 0, "a re-import adds nothing new");
    }

    #[test]
    fn master_and_exec_args() {
        let m = master_args(&target(), &base());
        assert_eq!(&m[..4], &["-F", "/tmp/cfg", "-S", "/tmp/x y/ctl"]);
        assert!(m.contains(&"StrictHostKeyChecking=ask".to_string()));
        assert!(m.contains(&"ControlPersist=no".to_string()));
        let i = m.iter().position(|a| a == "-i").unwrap();
        assert_eq!(m[i + 1], "/Users/a b/key%%1");
        assert_eq!(&m[m.len() - 6..], &["-p", "2222", "-l", "tiep", "--", "vm"]);
        let e = exec_args(&target(), &base(), &sh_lc("echo 'hi'"));
        assert!(e.contains(&"BatchMode=yes".to_string()) && e.contains(&"ProxyCommand=false".to_string()));
        assert_eq!(e.last().unwrap(), "sh -lc 'echo '\\''hi'\\'''");
        assert!(!e.contains(&"-i".to_string()), "a mux client needs no key");
        let c = control_args(&target(), &Base { config_file: None, control_path: "/c%".into() }, "exit");
        assert_eq!(c, ["-S", "/c%%", "-O", "exit", "-p", "2222", "-l", "tiep", "--", "vm"]);
    }

    #[test]
    fn form_rules() {
        assert!(!connect_enabled("  ", false));
        assert!(connect_enabled("vm", false));
        assert!(!connect_enabled("vm", true));
        let f = form_target(" me@box.local ", "", "", " ~/.ssh/id ").unwrap();
        assert_eq!(
            f,
            FormTarget { destination: "box.local".into(), user: Some("me".into()), port: None, key_path: Some("~/.ssh/id".into()) }
        );
        assert_eq!(form_target("vm", "abc", "tiep", "").unwrap().port, Some(22));
        assert!(form_target("a b", "", "", "").is_err());
        assert!(form_target("-oProxyCommand=x", "", "", "").is_err(), "no option injection through Host");
        assert!(form_target("vm", "", "-x", "").is_err());
        let r = parse_resolved("user tiep\nhostname 10.0.0.5\nport 2200\nforwardagent no\n").unwrap();
        assert_eq!(r, Resolved { user: "tiep".into(), hostname: "10.0.0.5".into(), port: 2200 });
        let s = saved_from(&form_target("agent-vm1", "", "", "").unwrap(), &r);
        assert_eq!((s.id(), s.label(), s.destination()), ("tiep@10.0.0.5:2200".into(), "agent-vm1".into(), "agent-vm1"));
        let plain = saved_from(&form_target("10.0.0.5", "", "", "").unwrap(), &r);
        assert_eq!(plain.alias, None);
    }

    #[test]
    fn control_paths() {
        assert_eq!(control_name("tiep@vm").len(), 16);
        assert_ne!(control_name("tiep@vm"), control_name("tiep@vm:2222"));
        assert!(control_dir_fits("/tmp/as-501"));
        assert!(!control_dir_fits(&format!("/Users/someone/{}", "x".repeat(80))));
    }

    const HOST_KEY: &str = "The authenticity of host '[127.0.0.1]:42212 ([127.0.0.1]:42212)' can't be established.\nED25519 key fingerprint is SHA256:D5tdC0i9kNcb998DvlwYVl7Slhpugm97/TYo8n5bgSg.\nThis host key is known by the following other names/addresses:\n    ~/.ssh/known_hosts:1: [127.0.0.1]:42211\nAre you sure you want to continue connecting (yes/no/[fingerprint])? ";

    #[test]
    fn prompts() {
        let Prompt::HostKey(h) = classify_prompt(HOST_KEY, false) else { panic!() };
        assert_eq!(h.host, "[127.0.0.1]:42212");
        assert_eq!(h.key_type, "ED25519");
        assert_eq!(h.fingerprint, "SHA256:D5tdC0i9kNcb998DvlwYVl7Slhpugm97/TYo8n5bgSg");
        assert_eq!(h.other_names, ["[127.0.0.1]:42211"]);
        let v = host_key_view(&h, "x");
        assert_eq!(v.fingerprint, "ED25519 SHA256:D5tdC0i9kNcb998DvlwYVl7Slhpugm97/TYo8n5bgSg");
        assert!(v.lines[2].contains("[127.0.0.1]:42211"));
        assert_eq!(classify_prompt("tiep@10.0.0.5's password: ", false), Prompt::Password { who: "tiep@10.0.0.5".into() });
        assert_eq!(classify_prompt("người@máy's password: ", false), Prompt::Password { who: "người@máy".into() });
        assert_eq!(
            classify_prompt("Enter passphrase for key '/Users/a/.ssh/id_ed25519': ", false),
            Prompt::Passphrase { key: "/Users/a/.ssh/id_ed25519".into() }
        );
        // ssh cuts a long prompt: no closing quote.
        assert_eq!(
            classify_prompt("Enter passphrase for key '/Users/a/very/long/pa", false),
            Prompt::Passphrase { key: "/Users/a/very/long/pa".into() }
        );
        assert_eq!(classify_prompt("Allow use of key x?", true), Prompt::Confirm { text: "Allow use of key x?".into() });
        assert_eq!(
            classify_prompt("Enter PIN for ED25519-SK key: ", false),
            Prompt::Other { text: "Enter PIN for ED25519-SK key:".into() }
        );
        let pw = Prompt::Password { who: "u@h".into() };
        assert_eq!(secret_account(&pw, "u@h:2222").as_deref(), Some("password u@h:2222"));
        let v = prompt_view(&pw, "h", true, true);
        assert!(v.secret && v.remember && v.retry.is_some());
        assert_eq!(v.title, "Password for u@h");
        assert!(!prompt_view(&Prompt::Passphrase { key: String::new() }, "h", false, true).remember);
    }

    #[test]
    fn errors() {
        let changed = "@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@\n@    WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!     @\n@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@\nOffending ED25519 key in /k/known_hosts:1\nHost key for [127.0.0.1]:42211 has changed and you have requested strict checking.\nHost key verification failed.\n";
        let e = error_from_stderr(changed, "vm");
        assert_eq!(e.kind, ErrorKind::HostKeyChanged);
        // Quoted: zsh would glob the brackets.
        assert!(e.message.contains("ssh-keygen -R '[127.0.0.1]:42211'"), "{}", e.message);
        assert!(e.detail.unwrap().contains("Offending ED25519 key"));
        assert_eq!(error_from_stderr("Host key verification failed.\n", "vm").kind, ErrorKind::HostKeyRejected);
        let e = error_from_stderr("Warning: Permanently added 'x'\ntiep@127.0.0.1: Permission denied (publickey,password).\n", "vm");
        assert_eq!((e.kind, e.message.as_str()), (ErrorKind::AuthFailed, "Authentication failed for vm (publickey,password)."));
        let e = error_from_stderr("ssh: Could not resolve hostname nope.invalid: nodename nor servname provided, or not known\n", "x");
        assert_eq!(e.message, "Can't find the host nope.invalid.");
        assert_eq!(error_from_stderr("ssh: connect to host 127.0.0.1 port 1: Connection refused\n", "x").kind, ErrorKind::Unreachable);
        assert_eq!(error_from_stderr("ssh: connect to host 10.255.255.1 port 22: Operation timed out\n", "x").kind, ErrorKind::Timeout);
        assert_eq!(error_from_stderr("", "x").message, "Couldn't connect to x.");
        assert_eq!(error_from_stderr("weird thing\n", "x").message, "Couldn't connect to x: weird thing");
        assert_eq!(key_unreadable("/h/missing_key").message, "Cannot read private key: /h/missing_key");
    }

    #[test]
    fn info() {
        assert_eq!(
            parse_info("Welcome!\n\n/home/tiep\nLinux x86_64\n"),
            Some(HostInfo { home: "/home/tiep".into(), system: "Linux x86_64".into() })
        );
        assert_eq!(parse_info("nothing"), None);
    }

    #[test]
    fn keychain_lines() {
        assert_eq!(security_quote(r#"p a"ss\ ✓"#).unwrap(), r#""p a\"ss\\ ✓""#);
        assert_eq!(security_quote("a\nb"), None);
        let l = security_add_line(KEYCHAIN_SERVICE, "password u@h", "pw", Some("/tmp/k.keychain-db")).unwrap();
        assert_eq!(
            l,
            r#"add-generic-password -U -a "password u@h" -s "Agent Studio SSH" -l "Agent Studio SSH" -w "pw" "/tmp/k.keychain-db""#
        );
        assert_eq!(parse_security_password("keychain: \"x\"\npassword: \"plain-pw\"\n").as_deref(), Some("plain-pw"));
        assert_eq!(parse_security_password("password: 0x70206122737320E29C93  \"p a\"ss \\342\\234\\223\"").as_deref(), Some("p a\"ss ✓"));
        assert_eq!(parse_security_password("password: \"he said \"hi\"\"").as_deref(), Some("he said \"hi\""));
        assert_eq!(parse_security_password("nothing"), None);
    }

    #[test]
    fn non_ascii_paths() {
        assert_eq!(expand_local("~/Khoá 🔑/id", "/Users/người"), "/Users/người/Khoá 🔑/id");
        assert_eq!(expand_remote("/home/người", "~/Dự án"), "/home/người/Dự án");
        assert_eq!(shell_quote("Việt 'x' ⌘ –"), "'Việt '\\''x'\\'' ⌘ –'");
    }
}
