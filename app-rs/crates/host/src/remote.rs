//! P3-M2 (SSH-003 engine part, SSH-004, SSH-005): the engine on an SSH host,
//! over the host's ControlMaster (`crate::ssh`).
//!
//! [`RemoteEngine::connect`] does what Electron's `connectRemoteEngine` does,
//! in the same order and with the same remote layout, so the Electron app and
//! this app share one install per engine build:
//! 1. the host's `$HOME` and system (and, in tests, a check that `$HOME` is
//!    the temp folder the test gave — before anything is written);
//! 2. Node ≥ 18 (`NODE_PROBE`, verbatim);
//! 3. `~/.agent-studio-server/<ENGINE_ID>/dist/cli.js version` — only if it
//!    doesn't print this build's id: upload `engine.tgz` (piped into
//!    `cat > tmp && mv`), unpack, verify;
//! 4. the Claude native binary for the host's platform (`native_script`,
//!    verbatim: the shared `natives/` cache, `npm pack` on a miss);
//! 5. **the remote engine guard** (new): `ps` over exec; if only daemons of
//!    another engine build run on the host's state dir, connect-info would
//!    retire them (and kill the other app's remote sessions), so refuse with
//!    a [`GuardError`] unless allowed (`--allow-engine-restart`);
//! 6. `cli.js connect-info` (starts or reuses the daemon) → its socket;
//! 7. older installs pruned in the background (`prune_script`, verbatim);
//! 8. the tunnel: `ssh -O forward -L <local.sock>:<remote.sock>` over the
//!    master, then the ordinary `engine_client::Client` on the local socket.
//!
//! Every remote command has a timeout (Electron bug 2) and output is decoded
//! only when complete (bug 1).

use crate::ssh::{ExecOpts, Host, Output, Ssh};
use engine_client::engine::{parse_connect_info, ConnectInfo};
use engine_client::guard::GuardError;
use engine_client::Client;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use studio_core::engine_guard::{daemons_on, verdict, RunningDaemon, Verdict};
use studio_core::remote::{self as logic, RemoteNode, Step};
use studio_core::ssh::{self as ssh_logic, ErrorKind, HostInfo, SshError, Target};

/// What to install and how remote commands run.
#[derive(Clone, Debug)]
pub struct RemoteSetup {
    /// The engine build to install: `<engine>/dist-pack/engine.tgz` of the
    /// SAME engine the local side runs (the installed Electron app's).
    pub tarball: PathBuf,
    /// Its ENGINE_ID (`cli.js version` of the local engine).
    pub engine_id: String,
    /// Tests only: set before every remote command (outside and inside the
    /// login shell) — HOME, XDG_RUNTIME_DIR, TMPDIR in a temp folder.
    pub remote_env: Vec<(String, String)>,
    /// Tests only: the remote `$HOME` must be this, checked before anything
    /// is written or started; otherwise the connect stops.
    pub expect_home: Option<String>,
    /// `--allow-engine-restart`: skip the remote guard.
    pub allow_restart: bool,
    /// The engine client's context name.
    pub ctx: String,
}

impl RemoteSetup {
    pub fn new(tarball: PathBuf, engine_id: String, ctx: &str) -> RemoteSetup {
        RemoteSetup { tarball, engine_id, remote_env: Vec::new(), expect_home: None, allow_restart: false, ctx: ctx.to_string() }
    }
}

/// Why connecting the engine on a host failed.
#[derive(Clone, Debug)]
pub enum RemoteError {
    Ssh(SshError),
    /// Another engine build runs there; connecting would retire it.
    Guard(GuardError, String),
    /// Provisioning or the engine failed (no Node, upload, connect-info, …).
    Failed {
        message: String,
        detail: Option<String>,
    },
}

impl RemoteError {
    fn failed(message: impl Into<String>, detail: Option<String>) -> RemoteError {
        RemoteError::Failed { message: message.into(), detail: detail.filter(|d| !d.trim().is_empty()) }
    }

