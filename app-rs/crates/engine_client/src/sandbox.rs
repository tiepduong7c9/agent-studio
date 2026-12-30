//! A throwaway engine daemon with the fake Claude adapter, for tests and for
//! running the app safely. Port of tests/engine/harness.mjs:
//! - copies engine/dist/*.js + package.json under /tmp/ase-rs-*,
//! - replaces @agentclientprotocol/claude-agent-acp with tests/engine/fake-adapter.mjs,
//! - HOME and CLAUDE_CONFIG_DIR point inside the sandbox (no Keychain, no
//!   real ~/.agent-studio, never the user's daemon), minimal PATH, no API keys,
//! - a fake `claude` CLI (tests/engine/fake-claude.sh) first on PATH and Node's
//!   fetch pointed at a refusing proxy: no real login, no network.

use crate::client::Client;
use crate::engine::{find_node, parse_connect_info, ConnectInfo};
use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The stand-in Claude SDK's version in [`Sandbox::remote_tarball`].
pub const FAKE_SDK_VERSION: &str = "0.0.0-agent-studio-test";

pub struct Sandbox {
    pub root: PathBuf,
    pub home: PathBuf,
    pub state_dir: PathBuf,
    pub claude_dir: PathBuf,
    pub engine_dir: PathBuf,
    pub node: PathBuf,
    pub env: BTreeMap<String, String>,
    pub info: Option<ConnectInfo>,
    /// Keep the folder (and daemon) on drop.
    pub keep: bool,
}

/// The repo root (app-rs/..), from this crate's location.
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().expect("repo root")
}

fn copy_dir_js(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        let p = e.path();
        if p.extension().is_some_and(|x| x == "js") {
            fs::copy(&p, to.join(e.file_name()))?;
        }
    }
    Ok(())
}

