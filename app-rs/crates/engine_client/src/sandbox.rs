//! A throwaway engine daemon with the fake Claude adapter, for tests and for
//! running the app safely. Port of tests/engine/harness.mjs:
//! - copies engine/dist/*.js + package.json under /tmp/ase-rs-*,
//! - replaces @agentclientprotocol/claude-agent-acp with tests/engine/fake-adapter.mjs,
//! - HOME and CLAUDE_CONFIG_DIR point inside the sandbox (no Keychain, no
//!   real ~/.agent-studio, never the user's daemon), minimal PATH, no API keys.

use crate::client::Client;
use crate::engine::{find_node, parse_connect_info, ConnectInfo};
use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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
        let engine_dir = root.join("engine");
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
            ("PATH", format!("{node_dir}:/usr/bin:/bin")),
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
        let _ = fs::remove_dir_all(&self.root);
    }
}
