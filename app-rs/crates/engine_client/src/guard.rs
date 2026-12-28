//! Which local engine the app uses, and connecting to it without ever
//! retiring a daemon of another build (PLAN.md §2.8; the decision itself is
//! `studio_core::engine_guard`).
//!
//! - [`choose_engine`]: by default the engine inside the installed Electron
//!   app, run by the Electron binary as Node (`ELECTRON_RUN_AS_NODE=1`, as the
//!   Electron app does: `ensureDaemon` spawns `process.execPath`). Overrides:
//!   `AGENT_STUDIO_ENGINE_DIR` (+ `AGENT_STUDIO_NODE`), `AGENT_STUDIO_ELECTRON_APP`.
//!   Nothing found → [`NoEngine`]; never a silent fallback to the repo engine.
//! - [`LocalEngine::connect_info`]: reads the selected engine's ENGINE_ID,
//!   lists the running engine daemons (`ps`), refuses with [`GuardError`] if
//!   only other builds run on the state dir (unless `allow_restart`), then runs
//!   `connect-info`. [`LocalEngine::connector`] does the same on every
//!   reconnect, so a reconnect can't restart a different build either.

use crate::client::Client;
use crate::engine::{parse_connect_info, ConnectInfo};
use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use studio_core::engine_guard::{daemons_on, parse_ps, verdict, Conflict, RunningDaemon, Verdict};

/// Where the installed Electron app keeps its engine and its binary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Mac,
    Linux,
}

impl Platform {
    pub fn current() -> Platform {
        if cfg!(target_os = "macos") {
            Platform::Mac
        } else {
            Platform::Linux
        }
    }
    fn engine_in(self, app: &Path) -> PathBuf {
        match self {
            Platform::Mac => app.join("Contents/Resources/engine"),
            Platform::Linux => app.join("resources/engine"),
        }
    }
    fn binary_in(self, app: &Path) -> PathBuf {
        match self {
            Platform::Mac => app.join("Contents/MacOS/Agent Studio"),
            Platform::Linux => app.join("agent-studio"),
        }
    }
}

/// The overrides, read from the environment once ([`Overrides::from_env`]).
#[derive(Clone, Debug, Default)]
pub struct Overrides {
    /// AGENT_STUDIO_ENGINE_DIR: an engine folder (with `dist/cli.js`).
    pub engine_dir: Option<PathBuf>,
    /// AGENT_STUDIO_NODE: the Node (or Electron) binary to run it with.
    pub node: Option<PathBuf>,
    /// AGENT_STUDIO_ELECTRON_APP: an Agent Studio app other than the default places.
    pub electron_app: Option<PathBuf>,
    pub home: Option<PathBuf>,
}