impl Sandbox {
    pub fn new() -> Result<Sandbox> {
        let repo = repo_root();
        let engine_src = repo.join("engine");
        for f in ["daemon.js", "cli.js", "client.js", "studio-mcp.js"] {
            if !engine_src.join("dist").join(f).is_file() {
                bail!("engine/dist/{f} missing — run: (cd engine && npm run build)");
            }
        }
        let sdk = engine_src.join("node_modules/@agentclientprotocol/sdk");
        if !sdk.is_dir() {
            bail!("engine/node_modules missing — run: (cd engine && npm ci --ignore-scripts)");
        }
        let node = find_node()?;

        // Short base path: Unix socket paths are limited to ~104 bytes on macOS.
        static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let root = loop {
            let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
            let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let cand = PathBuf::from("/tmp").join(format!("ase-rs-{}-{n}-{}", std::process::id(), nanos % 1_000_000));
            match fs::create_dir(&cand) {
                Ok(()) => break cand,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        };
        let root = root.canonicalize()?; // /tmp is a symlink on macOS
        let home = root.join("h");
        let state_dir = home.join(".agent-studio");
        let claude_dir = home.join(".claude");
        // Laid out like an installed app's engine, so engine builds in this sandbox
        // recognise each other's daemons as the engine does (`…/Resources/engine/dist`).
        let engine_dir = root.join("a/Resources/engine");
        fs::create_dir_all(&claude_dir)?;

        copy_dir_js(&engine_src.join("dist"), &engine_dir.join("dist"))?;
        fs::copy(engine_src.join("package.json"), engine_dir.join("package.json"))?;
        let scope = engine_dir.join("node_modules/@agentclientprotocol");
        fs::create_dir_all(&scope)?;
        std::os::unix::fs::symlink(&sdk, scope.join("sdk"))?;
        let fake = scope.join("claude-agent-acp");
        fs::create_dir_all(fake.join("dist"))?;
        fs::write(
            fake.join("package.json"),
            r#"{"name":"@agentclientprotocol/claude-agent-acp","version":"0.0.0-fake","type":"module","main":"dist/index.js"}"#,
        )?;
        fs::copy(repo.join("tests/engine/fake-adapter.mjs"), fake.join("dist/index.js"))?;
        // P2-M5: a fake `claude` CLI first on PATH (getUsage's `auth status`, the
        // sign-in dialog's `auth login`), so no test ever runs the real one.
        let bin = root.join("bin");
        fs::create_dir_all(&bin)?;
        fs::copy(repo.join("tests/engine/fake-claude.sh"), bin.join("claude"))?;
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(bin.join("claude"), fs::Permissions::from_mode(0o755))?;
        }

        let mut env: BTreeMap<String, String> = std::env::vars()
            .filter(|(k, _)| {
                !(k.starts_with("ANTHROPIC_")
                    || k.starts_with("CLAUDE_")
                    || k.starts_with("AGENT_STUDIO_")
                    || k.starts_with("GH_")
                    || k == "XDG_RUNTIME_DIR"
                    || k == "GITHUB_TOKEN"
                    || k == "ELECTRON_RUN_AS_NODE")
            })
            .collect();
        let node_dir = node.parent().map(|p| p.display().to_string()).unwrap_or_default();
        for (k, v) in [
            ("HOME", home.display().to_string()),
            ("USERPROFILE", home.display().to_string()),
            ("CLAUDE_CONFIG_DIR", claude_dir.display().to_string()),
            ("PATH", format!("{}:{node_dir}:/usr/bin:/bin", bin.display())),
            // The sign-in terminal's shell: plain sh (a zsh without ~/.zshrc asks
            // its new-user questions first).
            ("SHELL", "/bin/sh".into()),
            // No network from the daemon: Node's fetch goes through a proxy that
            // refuses (getUsage after a fake sign-in, AI titles).
            ("NODE_USE_ENV_PROXY", "1".into()),
            ("HTTPS_PROXY", "http://127.0.0.1:9".into()),
            ("HTTP_PROXY", "http://127.0.0.1:9".into()),
            ("NO_PROXY", "".into()),
            ("AGENT_STUDIO_IDLE_SUSPEND_MS", "0".into()),
            ("GIT_CONFIG_NOSYSTEM", "1".into()),
            ("GIT_AUTHOR_NAME", "Test".into()),
            ("GIT_AUTHOR_EMAIL", "test@example.invalid".into()),
            ("GIT_COMMITTER_NAME", "Test".into()),
            ("GIT_COMMITTER_EMAIL", "test@example.invalid".into()),
        ] {
            env.insert(k.into(), v);
        }
        Ok(Sandbox { root, home, state_dir, claude_dir, engine_dir, node, env, info: None, keep: false })
    }

    pub fn cli(&self, args: &[&str]) -> Result<std::process::Output> {
        Command::new(&self.node)
            .arg(self.engine_dir.join("dist/cli.js"))
            .args(args)
            .env_clear()
            .envs(&self.env)
            .output()
            .context("running engine cli")
    }

    /// `cli.js connect-info` (ensures the daemon) → `{socket, version}`.
    pub fn connect_info(&mut self) -> Result<ConnectInfo> {
        let out = Command::new(&self.node)
            .arg(self.engine_dir.join("dist/cli.js"))
            .arg("connect-info")
            .env_clear()
            .envs(&self.env)
            .env("AGENT_STUDIO_MCP", "1")
            .output()?;
        if !out.status.success() {
            bail!("connect-info failed: {}\n{}", String::from_utf8_lossy(&out.stderr), self.log());
        }
        let info = parse_connect_info(&String::from_utf8_lossy(&out.stdout))?;
        self.info = Some(info.clone());
        Ok(info)
    }

    pub fn connect(&mut self, ctx: &str) -> Result<Client> {
        let info = match &self.info {
            Some(i) => i.clone(),
            None => self.connect_info()?,
        };
        Client::connect(&info.socket, ctx)
    }

