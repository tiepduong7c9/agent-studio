//! P3-M2: the engine on an SSH host, end to end — the repo's engine build
//! (the sandbox's copy of engine/dist with the fake adapter) provisioned
//! behind a throw-away local sshd (PLAN D28), the remote daemon started by
//! connect-info, the tunnel over the ControlMaster, the ordinary engine
//! client over it.
//!
//! SAFETY: the test sshd runs as this user on this machine, so the "remote"
//! home IS the real home. Every remote command therefore runs with HOME,
//! XDG_RUNTIME_DIR and TMPDIR inside the sandbox (`RemoteSetup::remote_env`,
//! set before and after the login shell's profile), the sshd's ForceCommand
//! wrapper sets a temp HOME too, `RemoteSetup::expect_home` makes the connect
//! stop before anything is written if `$HOME` isn't that folder, and each
//! test asserts `echo $HOME` itself before the first engine start. Daemons
//! are killed by pid, only those whose command line is inside the temp
//! folder. Nothing touches ~/.ssh, an ssh-agent, ~/.agent-studio,
//! ~/.agent-studio-server or the Keychain.

#[path = "support/sshd.rs"]
mod sshd;

use engine_client::hub::{self, Reconnect};
use engine_client::sandbox::Sandbox;
use engine_client::{Client, SessionThread};
use host::remote::{connect_host, Link, RemoteEngine, RemoteError, RemoteSetup};
use host::ssh::{Ssh, SshSetup};
use serde_json::{json, Value};
use sshd::{start_or_skip, TestSshd};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use studio_core::remote::Step;
use studio_core::ssh::ErrorKind;

const T: Duration = Duration::from_secs(20);
const CTX: &str = "remote-contract-test";

struct Remote {
    ssh: Arc<Ssh>,
    home: PathBuf,
    setup: Arc<RemoteSetup>,
    // Last: the server goes after every connection to it.
    sshd: TestSshd,
}

impl Drop for Remote {
    fn drop(&mut self) {
        self.ssh.shutdown();
        kill_daemons_in(&self.home);
    }
}

/// Kills the engine daemons (and helper processes) started inside `home` —
/// found by command line, so only processes of this test's temp folder.
fn kill_daemons_in(home: &Path) {
    let h = home.display().to_string();
    assert!(h.starts_with("/private/tmp/") || h.starts_with("/tmp/"), "only temp folders: {h}");
    let Ok(procs) = engine_client::guard::list_processes() else { return };
    for p in procs.iter().filter(|p| p.cmd.contains(&h)) {
        let _ = std::process::Command::new("kill").arg("-KILL").arg(p.pid.to_string()).stderr(std::process::Stdio::null()).status();
    }
}

fn engine_id(sb: &Sandbox) -> String {
    String::from_utf8(sb.cli(&["version"]).unwrap().stdout).unwrap().trim().to_string()
}

fn remote(sb: &Sandbox, name: &str) -> Option<Remote> {
    let sshd = start_or_skip(false)?;
    sshd.trust();
    let mut s = SshSetup::new(sshd.control_dir());
    s.config_file = Some(sshd.client_config());
    s.env_remove = vec!["SSH_AUTH_SOCK".into()];
    s.connect_wait = Duration::from_secs(20);
    let ssh = Arc::new(Ssh::new(s));
    let home = sb.make_remote_home(name).unwrap();
    let mut setup = RemoteSetup::new(sb.remote_tarball().unwrap(), engine_id(sb), CTX);
    setup.remote_env = sb.remote_env(&home);
    setup.expect_home = Some(home.display().to_string());
    Some(Remote { ssh, home, setup: Arc::new(setup), sshd })
}

impl Remote {
    fn target(&self) -> studio_core::ssh::Target {
        self.sshd.target(Some("id_plain"))
    }

    fn engine(&self) -> RemoteEngine {
        let h = self.ssh.connect(&self.target()).expect("ssh connect");
        RemoteEngine::new(h, self.setup.clone())
    }

    /// The safety check every test makes before the first engine start.
    fn assert_temp_home(&self) {
        let out = self.engine().run("echo \"$HOME\"", 15, None).unwrap();
        let got = out.stdout_text().trim().lines().last().unwrap_or("").to_string();
        assert_eq!(got, self.home.display().to_string(), "the remote HOME must be the temp folder");
        assert_ne!(Some(got.as_str()), std::env::var("HOME").ok().as_deref());
    }

    fn connect(&self) -> Result<Link, RemoteError> {
        connect_host(&self.ssh, &self.target(), &self.setup, &|_| {})
    }