    pub fn message(&self) -> String {
        match self {
            RemoteError::Ssh(e) => e.message.clone(),
            RemoteError::Guard(GuardError::Conflict(c), host) => studio_core::engine_guard::remote_conflict_message(c, host),
            RemoteError::Guard(g, host) => format!("{g} (on {host})"),
            RemoteError::Failed { message, .. } => message.clone(),
        }
    }

    pub fn detail(&self) -> Option<String> {
        match self {
            RemoteError::Ssh(e) => e.detail.clone(),
            RemoteError::Failed { detail, .. } => detail.clone(),
            RemoteError::Guard(..) => None,
        }
    }

    /// Waiting may help (a network problem); a missing Node, a refused guard
    /// or a broken install won't get better by retrying.
    pub fn retryable(&self) -> bool {
        match self {
            RemoteError::Ssh(e) => {
                !matches!(e.kind, ErrorKind::AuthFailed | ErrorKind::HostKeyChanged | ErrorKind::HostKeyRejected | ErrorKind::KeyUnreadable)
            }
            RemoteError::Guard(..) => false,
            RemoteError::Failed { .. } => true,
        }
    }

    /// As an `anyhow` error whose [`GuardError`] `hub::reconnect_guarded`
    /// recognises (it stops at once).
    pub fn into_anyhow(self) -> anyhow::Error {
        match self {
            RemoteError::Guard(g, _) => anyhow::Error::new(g),
            other => anyhow::anyhow!(other.message()),
        }
    }

    /// An [`SshError`] for the Connect dialog (message + details).
    pub fn to_ssh_error(&self) -> SshError {
        match self {
            RemoteError::Ssh(e) => e.clone(),
            other => {
                let mut e = SshError::new(ErrorKind::Other, other.message());
                e.detail = other.detail();
                e
            }
        }
    }
}

impl std::fmt::Display for RemoteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for RemoteError {}

impl From<SshError> for RemoteError {
    fn from(e: SshError) -> Self {
        RemoteError::Ssh(e)
    }
}

/// The engine as installed on a host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Provisioned {
    pub info: HostInfo,
    /// `<home>/.agent-studio-server/<id>`.
    pub dir: String,
    pub node: RemoteNode,
    /// This connect uploaded the engine (false: the cached install was used).
    pub uploaded: bool,
    /// The native script's last line ("OK …", "INSTALLED …", "SKIP no-sdk").
    pub native: String,
}

/// A connected remote engine.
pub struct Link {
    pub client: Client,
    /// The local end of the tunnel.
    pub tunnel: PathBuf,
    pub info: ConnectInfo,
    pub prov: Provisioned,
}

pub struct RemoteEngine {
    pub host: Arc<Host>,
    pub setup: Arc<RemoteSetup>,
}

impl RemoteEngine {
    pub fn new(host: Arc<Host>, setup: Arc<RemoteSetup>) -> RemoteEngine {
        RemoteEngine { host, setup }
    }

    /// `command` in a login shell on the host, with the setup's environment
    /// set both before the shell (so it reads that HOME's profile) and after
    /// its profile (so nothing in it overrides the test's values).
    pub fn run(&self, command: &str, timeout_s: u64, stdin: Option<Vec<u8>>) -> Result<Output, RemoteError> {
        let env = &self.setup.remote_env;
        let inner = if env.is_empty() {
            command.to_string()
        } else {
            let parts: Vec<String> = env.iter().map(|(k, v)| format!("{k}={}", ssh_logic::shell_quote(v))).collect();
            format!("export {}; {command}", parts.join(" "))
        };
        let line = format!("{}{}", logic::env_prefix(env), ssh_logic::sh_lc(&inner));
        let o = ExecOpts { timeout: Duration::from_secs(timeout_s), max_bytes: ssh_logic::CAP_DEFAULT, stdin: stdin.map(Arc::new) };
        Ok(self.host.exec(&line, &o)?)
    }

    /// `$HOME` and `uname -sm`; with `expect_home`, refuses any other home.
    pub fn host_info(&self) -> Result<HostInfo, RemoteError> {
        let out = self.run(ssh_logic::INFO_COMMAND, logic::STEP_TIMEOUT_S, None)?;
        let info = ssh_logic::parse_info(&out.stdout_text())
            .ok_or_else(|| RemoteError::failed("Couldn't read the remote home folder.", Some(out.stderr_text())))?;
        if let Some(want) = &self.setup.expect_home {
            if info.home != *want {
                return Err(RemoteError::failed(
                    format!("The remote HOME is {} but this run must use {want}; nothing was installed or started.", info.home),
                    None,
                ));
            }
        }
        Ok(info)
    }