    /// A [`crate::hub::Connector`] for this sandbox: re-runs `connect-info`
    /// with the sandbox environment (restarting the daemon if it died) and
    /// connects. Owns copies of the paths, so it outlives a `&self` borrow.
    pub fn connector(&self, ctx: &str) -> crate::hub::Connector {
        let (node, cli, env, ctx) = (self.node.clone(), self.engine_dir.join("dist/cli.js"), self.env.clone(), ctx.to_string());
        std::sync::Arc::new(move || {
            let out = Command::new(&node).arg(&cli).arg("connect-info").env_clear().envs(&env).env("AGENT_STUDIO_MCP", "1").output()?;
            if !out.status.success() {
                bail!("connect-info failed: {}", String::from_utf8_lossy(&out.stderr).trim());
            }
            let info = parse_connect_info(&String::from_utf8_lossy(&out.stdout))?;
            Client::connect(&info.socket, &ctx)
        })
    }

    /// This sandbox's engine as a guarded [`crate::guard::LocalEngine`] (the
    /// app's `--sandbox` mode connects through it, like the real mode).
    pub fn local_engine(&self, allow_restart: bool) -> crate::guard::LocalEngine {
        self.engine_at(self.engine_dir.clone(), allow_restart)
    }

    fn engine_at(&self, engine_dir: PathBuf, allow_restart: bool) -> crate::guard::LocalEngine {
        let real_home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        crate::guard::LocalEngine {
            node: self.node.clone(),
            engine_dir,
            state_dir: self.state_dir.clone(),
            default_state_dir: real_home.join(".agent-studio"),
            env: Some(self.env.clone()),
            allow_restart,
        }
    }

    /// A second engine build in this sandbox (same HOME and state dir): a copy
    /// of the sandbox engine whose BUILD_ID is replaced by `build_id` (8 hex
    /// chars), so its ENGINE_ID differs. Only the copy under /tmp is altered.
    pub fn other_build(&self, build_id: &str, allow_restart: bool) -> Result<crate::guard::LocalEngine> {
        let id = String::from_utf8(self.cli(&["version"])?.stdout)?.trim().to_string();
        let Some((_, old)) = id.split_once('+') else { bail!("unexpected engine id {id:?}") };
        if old.len() != build_id.len() {
            bail!("build id {build_id:?} must have {} chars like {old:?}", old.len());
        }
        let dir = self.root.join(format!("{build_id}/Resources/engine"));
        fs::create_dir_all(dir.join("dist"))?;
        for e in fs::read_dir(self.engine_dir.join("dist"))? {
            let p = e?.path();
            if p.extension().is_some_and(|x| x == "js") {
                let text = fs::read_to_string(&p)?.replace(&format!("\"{old}\""), &format!("\"{build_id}\""));
                fs::write(dir.join("dist").join(p.file_name().unwrap()), text)?;
            }
        }
        fs::copy(self.engine_dir.join("package.json"), dir.join("package.json"))?;
        std::os::unix::fs::symlink(self.engine_dir.join("node_modules"), dir.join("node_modules"))?;
        let eng = self.engine_at(dir, allow_restart);
        let got = eng.engine_id()?;
        if got == id {
            bail!("patching the build id didn't change the engine id ({got})");
        }
        Ok(eng)
    }

    // ── P3-M2: a "remote" engine behind the test sshd ([`RemoteKit`]) ───────

    pub fn remote_kit(&self) -> RemoteKit {
        RemoteKit { root: self.root.clone(), engine_dir: self.engine_dir.clone(), node: self.node.clone() }
    }

    pub fn remote_tarball(&self) -> Result<PathBuf> {
        self.remote_kit().remote_tarball()
    }

    pub fn remote_env(&self, remote_home: &Path) -> Vec<(String, String)> {
        self.remote_kit().remote_env(remote_home)
    }

    pub fn make_remote_home(&self, name: &str) -> Result<PathBuf> {
        self.remote_kit().make_remote_home(name)
    }
}

/// What a test (or the app's `--sandbox` mode) needs to provision this
/// sandbox's engine onto a "remote" behind a throw-away sshd: the tarball, a
/// temp remote home per host and the environment every remote command runs
/// with. Plain paths, so it can be cloned into background threads.
#[derive(Clone, Debug)]
pub struct RemoteKit {
    pub root: PathBuf,
    pub engine_dir: PathBuf,
    pub node: PathBuf,
}