    fn connect_steps(&self) -> (Result<Link, RemoteError>, Vec<Step>) {
        let steps = Mutex::new(Vec::new());
        let r = connect_host(&self.ssh, &self.target(), &self.setup, &|s| steps.lock().unwrap().push(s));
        (r, steps.into_inner().unwrap())
    }

    fn install(&self) -> PathBuf {
        self.home.join(".agent-studio-server").join(&self.setup.engine_id)
    }

    fn daemon_pid(&self) -> Option<u32> {
        std::fs::read_to_string(self.home.join(".agent-studio/daemon.pid")).ok()?.trim().parse().ok()
    }

    /// A reconnect connector, as the app makes one.
    fn connector(&self) -> hub::Connector {
        let (ssh, target, setup) = (self.ssh.clone(), self.target(), self.setup.clone());
        Arc::new(move || connect_host(&ssh, &target, &setup, &|_| {}).map(|l| l.client).map_err(RemoteError::into_anyhow))
    }
}

fn until<V>(what: &str, mut f: impl FnMut() -> Option<V>) -> V {
    let end = Instant::now() + T;
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn collect(rx: &Receiver<Value>, mut pred: impl FnMut(&Value, &[Value]) -> bool) -> Vec<Value> {
    let end = Instant::now() + T;
    let mut all = Vec::new();
    loop {
        let left = end.saturating_duration_since(Instant::now());
        let e = rx
            .recv_timeout(left)
            .unwrap_or_else(|_| panic!("timed out; got {:?}", all.iter().map(|e: &Value| e["type"].clone()).collect::<Vec<_>>()));
        all.push(e);
        if pred(all.last().unwrap(), &all) {
            return all;
        }
    }
}

fn turn_done(e: &Value, all: &[Value]) -> bool {
    all.iter().any(|x| x["type"] == "acp_stop") && e["type"] == "acp_status" && e["claudeStatus"] == "idle"
}

fn new_session(c: &Client, cwd: &Path) -> String {
    std::fs::create_dir_all(cwd).unwrap();
    let meta = c.create_session(cwd.to_str().unwrap(), Some("phiên từ xa ✨")).unwrap();
    until("session ready", || c.snapshot(&meta.id).unwrap().filter(|s| s.acp_session_id.is_some() && s.mode_state.is_some()));
    meta.id
}

fn wait_closed(c: &Client) {
    until("the client sees the drop", || c.is_closed().then_some(()));
}

fn reconnect(r: &Remote) -> Client {
    let connect = r.connector();
    match hub::reconnect_guarded(&*connect, |_| true, || 0, |_| {}) {
        Reconnect::Connected(c) => c,
        Reconnect::GaveUp => panic!("gave up reconnecting"),
        Reconnect::Refused(g) => panic!("refused: {g}"),
    }
}

#[test]
fn provision_fresh_then_cached_then_sessions_over_the_tunnel() {
    let sb = Sandbox::new().unwrap();
    let Some(r) = remote(&sb, "rh-é") else { return };
    r.assert_temp_home();

    // Fresh: uploaded, unpacked, the native binary linked from the pre-seeded cache.
    let t0 = Instant::now();
    let (link, steps) = r.connect_steps();
    let link = link.unwrap_or_else(|e| panic!("connect: {e} — {:?}", e.detail()));
    eprintln!("fresh provision + connect: {:?}", t0.elapsed());
    assert!(link.prov.uploaded, "a fresh host gets the engine");
    assert!(link.prov.native.starts_with("INSTALLED claude-agent-sdk-"), "native: {}", link.prov.native);
    assert!(matches!(steps.first(), Some(Step::Checking)));
    assert!(steps.iter().any(|s| matches!(s, Step::Uploading { bytes } if *bytes > 1000)));
    assert!(steps.contains(&Step::Unpacking) && steps.contains(&Step::Native) && steps.last() == Some(&Step::Starting));
    assert!(r.install().join("dist/cli.js").is_file(), "same layout as Electron: ~/.agent-studio-server/<id>/dist/cli.js");
    assert!(!r.install().join("engine.tgz").exists(), "the tarball is removed after unpacking");
    let natives: Vec<_> = std::fs::read_dir(r.home.join(".agent-studio-server/natives")).unwrap().flatten().collect();
    assert_eq!(natives.len(), 1, "one cached native");
    assert_eq!(link.info.version, r.setup.engine_id);
    assert!(link.info.socket.starts_with(&r.home), "the remote daemon's socket is under the temp home: {:?}", link.info.socket);
    assert!(host::remote::is_socket(&link.tunnel), "the tunnel's local end");
    assert!(r.daemon_pid().is_some(), "the remote daemon runs (in the temp home)");

    // Engine contract calls over the tunnel, with non-ASCII text both ways.
    let c = link.client.clone();
    assert_eq!(c.ping().unwrap(), "pong");
    assert_eq!(c.call("ping", "echo", Some(json!("xin chào 👋 – ✓"))).unwrap(), json!("xin chào 👋 – ✓"));
    assert!(c.list_sessions().unwrap().is_empty());
    let cwd = r.home.join("dự án ✨");
    let sid = new_session(&c, &cwd);
    let listed = c.list_sessions().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].cwd, cwd.to_str().unwrap(), "a non-ASCII folder round-trips");
    assert_eq!(listed[0].name, "phiên từ xa ✨");
    let (_sub, rx) = c.listen_channel("sessionManager", "onSessionEvent", Some(json!(sid)));
    std::thread::sleep(Duration::from_millis(50));
    c.prompt_text(&sid, "chào máy chủ 🌏").unwrap();
    let events = collect(&rx, turn_done);
    let text: String =
        events.iter().filter(|e| e["type"] == "acp_update").filter_map(|e| e["update"]["content"]["text"].as_str()).collect();
    assert!(text.contains("chào máy chủ 🌏"), "the echo streams back: {text}");
    // Electron's way of closing: the client goes, the daemon stays.
    let pid = r.daemon_pid();
    RemoteEngine::new(r.ssh.get(&r.target().id).unwrap(), r.setup.clone()).close(&link);
    assert!(!link.tunnel.exists(), "the tunnel's socket is gone");

    // Cached: no upload, the native already linked, the same daemon.
    let t0 = Instant::now();
    let (again, steps) = r.connect_steps();
    let again = again.unwrap();
    eprintln!("cached connect: {:?}", t0.elapsed());
    assert!(!again.prov.uploaded, "the cached install is reused");
    assert!(again.prov.native.starts_with("OK claude-agent-sdk-"), "native: {}", again.prov.native);
    assert!(!steps.iter().any(|s| matches!(s, Step::Uploading { .. })));
    assert_eq!(r.daemon_pid(), pid, "the daemon kept running between connects");
    assert_eq!(again.client.list_sessions().unwrap()[0].id, sid, "and still has the session");
}