impl Overrides {
    pub fn from_env() -> Overrides {
        let p = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        Overrides {
            engine_dir: p("AGENT_STUDIO_ENGINE_DIR"),
            node: p("AGENT_STUDIO_NODE"),
            electron_app: p("AGENT_STUDIO_ELECTRON_APP"),
            home: p("HOME"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineSource {
    /// The engine inside this installed Agent Studio app.
    InstalledApp(PathBuf),
    /// AGENT_STUDIO_ENGINE_DIR.
    Override,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineChoice {
    pub node: PathBuf,
    pub engine_dir: PathBuf,
    pub source: EngineSource,
}

/// No installed Agent Studio (and no override): the app shows where it looked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoEngine {
    pub looked: Vec<String>,
}

impl fmt::Display for NoEngine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "no installed Agent Studio app found (looked in: {})", self.looked.join(", "))
    }
}
impl std::error::Error for NoEngine {}

/// Where to look for the installed Electron app, in order.
pub fn app_candidates(o: &Overrides, platform: Platform) -> Vec<PathBuf> {
    if let Some(app) = &o.electron_app {
        return vec![app.clone()];
    }
    match platform {
        Platform::Mac => {
            let mut v = vec![PathBuf::from("/Applications/Agent Studio.app")];
            if let Some(h) = &o.home {
                v.push(h.join("Applications/Agent Studio.app"));
            }
            v
        }
        Platform::Linux => vec![PathBuf::from("/opt/Agent Studio")],
    }
}

/// Pick the engine. `is_file` is injected so the choice is unit-testable;
/// `node_on_path` finds `node` for an AGENT_STUDIO_ENGINE_DIR without a binary.
pub fn choose_engine(
    o: &Overrides,
    platform: Platform,
    is_file: impl Fn(&Path) -> bool,
    node_on_path: impl Fn() -> Option<PathBuf>,
) -> Result<EngineChoice, NoEngine> {
    if let Some(dir) = &o.engine_dir {
        // An engine inside an app bundle runs with that app's binary, like the app itself does.
        let bundled = dir
            .ends_with("Contents/Resources/engine")
            .then(|| dir.parent().and_then(Path::parent).map(|c| c.join("MacOS/Agent Studio")))
            .flatten()
            .filter(|b| is_file(b));
        let node = o.node.clone().or(bundled).or_else(&node_on_path);
        return match node {
            Some(node) => Ok(EngineChoice { node, engine_dir: dir.clone(), source: EngineSource::Override }),
            None => Err(NoEngine { looked: vec![format!("{} (no Node: set AGENT_STUDIO_NODE)", dir.display())] }),
        };
    }
    let candidates = app_candidates(o, platform);
    for app in &candidates {
        let engine_dir = platform.engine_in(app);
        let binary = platform.binary_in(app);
        if is_file(&engine_dir.join("dist/cli.js")) && (o.node.is_some() || is_file(&binary)) {
            let node = o.node.clone().unwrap_or(binary);
            return Ok(EngineChoice { node, engine_dir, source: EngineSource::InstalledApp(app.clone()) });
        }
    }
    Err(NoEngine { looked: candidates.iter().map(|p| p.display().to_string()).collect() })
}

/// The engine would stop a daemon of another build, or we can't tell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GuardError {
    Conflict(Conflict),
    CannotCheck(String),
}

impl fmt::Display for GuardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GuardError::Conflict(c) => {
                let ids: Vec<String> =
                    c.running.iter().map(|d| format!("{} (pid {})", d.id.as_deref().unwrap_or("unknown"), d.pid)).collect();
                write!(f, "another engine build is running ({}); this app's engine is {} — not replacing it", ids.join(", "), c.selected)
            }
            GuardError::CannotCheck(why) => write!(f, "can't list the running engine daemons: {why}"),
        }
    }
}
impl std::error::Error for GuardError {}

/// This user's processes, from `ps`.
pub fn list_processes() -> Result<Vec<studio_core::engine_guard::ProcLine>, String> {
    let uid = Command::new("id").arg("-u").output().map_err(|e| format!("id -u: {e}"))?;
    let uid: u32 = String::from_utf8_lossy(&uid.stdout).trim().parse().map_err(|_| "id -u printed no uid".to_string())?;
    let out = Command::new("ps").args(["-axww", "-o", "pid=,uid=,command="]).output().map_err(|e| format!("ps: {e}"))?;
    if !out.status.success() {
        return Err(format!("ps failed ({})", out.status));
    }
    Ok(parse_ps(&String::from_utf8_lossy(&out.stdout), uid))
}

/// One local engine: how to run its CLI and which state dir its daemon uses.
#[derive(Clone, Debug)]
pub struct LocalEngine {
    pub node: PathBuf,
    pub engine_dir: PathBuf,
    /// The daemon's state dir (`$HOME/.agent-studio` of the CLI's environment).
    pub state_dir: PathBuf,
    /// The user's own `~/.agent-studio`: daemons without `--state-dir=` use it.
    pub default_state_dir: PathBuf,
    /// The CLI's whole environment (sandbox), or None to inherit the app's.
    pub env: Option<BTreeMap<String, String>>,
    /// `--allow-engine-restart`: skip the guard.
    pub allow_restart: bool,
}

impl LocalEngine {
    /// The real local engine of this user (state dir `$HOME/.agent-studio`).
    pub fn for_user(choice: &EngineChoice, allow_restart: bool) -> Result<LocalEngine> {
        let home = std::env::var_os("HOME").map(PathBuf::from).context("HOME is not set")?;
        let state_dir = home.join(".agent-studio");
        Ok(LocalEngine {
            node: choice.node.clone(),
            engine_dir: choice.engine_dir.clone(),
            default_state_dir: state_dir.clone(),
            state_dir,
            env: None,
            allow_restart,
        })
    }