impl RemoteKit {
    /// An `engine.tgz` like `engine/scripts/pack.mjs` makes (dist, package.json,
    /// node_modules), from THIS sandbox's engine: the repo's `engine/dist`, the
    /// fake adapter, and a stand-in `@anthropic-ai/claude-agent-sdk` (version
    /// [`FAKE_SDK_VERSION`], only its package.json) so the native-binary script
    /// runs its cache path ([`RemoteKit::seed_remote_natives`]) without `npm pack`.
    /// Made once per sandbox.
    pub fn remote_tarball(&self) -> Result<PathBuf> {
        let out = self.root.join("engine-remote.tgz");
        if out.is_file() {
            return Ok(out);
        }
        // Staged apart: the local sandbox engine keeps no Claude SDK at all.
        let stage = self.root.join("remote-pack");
        let sdk = stage.join("node_modules/@anthropic-ai/claude-agent-sdk");
        fs::create_dir_all(&sdk)?;
        fs::write(sdk.join("package.json"), format!(r#"{{"name":"@anthropic-ai/claude-agent-sdk","version":"{FAKE_SDK_VERSION}"}}"#))?;
        let zod_parent = repo_root().join("engine");
        let tmp = self.root.join("engine-remote.tgz.part");
        // -h: the sandbox links the ACP SDK from the repo; the tarball carries a copy.
        // zod: the SDK's peer dependency, next to it in the repo's node_modules.
        let st = Command::new("tar")
            .arg("czhf")
            .arg(&tmp)
            .arg("-C")
            .arg(&self.engine_dir)
            .args(["dist", "package.json", "node_modules"])
            .arg("-C")
            .arg(&zod_parent)
            .arg("node_modules/zod")
            .arg("-C")
            .arg(&stage)
            .arg("node_modules/@anthropic-ai")
            .status()
            .context("tar")?;
        if !st.success() {
            bail!("tar of the remote engine failed ({st})");
        }
        fs::rename(&tmp, &out)?;
        Ok(out)
    }

    /// The environment of every command on the "remote" (the test sshd runs as
    /// this user on this machine, so its home IS the real home): HOME,
    /// XDG_RUNTIME_DIR and TMPDIR inside `remote_home`, the fake `claude` first
    /// on PATH, no network (a refusing proxy, npm offline), no idle suspend.
    pub fn remote_env(&self, remote_home: &Path) -> Vec<(String, String)> {
        let h = remote_home.display().to_string();
        let node_dir = self.node.parent().map(|p| p.display().to_string()).unwrap_or_default();
        vec![
            ("HOME".into(), h.clone()),
            ("XDG_RUNTIME_DIR".into(), format!("{h}/run")),
            ("TMPDIR".into(), format!("{h}/tmp")),
            ("CLAUDE_CONFIG_DIR".into(), format!("{h}/.claude")),
            ("PATH".into(), format!("{}:{node_dir}:/usr/bin:/bin", self.root.join("bin").display())),
            ("SHELL".into(), "/bin/sh".into()),
            ("NODE_USE_ENV_PROXY".into(), "1".into()),
            ("HTTPS_PROXY".into(), "http://127.0.0.1:9".into()),
            ("HTTP_PROXY".into(), "http://127.0.0.1:9".into()),
            ("NO_PROXY".into(), "".into()),
            ("npm_config_offline".into(), "true".into()),
            ("AGENT_STUDIO_IDLE_SUSPEND_MS".into(), "0".into()),
            ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
        ]
    }

    /// A temp "remote home" for a test host (created with its run / tmp
    /// folders), plus the natives cache pre-seeded with the fake `claude`, so
    /// provisioning never runs `npm pack`.
    pub fn make_remote_home(&self, name: &str) -> Result<PathBuf> {
        let h = self.root.join(name);
        for d in ["run", "tmp", ".claude"] {
            fs::create_dir_all(h.join(d))?;
        }
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(h.join("run"), fs::Permissions::from_mode(0o700))?;
        }
        self.seed_remote_natives(&h)?;
        Ok(h)
    }

    /// `~/.agent-studio-server/natives/claude-agent-sdk-<os>-<arch>-<ver>/claude`
    /// = the fake `claude`, for this machine's platform.
    pub fn seed_remote_natives(&self, remote_home: &Path) -> Result<()> {
        let os = if cfg!(target_os = "macos") { "darwin" } else { "linux" };
        let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };
        let dir = remote_home.join(format!(".agent-studio-server/natives/claude-agent-sdk-{os}-{arch}-{FAKE_SDK_VERSION}"));
        fs::create_dir_all(&dir)?;
        fs::copy(self.root.join("bin/claude"), dir.join("claude"))?;
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir.join("claude"), fs::Permissions::from_mode(0o755))?;
        Ok(())
    }
}