#[test]
fn a_different_build_on_the_host_is_refused_unless_allowed() {
    let sb = Sandbox::new().unwrap();
    let Some(r) = remote(&sb, "rh-g") else { return };
    r.assert_temp_home();
    // Another build's daemon on the host's state dir: a stand-in process whose
    // command line is what the engine starts (`…/<id>/dist/daemon.js
    // --engine-id=… --state-dir=…`), all inside the temp home.
    let other_id = format!("{}+f00df00d", r.setup.engine_id.split('+').next().unwrap());
    let dist = r.home.join(".agent-studio-server").join(&other_id).join("dist");
    std::fs::create_dir_all(&dist).unwrap();
    std::fs::write(dist.join("daemon.js"), "setInterval(() => {}, 1 << 30)\n").unwrap();
    let mut other = std::process::Command::new(&sb.node)
        .arg(dist.join("daemon.js"))
        .arg(format!("--engine-id={other_id}"))
        .arg(format!("--state-dir={}", r.home.join(".agent-studio").display()))
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(300));

    match r.connect() {
        Err(RemoteError::Guard(engine_client::guard::GuardError::Conflict(c), _)) => {
            assert_eq!(c.selected, r.setup.engine_id);
            assert_eq!(c.running.len(), 1);
            assert_eq!(c.running[0].id.as_deref(), Some(other_id.as_str()));
            assert_eq!(c.running[0].pid, other.id());
        }
        Err(e) => panic!("expected the guard to refuse, got {e}"),
        Ok(_) => panic!("expected the guard to refuse, it connected"),
    }
    assert!(other.try_wait().unwrap().is_none(), "the other build's daemon still runs");
    assert!(r.daemon_pid().is_none(), "no daemon of ours was started");
    // Not retried by the reconnect loop either (waiting won't change it).
    let tries = Mutex::new(0);
    let connect = r.connector();
    let got = hub::reconnect_guarded(
        &|| {
            *tries.lock().unwrap() += 1;
            connect()
        },
        |_| true,
        || 0,
        |_| {},
    );
    assert!(matches!(got, Reconnect::Refused(_)));
    assert_eq!(*tries.lock().unwrap(), 1);

    // --allow-engine-restart: connect-info retires it and starts ours.
    let mut allowed = (*r.setup).clone();
    allowed.allow_restart = true;
    let link = connect_host(&r.ssh, &r.target(), &Arc::new(allowed), &|_| {}).unwrap();
    assert_eq!(link.client.ping().unwrap(), "pong");
    until("the other build retired", || other.try_wait().unwrap().map(|_| ()));
}