    /// Steps 1–4: Node, the cached install or a fresh one, the native binary.
    pub fn provision(&self, on_step: &dyn Fn(Step)) -> Result<Provisioned, RemoteError> {
        on_step(Step::Checking);
        let info = self.host_info()?;
        let out = self.run(logic::NODE_PROBE, logic::STEP_TIMEOUT_S, None)?;
        let node = logic::parse_node_probe(&out.stdout_text()).map_err(|m| RemoteError::failed(m, None))?;
        let id = &self.setup.engine_id;
        let dir = logic::install_dir(&info.home, id);
        let check = self.run(&logic::version_check_command(&node.path, &dir), logic::STEP_TIMEOUT_S, None)?;
        let mut uploaded = false;
        if logic::last_line(&check.stdout_text()) != id {
            let data = std::fs::read(&self.setup.tarball)
                .map_err(|e| RemoteError::failed(format!("Engine tarball not found at {}: {e}", self.setup.tarball.display()), None))?;
            on_step(Step::Uploading { bytes: data.len() as u64 });
            let mk = self.run(&logic::mkdir_command(&dir), logic::STEP_TIMEOUT_S, None)?;
            if !mk.success() {
                return Err(RemoteError::failed(format!("Couldn't create {dir} on the remote host."), Some(mk.stderr_text())));
            }
            self.host.upload(data, &logic::tarball_path(&dir), Duration::from_secs(logic::UPLOAD_TIMEOUT_S))?;
            on_step(Step::Unpacking);
            let x = self.run(&logic::extract_command(&dir), logic::UPLOAD_TIMEOUT_S, None)?;
            if !x.success() {
                return Err(RemoteError::failed(
                    format!("Failed to unpack engine on remote: {}", x.stderr_text().trim()),
                    Some(x.stderr_text()),
                ));
            }
            let v = self.run(&logic::version_command(&node.path, &dir), logic::STEP_TIMEOUT_S, None)?;
            let got = logic::last_line(&v.stdout_text()).to_string();
            if got != *id {
                return Err(RemoteError::failed(format!("Engine provisioning verification failed (got '{got}')."), Some(v.stderr_text())));
            }
            uploaded = true;
        }
        on_step(Step::Native);
        let rel = logic::remote_dir(id);
        let n = self.run(&logic::native_script(&rel, &node.path), logic::NATIVE_TIMEOUT_S, None)?;
        if !n.success() {
            return Err(RemoteError::failed(logic::native_error(&n.stderr_text(), n.code), Some(n.stderr_text())));
        }
        Ok(Provisioned { info, dir, node, uploaded, native: logic::native_outcome(&n.stdout_text()).to_string() })
    }

    /// The engine daemons running on the host's state dir.
    pub fn running_daemons(&self, p: &Provisioned) -> Result<Vec<RunningDaemon>, GuardError> {
        let out = self.run(logic::PS_COMMAND, logic::STEP_TIMEOUT_S, None).map_err(|e| GuardError::CannotCheck(e.message()))?;
        let procs = logic::parse_remote_ps(&out.stdout_text()).ok_or_else(|| GuardError::CannotCheck("`ps` printed no uid".into()))?;
        let state = logic::state_dir(&p.info.home);
        Ok(daemons_on(&procs, &state, &state, &format!("{}/dist", p.dir)))
    }

    /// Step 5: the remote engine guard.
    pub fn check_guard(&self, p: &Provisioned) -> Result<(), GuardError> {
        if self.setup.allow_restart {
            return Ok(());
        }
        match verdict(&self.setup.engine_id, &self.running_daemons(p)?, false) {
            Verdict::Connect => Ok(()),
            Verdict::Conflict(c) => Err(GuardError::Conflict(c)),
        }
    }