impl Sandbox {
    /// Stop every engine daemon on this sandbox's state dir (several builds may run).
    pub fn stop_all_daemons(&mut self) {
        let eng = self.local_engine(false);
        if let Ok(ds) = eng.running_daemons() {
            for d in &ds {
                let _ = Command::new("kill").arg("-TERM").arg(d.pid.to_string()).status();
            }
            for d in &ds {
                for _ in 0..100 {
                    let alive = Command::new("kill").arg("-0").arg(d.pid.to_string()).output().is_ok_and(|o| o.status.success());
                    if !alive {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
        self.info = None;
    }

    /// Kill the daemon hard (SIGKILL: no shutdown hooks, like a crash) and
    /// wait until it is gone.
    pub fn kill_daemon(&mut self) {
        let Some(pid) = self.pid() else { return };
        let _ = Command::new("kill").arg("-KILL").arg(pid.to_string()).status();
        for _ in 0..100 {
            let alive = Command::new("kill").arg("-0").arg(pid.to_string()).output().is_ok_and(|o| o.status.success());
            if !alive {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        self.info = None;
    }

    pub fn pid(&self) -> Option<u32> {
        fs::read_to_string(self.state_dir.join("daemon.pid")).ok()?.trim().parse().ok()
    }

    pub fn log(&self) -> String {
        fs::read_to_string(self.state_dir.join("logs/engine.log")).unwrap_or_default()
    }

    /// A project folder inside the sandbox.
    pub fn make_dir(&self, name: &str) -> Result<PathBuf> {
        let d = self.root.join(name);
        fs::create_dir_all(&d)?;
        Ok(d)
    }

    pub fn stop_daemon(&mut self) {
        let Some(pid) = self.pid() else { return };
        let _ = Command::new("kill").arg("-TERM").arg(pid.to_string()).status();
        for _ in 0..100 {
            let alive = Command::new("kill").arg("-0").arg(pid.to_string()).output().is_ok_and(|o| o.status.success());
            if !alive {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        self.info = None;
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        if self.keep {
            return;
        }
        self.stop_daemon();
        self.stop_all_daemons();
        self.remote_kit().stop_remote_daemons();
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl RemoteKit {
    /// P3-M2: stop the "remote" engine daemons started inside this sandbox
    /// (their state dirs are its temp remote homes, so `stop_all_daemons`
    /// doesn't see them). By pid, only processes whose command line names an
    /// install under this sandbox's folder.
    pub fn stop_remote_daemons(&self) {
        let root = self.root.display().to_string();
        if !(root.starts_with("/tmp/") || root.starts_with("/private/tmp/")) {
            return;
        }
        let Ok(procs) = crate::guard::list_processes() else { return };
        let mine: Vec<u32> = procs
            .iter()
            .filter(|p| p.cmd.contains(&format!("{root}/")) && p.cmd.contains("/.agent-studio-server/"))
            .map(|p| p.pid)
            .collect();
        for pid in &mine {
            let _ = Command::new("kill").arg("-TERM").arg(pid.to_string()).status();
        }
        for pid in &mine {
            for _ in 0..60 {
                let alive = Command::new("kill").arg("-0").arg(pid.to_string()).output().is_ok_and(|o| o.status.success());
                if !alive {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = Command::new("kill").arg("-KILL").arg(pid.to_string()).stderr(std::process::Stdio::null()).status();
        }
    }
}