#[test]
fn reconnects_after_the_tunnel_the_master_and_the_daemon_die() {
    let sb = Sandbox::new().unwrap();
    let Some(r) = remote(&sb, "rh-r") else { return };
    r.assert_temp_home();
    let link = r.connect().unwrap();
    let c = link.client.clone();
    let sid = new_session(&c, &r.home.join("proj"));
    c.prompt_text(&sid, "trước khi mất kết nối").unwrap();
    until("first turn done", || (c.snapshot(&sid).unwrap()?.events.iter().any(|e| e["type"] == "acp_stop")).then_some(()));

    // Attached thread (subscribe, then snapshot), as the app holds it.
    let mut thread = SessionThread::new();
    thread.apply_snapshot(c.snapshot(&sid).unwrap().unwrap());
    let users = |t: &SessionThread| t.thread_items().iter().filter(|i| matches!(i, engine_client::ThreadItem::User { .. })).count();
    assert_eq!(users(&thread), 1);

    // 1. The tunnel drops (the forward is cancelled, its connection ends).
    let eng = RemoteEngine::new(r.ssh.get(&r.target().id).unwrap(), r.setup.clone());
    eng.host.cancel_forward(&link.tunnel, &link.info.socket.to_string_lossy());
    c.close();
    wait_closed(&c);
    let t0 = Instant::now();
    let c = reconnect(&r);
    eprintln!("reconnect after the tunnel dropped: {:?}", t0.elapsed());
    assert!(c.list_sessions().unwrap().iter().any(|m| m.id == sid), "the session is still there");
    // Resync: the same thread re-seated from a fresh snapshot, no duplicates.
    thread.begin_resync();
    thread.apply_snapshot(c.snapshot(&sid).unwrap().unwrap());
    assert_eq!(users(&thread), 1, "no duplicated prompt after the resync");

    // 2. The master dies (network gone, ssh killed): the tunnel goes with it;
    // the same reconnect loop makes a new SSH connection.
    let old_master = eng.host.master_pid().expect("master pid");
    let _ = std::process::Command::new("kill").arg("-KILL").arg(old_master.to_string()).status();
    wait_closed(&c);
    let t0 = Instant::now();
    let c = reconnect(&r);
    eprintln!("reconnect after the master died: {:?}", t0.elapsed());
    assert!(t0.elapsed() < Duration::from_secs(15));
    let new_master = r.ssh.get(&r.target().id).unwrap().master_pid().unwrap();
    assert_ne!(new_master, old_master, "a new master");
    assert!(c.list_sessions().unwrap().iter().any(|m| m.id == sid));
    c.prompt_text(&sid, "sau khi nối lại").unwrap();
    until("the second turn", || {
        let s = c.snapshot(&sid).unwrap()?;
        (s.events.iter().filter(|e| e["type"] == "acp_stop").count() >= 2).then_some(())
    });
    thread.begin_resync();
    thread.apply_snapshot(c.snapshot(&sid).unwrap().unwrap());
    assert_eq!(users(&thread), 2);

    // 3. The remote daemon dies: connect-info starts it again; the session was persisted.
    let pid = r.daemon_pid().unwrap();
    let _ = std::process::Command::new("kill").arg("-KILL").arg(pid.to_string()).status();
    wait_closed(&c);
    let t0 = Instant::now();
    let c = reconnect(&r);
    eprintln!("reconnect after the daemon died: {:?}", t0.elapsed());
    assert_ne!(r.daemon_pid(), Some(pid), "a new daemon");
    assert!(c.list_sessions().unwrap().iter().any(|m| m.id == sid), "the session survived the daemon");
}