    fn cli(&self, args: &[&str]) -> Result<String> {
        let cli = self.engine_dir.join("dist").join("cli.js");
        if !cli.is_file() {
            bail!("{} not found", cli.display());
        }
        let mut cmd = Command::new(&self.node);
        cmd.arg(&cli).args(args);
        if let Some(env) = &self.env {
            cmd.env_clear().envs(env);
        }
        // Run an Electron binary as plain Node (ignored by a real node), and give the
        // daemon the agent-studio MCP tools, as the Electron app's own engine has.
        cmd.env("ELECTRON_RUN_AS_NODE", "1").env("AGENT_STUDIO_MCP", "1");
        let out = cmd.output().with_context(|| format!("running {}", self.node.display()))?;
        if !out.status.success() {
            bail!("engine {} failed ({}): {}", args.join(" "), out.status, String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// The selected engine's ENGINE_ID (`cli.js version`). Read again on every
    /// connect: an updated app has a new engine on disk.
    pub fn engine_id(&self) -> Result<String> {
        let out = self.cli(&["version"])?;
        let id = out.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("").to_string();
        if id.is_empty() {
            bail!("`cli.js version` printed nothing");
        }
        Ok(id)
    }

    /// The engine daemons running on our state dir.
    pub fn running_daemons(&self) -> Result<Vec<RunningDaemon>, GuardError> {
        let procs = list_processes().map_err(GuardError::CannotCheck)?;
        let own_dist = self.engine_dir.join("dist");
        let s = |p: &Path| p.display().to_string();
        Ok(daemons_on(&procs, &s(&self.state_dir), &s(&self.default_state_dir), &s(&own_dist)))
    }

    /// Err if connect-info with engine `id` would retire a daemon.
    pub fn check(&self, id: &str) -> Result<(), GuardError> {
        if self.allow_restart {
            return Ok(());
        }
        match verdict(id, &self.running_daemons()?, false) {
            Verdict::Connect => Ok(()),
            Verdict::Conflict(c) => Err(GuardError::Conflict(c)),
        }
    }

    /// Guard, then `connect-info` (which starts our daemon if none runs).
    /// A refusal is a [`GuardError`] inside the anyhow error (downcast it).
    pub fn connect_info(&self) -> Result<ConnectInfo> {
        let id = self.engine_id()?;
        self.check(&id)?;
        let info = parse_connect_info(&self.cli(&["connect-info"])?)?;
        if info.version != id {
            bail!("connect-info returned engine {} but the selected engine is {id}", info.version);
        }
        Ok(info)
    }

    pub fn connect(&self, ctx: &str) -> Result<(Client, ConnectInfo)> {
        let info = self.connect_info()?;
        Ok((Client::connect(&info.socket, ctx)?, info))
    }

    /// A [`crate::hub::Connector`] that runs the guard on every reconnect.
    pub fn connector(&self, ctx: &str) -> crate::hub::Connector {
        let (me, ctx) = (self.clone(), ctx.to_string());
        Arc::new(move || Ok(me.connect(&ctx)?.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn files(list: &[&str]) -> impl Fn(&Path) -> bool {
        let set: HashSet<PathBuf> = list.iter().map(PathBuf::from).collect();
        move |p: &Path| set.contains(p)
    }
    const APP: &str = "/Applications/Agent Studio.app";

    fn installed() -> Vec<String> {
        vec![format!("{APP}/Contents/Resources/engine/dist/cli.js"), format!("{APP}/Contents/MacOS/Agent Studio")]
    }

    #[test]
    fn default_is_the_installed_app_run_by_its_own_binary() {
        let o = Overrides { home: Some("/Users/u".into()), ..Default::default() };
        let f = installed();
        let got =
            choose_engine(&o, Platform::Mac, files(&f.iter().map(String::as_str).collect::<Vec<_>>()), || Some("/usr/bin/node".into()));
        assert_eq!(
            got,
            Ok(EngineChoice {
                node: format!("{APP}/Contents/MacOS/Agent Studio").into(),
                engine_dir: format!("{APP}/Contents/Resources/engine").into(),
                source: EngineSource::InstalledApp(APP.into()),
            })
        );
    }

    #[test]
    fn user_applications_folder_is_second() {
        let o = Overrides { home: Some("/Users/u".into()), ..Default::default() };
        let u = "/Users/u/Applications/Agent Studio.app";
        let f = [format!("{u}/Contents/Resources/engine/dist/cli.js"), format!("{u}/Contents/MacOS/Agent Studio")];
        let got = choose_engine(&o, Platform::Mac, files(&[f[0].as_str(), f[1].as_str()]), || None).unwrap();
        assert_eq!(got.source, EngineSource::InstalledApp(u.into()));
    }

    #[test]
    fn nothing_installed_is_an_error_never_the_repo_engine() {
        let o = Overrides { home: Some("/Users/u".into()), ..Default::default() };
        let got = choose_engine(&o, Platform::Mac, files(&[]), || Some("/usr/bin/node".into()));
        assert_eq!(got, Err(NoEngine { looked: vec![APP.into(), "/Users/u/Applications/Agent Studio.app".into()] }));
        // An app without its binary (and no AGENT_STUDIO_NODE) doesn't count either.
        let only_engine = format!("{APP}/Contents/Resources/engine/dist/cli.js");
        assert!(choose_engine(&o, Platform::Mac, files(&[only_engine.as_str()]), || None).is_err());
    }

    #[test]
    fn overrides() {
        // AGENT_STUDIO_ELECTRON_APP replaces the default places.
        let o = Overrides { electron_app: Some("/x/AS.app".into()), home: Some("/Users/u".into()), ..Default::default() };
        let f = installed();
        let got = choose_engine(&o, Platform::Mac, files(&f.iter().map(String::as_str).collect::<Vec<_>>()), || None);
        assert_eq!(got, Err(NoEngine { looked: vec!["/x/AS.app".into()] }));
        // AGENT_STUDIO_NODE replaces the app's binary.
        let o = Overrides { node: Some("/opt/node".into()), ..Default::default() };
        let got = choose_engine(&o, Platform::Mac, files(&[f[0].as_str()]), || None).unwrap();
        assert_eq!(got.node, PathBuf::from("/opt/node"));
        // AGENT_STUDIO_ENGINE_DIR: an app bundle's engine uses that bundle's binary…
        let o = Overrides { engine_dir: Some(format!("{APP}/Contents/Resources/engine").into()), ..Default::default() };
        let got = choose_engine(&o, Platform::Mac, files(&[f[1].as_str()]), || Some("/usr/bin/node".into())).unwrap();
        assert_eq!((got.node, got.source), (PathBuf::from(f[1].as_str()), EngineSource::Override));
        // …any other folder the node on PATH, or AGENT_STUDIO_NODE.
        let o = Overrides { engine_dir: Some("/r/engine".into()), ..Default::default() };
        assert_eq!(
            choose_engine(&o, Platform::Mac, files(&[]), || Some("/usr/bin/node".into())).unwrap().node,
            PathBuf::from("/usr/bin/node")
        );
        assert!(choose_engine(&o, Platform::Mac, files(&[]), || None).is_err());
        let o = Overrides { engine_dir: Some("/r/engine".into()), node: Some("/n".into()), ..Default::default() };
        assert_eq!(choose_engine(&o, Platform::Mac, files(&[]), || None).unwrap().node, PathBuf::from("/n"));
    }

    #[test]
    fn linux_layout() {
        let o = Overrides::default();
        let f = ["/opt/Agent Studio/resources/engine/dist/cli.js", "/opt/Agent Studio/agent-studio"];
        let got = choose_engine(&o, Platform::Linux, files(&f), || None).unwrap();
        assert_eq!(got.node, PathBuf::from("/opt/Agent Studio/agent-studio"));
    }

    #[test]
    fn ps_listing_works_here() {
        let procs = list_processes().expect("ps");
        assert!(procs.iter().any(|p| p.pid == std::process::id()), "this test process is listed");
    }
}