    /// Step 6: connect-info (starts our daemon if none runs).
    pub fn connect_info(&self, p: &Provisioned) -> Result<ConnectInfo, RemoteError> {
        let out = self.run(&logic::connect_info_command(&p.node.path, &p.dir), logic::STEP_TIMEOUT_S, None)?;
        if !out.success() {
            let e = out.stderr_text();
            let why = if e.trim().is_empty() { format!("exit {:?}", out.code) } else { ssh_logic::stderr_tail(&e, 3) };
            return Err(RemoteError::failed(format!("Remote engine connect-info failed: {why}"), Some(e)));
        }
        let info = parse_connect_info(&out.stdout_text())
            .map_err(|e| RemoteError::failed(format!("Remote engine returned no connect info: {e}"), Some(out.stdout_text())))?;
        if info.version != self.setup.engine_id {
            return Err(RemoteError::failed(
                format!("The remote engine is {} but this app's engine is {}.", info.version, self.setup.engine_id),
                None,
            ));
        }
        Ok(info)
    }

    /// Step 7 (background, best effort).
    pub fn prune_later(&self, p: &Provisioned) {
        let me = RemoteEngine { host: self.host.clone(), setup: self.setup.clone() };
        let keep = self.setup.engine_id.clone();
        let _ = p;
        let _ = std::thread::Builder::new().name("remote-prune".into()).spawn(move || {
            let _ = me.run(&logic::prune_script(&keep), logic::STEP_TIMEOUT_S, None);
        });
    }

    /// The tunnel's local socket for this host (next to its master socket,
    /// in the app's private 0700 folder).
    pub fn tunnel_path(&self) -> PathBuf {
        let ctl = self.host.control_path();
        ctl.with_file_name(logic::tunnel_name(self.host.id()))
    }

    /// Step 8: the forward and the client over it.
    pub fn open(&self, info: &ConnectInfo) -> Result<(Client, PathBuf), RemoteError> {
        let local = self.tunnel_path();
        let remote = info.socket.to_string_lossy().into_owned();
        self.host.forward(&local, &remote)?;
        match Client::connect(&local, &self.setup.ctx) {
            Ok(c) => Ok((c, local)),
            Err(e) => {
                let master = self.host.master_stderr();
                if master.contains("open failed") || master.contains("administratively prohibited") {
                    let mut se =
                        SshError::new(ErrorKind::NoStreamLocal, "The SSH server does not support Unix-socket forwarding (streamlocal).");
                    se.detail = Some(ssh_logic::stderr_tail(&master, 4));
                    return Err(RemoteError::Ssh(se));
                }
                Err(RemoteError::failed(format!("Couldn't reach the engine on {}: {e}", self.host.target.label), Some(master)))
            }
        }
    }

    /// Steps 1–8.
    pub fn connect(&self, on_step: &dyn Fn(Step)) -> Result<Link, RemoteError> {
        let prov = self.provision(on_step)?;
        on_step(Step::Starting);
        self.check_guard(&prov).map_err(|g| RemoteError::Guard(g, self.host.target.label.clone()))?;
        let info = self.connect_info(&prov)?;
        self.prune_later(&prov);
        let (client, tunnel) = self.open(&info)?;
        Ok(Link { client, tunnel, info, prov })
    }

    /// Ends the tunnel (the daemon keeps running on the host).
    pub fn close(&self, link: &Link) {
        link.client.close();
        self.host.cancel_forward(&link.tunnel, &link.info.socket.to_string_lossy());
    }
}

/// SSH, then the engine: one attempt of a (re)connect. `ssh.connect` makes a
/// new master when the old one died (inside the same reconnect loop — not
/// Electron's 10 tries on a dead transport, bug 3).
pub fn connect_host(ssh: &Ssh, target: &Target, setup: &Arc<RemoteSetup>, on_step: &dyn Fn(Step)) -> Result<Link, RemoteError> {
    let host = ssh.connect(target)?;
    RemoteEngine::new(host, setup.clone()).connect(on_step)
}

/// Is `p` a Unix socket (tests: the tunnel's local end).
pub fn is_socket(p: &Path) -> bool {
    use std::os::unix::fs::FileTypeExt;
    std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_socket())
}