#[test]
fn two_hosts_at_once_and_the_local_engine() {
    let mut sb = Sandbox::new().unwrap();
    let Some(a) = remote(&sb, "rh-a") else { return };
    let Some(b) = remote(&sb, "rh-b") else { return };
    a.assert_temp_home();
    b.assert_temp_home();
    let local = sb.connect(CTX).unwrap();
    let (la, lb) = std::thread::scope(|s| {
        let ja = s.spawn(|| a.connect());
        let jb = s.spawn(|| b.connect());
        (ja.join().unwrap().unwrap(), jb.join().unwrap().unwrap())
    });
    assert_ne!(la.tunnel, lb.tunnel, "a tunnel per host");
    assert_ne!(la.info.socket, lb.info.socket);
    let sa = new_session(&la.client, &a.home.join("máy A"));
    let sb_ = new_session(&lb.client, &b.home.join("máy B"));
    let sl = new_session(&local, &sb.make_dir("cục bộ").unwrap());
    let ids = |c: &Client| c.list_sessions().unwrap().into_iter().map(|m| m.id).collect::<Vec<_>>();
    assert_eq!(ids(&la.client), vec![sa.clone()]);
    assert_eq!(ids(&lb.client), vec![sb_.clone()]);
    assert_eq!(ids(&local), vec![sl.clone()]);
    // One host dropping leaves the others alone.
    let pid = a.daemon_pid().unwrap();
    let _ = std::process::Command::new("kill").arg("-KILL").arg(pid.to_string()).status();
    wait_closed(&la.client);
    assert_eq!(lb.client.ping().unwrap(), "pong");
    assert_eq!(local.ping().unwrap(), "pong");
    let ca = reconnect(&a);
    assert_eq!(ids(&ca), vec![sa]);
    drop(local);
    sb.stop_daemon();
}

#[test]
fn prune_removes_old_installs_but_keeps_one_in_use() {
    let sb = Sandbox::new().unwrap();
    let Some(r) = remote(&sb, "rh-p") else { return };
    r.assert_temp_home();
    let base = r.home.join(".agent-studio-server");
    std::fs::create_dir_all(base.join("0.0.1+0ld0ld00/dist")).unwrap();
    std::fs::create_dir_all(base.join("0.0.2+b05yb05y/dist")).unwrap();
    // A process still naming the busy folder (a script inside it, kept running).
    let busy_path = base.join("0.0.2+b05yb05y/dist/x.js");
    std::fs::write(&busy_path, "setInterval(() => {}, 1 << 30)\n").unwrap();
    let mut busy = std::process::Command::new(&sb.node).arg(&busy_path).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let _link = r.connect().unwrap();
    until("the old install pruned", || (!base.join("0.0.1+0ld0ld00").exists()).then_some(()));
    assert!(base.join("0.0.2+b05yb05y").exists(), "a folder in use is kept");
    assert!(base.join("natives").exists() && r.install().exists());
    let _ = busy.kill();
    let _ = busy.wait();
}

#[test]
fn version_check_timeouts_and_errors() {
    let sb = Sandbox::new().unwrap();
    let Some(r) = remote(&sb, "rh-v") else { return };
    r.assert_temp_home();
    let eng = r.engine();
    // A command that hangs is stopped (Electron bug 2).
    let t0 = Instant::now();
    match eng.run("sleep 30", 1, None) {
        Err(RemoteError::Ssh(e)) => assert_eq!(e.kind, ErrorKind::Timeout, "{}", e.message),
        other => panic!("expected a timeout, got {:?}", other.map(|o| o.code)),
    }
    assert!(t0.elapsed() < Duration::from_secs(5));

    // A Node that is too old: Electron's message, nothing installed.
    let bin = r.home.join("oldnode");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("node"), "#!/bin/sh\necho v16.20.2\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(bin.join("node"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut old = (*r.setup).clone();
    for (k, v) in old.remote_env.iter_mut() {
        if k == "PATH" {
            *v = format!("{}:/usr/bin:/bin", bin.display());
        }
    }
    let e = RemoteEngine::new(eng.host.clone(), Arc::new(old)).provision(&|_| {}).unwrap_err();
    assert_eq!(e.message(), "Remote Node.js is too old (v16.20.2); need >=18.");
    assert!(!r.install().exists());

    // A wrong cached install (another build's files under this id) is replaced.
    std::fs::create_dir_all(r.install().join("dist")).unwrap();
    std::fs::write(r.install().join("dist/cli.js"), "console.log('0.0.0+deadbeef')\n").unwrap();
    let p = eng.provision(&|_| {}).unwrap();
    assert!(p.uploaded, "the version check failed, so the engine was installed again");

    // expect_home guards against a command running with the real home.
    let mut wrong = (*r.setup).clone();
    wrong.expect_home = Some("/nonexistent-home".into());
    let e = RemoteEngine::new(eng.host.clone(), Arc::new(wrong)).provision(&|_| {}).unwrap_err();
    assert!(e.message().contains("nothing was installed or started"), "{}", e.message());
}
