//! P3-M1 (SSH-002, SSH-003; PLAN D25): SSH through the system OpenSSH client.
//!
//! One **master** per host: `ssh -M -N` run as the app's own child process
//! with its ControlPath in a short private folder. Every remote command is a
//! mux client over it (`ssh -S <socket> … sh -lc '<cmd>'`, ~10–25 ms), so
//! everything on a host shares one connection and one sign-in. ssh reads the
//! user's `~/.ssh/config` (aliases, ProxyJump, agents, known_hosts) unless a
//! `-F` file is given (tests and the sandbox); the app's own `-o` options come
//! first and win.
//!
//! What this does that the Electron app didn't (PLAN Phase 3, bugs 1–7):
//! output is kept as bytes until the command ends, then decoded once (no
//! split UTF-8); every command has a timeout and an output cap; the host
//! identity includes a non-default port; two connects at once share one
//! attempt; errors are values (nothing here panics on a second failure); the
//! master's exit is seen at once (the app waits on its process) and the next
//! command — or an immediate background attempt — connects again.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, Instant};
use studio_core::ssh::{self as logic, Base, ErrorKind, SshError, Target};

/// How ssh is run, shared by every host.
#[derive(Clone, Debug)]
pub struct SshSetup {
    /// `/usr/bin/ssh` when present, else `ssh` from PATH.
    pub program: PathBuf,
    /// `-F` (tests, the sandbox); None = the user's own config.
    pub config_file: Option<PathBuf>,
    /// The masters' sockets (private, short: see [`control_dir_for`]).
    pub control_dir: PathBuf,
    /// Added to every ssh's environment (the askpass helper).
    pub env: Vec<(String, String)>,
    /// Removed from every ssh's environment (tests: SSH_AUTH_SOCK).
    pub env_remove: Vec<String>,
    /// How long a connect may take while no prompt is open.
    pub connect_wait: Duration,
}

impl SshSetup {
    pub fn new(control_dir: PathBuf) -> SshSetup {
        let sys = PathBuf::from("/usr/bin/ssh");
        SshSetup {
            program: if sys.is_file() { sys } else { PathBuf::from("ssh") },
            config_file: None,
            control_dir,
            env: Vec::new(),
            env_remove: Vec::new(),
            connect_wait: Duration::from_secs(30),
        }
    }

    fn base(&self, control_path: &Path) -> Base {
        Base {
            config_file: self.config_file.as_ref().map(|p| p.to_string_lossy().into_owned()),
            control_path: control_path.to_string_lossy().into_owned(),
        }
    }

    fn command(&self, args: &[String]) -> Command {
        let mut c = Command::new(&self.program);
        c.args(args);
        for (k, v) in &self.env {
            c.env(k, v);
        }
        for k in &self.env_remove {
            c.env_remove(k);
        }
        // Not in the terminal's process group: a Ctrl-C there is the app's.
        std::os::unix::process::CommandExt::process_group(&mut c, 0);
        c
    }
}

/// The sockets' folder: `<data>/ssh` when its paths fit the 104-byte socket
/// limit, else `/tmp/agent-studio-rs-<uid>`.
pub fn control_dir_for(data_dir: &Path) -> PathBuf {
    let d = data_dir.join("ssh");
    if logic::control_dir_fits(&d.to_string_lossy()) {
        return d;
    }
    PathBuf::from(format!("/tmp/agent-studio-rs-{}", uid()))
}

fn uid() -> u32 {
    extern "C" {
        fn getuid() -> u32;
    }
    // SAFETY: getuid has no preconditions and can't fail.
    unsafe { getuid() }
}

/// Creates `dir` (0700) and checks it is ours and private: the sockets in it
/// give a shell on the host to whoever can open them.
pub fn ensure_private_dir(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let m = std::fs::symlink_metadata(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    use std::os::unix::fs::MetadataExt;
    if !m.is_dir() || m.uid() != uid() {
        return Err(format!("{} isn't a folder of this user", dir.display()));
    }
    if m.mode() & 0o077 != 0 {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    Ok(())
}

fn signal(pid: u32, sig: i32) -> bool {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    // SAFETY: kill(2) with a pid we started; a stale pid only fails (ESRCH).
    unsafe { kill(pid as i32, sig) == 0 }
}

const SIGTERM: i32 = 15;

fn is_socket(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_socket())
}

/// A remote command's result: bytes until complete, decoded only as a whole.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Output {
    /// The remote exit code (None: killed by a signal).
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Output {
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }

    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    pub fn stderr_text(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }
}

#[derive(Clone, Debug)]
pub struct ExecOpts {
    pub timeout: Duration,
    /// Cap on stdout (Electron's 4 / 16 / 64 MB); stderr is capped at 1 MB.
    pub max_bytes: usize,
    /// Piped into the command's stdin (an upload).
    pub stdin: Option<Arc<Vec<u8>>>,
}

impl Default for ExecOpts {
    fn default() -> Self {
        ExecOpts { timeout: Duration::from_secs(30), max_bytes: logic::CAP_DEFAULT, stdin: None }
    }
}

impl ExecOpts {
    pub fn timeout(t: Duration) -> ExecOpts {
        ExecOpts { timeout: t, ..Default::default() }
    }
}

const STDERR_CAP: usize = 1024 * 1024;
/// sshd's MaxSessions defaults to 10 channels per connection.
const MAX_SESSIONS: usize = 8;

/// What happened to a host (for the UI's status).
#[derive(Clone, Debug, PartialEq)]
pub enum HostEvent {
    Connecting,
    Connected,
    /// The master ended, or a reconnect failed.
    Lost(SshError),
    /// Disconnected on purpose.
    Closed,
}

pub type Listener = Arc<dyn Fn(&str, &HostEvent) + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Conn {
    Idle,
    Connecting,
    Up,
    Closed,
}

struct St {
    conn: Conn,
    /// Bumped by every connect attempt.
    attempt: u64,
    last_error: Option<SshError>,
    /// The master's pid while Up.
    pid: Option<u32>,
    /// Bumped when a master comes up (a stale watcher does nothing).
    gen: u64,
    /// Ever connected (a failure afterwards is "lost").
    was_up: bool,
    /// Commands running now.
    sessions: usize,
}

struct Shared {
    listener: RwLock<Option<Listener>>,
    masters_started: AtomicUsize,
    /// host id → prompts open (a connect doesn't time out while one is).
    prompts: Mutex<HashMap<String, usize>>,
}

impl Shared {
    fn emit(&self, id: &str, ev: HostEvent) {
        let l = self.listener.read().ok().and_then(|l| l.clone());
        if let Some(l) = l {
            l(id, &ev);
        }
    }

    fn prompts_open(&self, id: &str) -> bool {
        self.prompts.lock().map(|m| m.get(id).copied().unwrap_or(0) > 0).unwrap_or(false)
    }
}

/// All hosts (P3-M2's Hub holds one of these).
pub struct Ssh {
    setup: RwLock<Arc<SshSetup>>,
    hosts: Mutex<HashMap<String, Arc<Host>>>,
    shared: Arc<Shared>,
}

impl Ssh {
    pub fn new(setup: SshSetup) -> Ssh {
        Ssh {
            setup: RwLock::new(Arc::new(setup)),
            hosts: Mutex::new(HashMap::new()),
            shared: Arc::new(Shared {
                listener: RwLock::new(None),
                masters_started: AtomicUsize::new(0),
                prompts: Mutex::new(HashMap::new()),
            }),
        }
    }

    pub fn setup(&self) -> Arc<SshSetup> {
        self.setup.read().map(|s| s.clone()).unwrap_or_else(|e| e.into_inner().clone())
    }

    /// New hosts use `setup` (open ones keep theirs).
    pub fn set_setup(&self, setup: SshSetup) {
        if let Ok(mut s) = self.setup.write() {
            *s = Arc::new(setup);
        }
    }

    pub fn set_listener(&self, l: Listener) {
        if let Ok(mut s) = self.shared.listener.write() {
            *s = Some(l);
        }
    }

    /// Masters started so far (tests: two connects at once start one).
    pub fn masters_started(&self) -> usize {
        self.shared.masters_started.load(Ordering::SeqCst)
    }

    /// The askpass handler marks a prompt open / closed for a host.
    pub fn prompt_open(&self, id: &str, open: bool) {
        if let Ok(mut m) = self.shared.prompts.lock() {
            let n = m.entry(id.to_string()).or_insert(0);
            if open {
                *n += 1;
            } else {
                *n = n.saturating_sub(1);
            }
        }
    }

    pub fn get(&self, id: &str) -> Option<Arc<Host>> {
        self.hosts.lock().ok()?.get(id).cloned()
    }

    /// Connects (or reuses the live connection of) `target`'s host. Concurrent
    /// calls for one host share one attempt (Electron bug 5).
    pub fn connect(&self, target: &Target) -> Result<Arc<Host>, SshError> {
        let host = {
            let mut hosts = self.hosts.lock().map_err(|_| poisoned())?;
            let reuse = hosts.get(&target.id).filter(|h| h.target == *target || h.is_up()).cloned();
            match reuse {
                Some(h) => h,
                None => {
                    // Another way to the same host (a new key, say): the old
                    // object is dropped once nothing uses it.
                    if let Some(old) = hosts.remove(&target.id) {
                        old.close();
                    }
                    let setup = self.setup();
                    let control_path = setup.control_dir.join(logic::control_name(&target.id));
                    let h = Arc::new(Host {
                        target: target.clone(),
                        setup,
                        control_path,
                        st: Mutex::new(St {
                            conn: Conn::Idle,
                            attempt: 0,
                            last_error: None,
                            pid: None,
                            gen: 0,
                            was_up: false,
                            sessions: 0,
                        }),
                        cv: Condvar::new(),
                        cancel: AtomicBool::new(false),
                        master_err: Mutex::new(None),
                        shared: self.shared.clone(),
                    });
                    hosts.insert(target.id.clone(), h.clone());
                    h
                }
            }
        };
        host.reopen();
        host.ensure()?;
        Ok(host)
    }

    /// Ends a host's connection (its master exits) and forgets the object.
    pub fn disconnect(&self, id: &str) {
        let h = self.hosts.lock().ok().and_then(|mut m| m.remove(id));
        if let Some(h) = h {
            h.close();
        }
    }

    /// Every connection ends (app quit).
    pub fn shutdown(&self) {
        let all: Vec<Arc<Host>> = self.hosts.lock().map(|mut m| m.drain().map(|(_, h)| h).collect()).unwrap_or_default();
        for h in all {
            h.close();
        }
    }

    /// What `~/.ssh/config` (or the `-F` file) makes of the dialog's fields:
    /// `ssh -G`, no connection.
    pub fn resolve(&self, form: &logic::FormTarget) -> Result<logic::Resolved, SshError> {
        let setup = self.setup();
        let cfg = setup.config_file.as_ref().map(|p| p.to_string_lossy().into_owned());
        let mut c = setup.command(&logic::resolve_args(cfg.as_deref(), form));
        let out = run_capped(&mut c, None, Duration::from_secs(10), 256 * 1024)
            .map_err(|e| SshError::new(ErrorKind::Other, format!("Couldn't run ssh: {e}")))?;
        let text = out.stdout_text();
        match (out.success(), logic::parse_resolved(&text)) {
            (true, Some(r)) => Ok(r),
            _ => {
                let mut e = logic::error_from_stderr(&out.stderr_text(), &form.destination);
                e.message = format!("ssh can't use “{}”: {}", form.destination, logic::stderr_tail(&out.stderr_text(), 2));
                Err(e)
            }
        }
    }

    /// Masters left by an app that didn't quit cleanly: asked to exit.
    pub fn cleanup_stale(&self) {
        let setup = self.setup();
        let Ok(rd) = std::fs::read_dir(&setup.control_dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            // Only masters' sockets (16 hex digits), not the askpass socket.
            let name = e.file_name();
            let n = name.to_string_lossy();
            if n.len() == 16 && n.chars().all(|c| c.is_ascii_hexdigit()) && is_socket(&p) {
                stop_master(&setup, &p, None);
            }
        }
    }
}

fn poisoned() -> SshError {
    SshError::new(ErrorKind::Other, "Internal error (lock poisoned).")
}

/// `ssh -O exit` on a socket (2 s at most), then the pid if given, then the file.
fn stop_master(setup: &SshSetup, socket: &Path, pid: Option<u32>) {
    let t = Target {
        id: String::new(),
        label: String::new(),
        destination: "agent-studio-master".into(),
        user: None,
        port: None,
        identity: None,
    };
    let mut c = setup.command(&logic::control_args(&t, &setup.base(socket), "exit"));
    let _ = run_capped(&mut c, None, Duration::from_secs(2), 64 * 1024);
    if let Some(pid) = pid {
        signal(pid, SIGTERM);
    }
    let _ = std::fs::remove_file(socket);
}

/// One host's connection.
pub struct Host {
    pub target: Target,
    setup: Arc<SshSetup>,
    control_path: PathBuf,
    st: Mutex<St>,
    cv: Condvar,
    cancel: AtomicBool,
    /// The running master's stderr (its last words when it ends).
    master_err: Mutex<Option<Arc<Mutex<Vec<u8>>>>>,
    shared: Arc<Shared>,
}

impl Host {
    pub fn id(&self) -> &str {
        &self.target.id
    }

    pub fn is_up(&self) -> bool {
        self.st.lock().is_ok_and(|s| s.conn == Conn::Up)
    }

    /// The master's pid (tests kill it).
    pub fn master_pid(&self) -> Option<u32> {
        self.st.lock().ok()?.pid
    }

    pub fn control_path(&self) -> &Path {
        &self.control_path
    }

    /// The last connect error.
    pub fn last_error(&self) -> Option<SshError> {
        self.st.lock().ok()?.last_error.clone()
    }

    fn reopen(&self) {
        if let Ok(mut s) = self.st.lock() {
            if s.conn == Conn::Closed {
                s.conn = Conn::Idle;
            }
        }
    }

    /// Stops a connect in progress (the dialog's Cancel).
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// Connected, or connects now (sharing an attempt already running).
    pub fn ensure(self: &Arc<Self>) -> Result<(), SshError> {
        let mut st = self.st.lock().map_err(|_| poisoned())?;
        loop {
            match st.conn {
                Conn::Up => return Ok(()),
                Conn::Closed => return Err(SshError::new(ErrorKind::NotConnected, format!("Not connected to {}.", self.target.label))),
                Conn::Connecting => {
                    let mine = st.attempt;
                    while st.conn == Conn::Connecting && st.attempt == mine {
                        st = self.cv.wait(st).map_err(|_| poisoned())?;
                    }
                    if st.conn == Conn::Up {
                        return Ok(());
                    }
                    if st.attempt == mine {
                        return Err(st.last_error.clone().unwrap_or_else(|| SshError::new(ErrorKind::Other, "Connect failed.")));
                    }
                }
                Conn::Idle => break,
            }
        }
        st.conn = Conn::Connecting;
        st.attempt += 1;
        drop(st);
        self.cancel.store(false, Ordering::SeqCst);
        self.shared.emit(&self.target.id, HostEvent::Connecting);
        let r = self.start_master();
        let mut st = self.st.lock().map_err(|_| poisoned())?;
        let out = match r {
            Ok(child) if st.conn == Conn::Connecting => {
                st.conn = Conn::Up;
                st.pid = Some(child.id());
                st.gen += 1;
                st.was_up = true;
                st.last_error = None;
                let (gen, me) = (st.gen, self.clone());
                std::thread::Builder::new()
                    .name("ssh-master".into())
                    .spawn(move || me.watch(child, gen))
                    .map_err(|e| SshError::new(ErrorKind::Other, e.to_string()))?;
                Ok(())
            }
            Ok(mut child) => {
                // Closed while connecting: this master isn't wanted.
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(&self.control_path);
                Err(SshError::new(ErrorKind::Cancelled, "Disconnected."))
            }
            Err(e) => {
                if st.conn == Conn::Connecting {
                    st.conn = Conn::Idle;
                }
                st.last_error = Some(e.clone());
                Err(e)
            }
        };
        let was_up = st.was_up;
        drop(st);
        self.cv.notify_all();
        match &out {
            Ok(()) => self.shared.emit(&self.target.id, HostEvent::Connected),
            Err(e) if e.kind != ErrorKind::Cancelled || was_up => self.shared.emit(&self.target.id, HostEvent::Lost(e.clone())),
            Err(_) => {}
        }
        out
    }

    /// Starts the master and waits until its socket appears.
    fn start_master(&self) -> Result<Child, SshError> {
        let t = &self.target;
        if let Some(id) = &t.identity {
            if std::fs::File::open(id).is_err() {
                return Err(logic::key_unreadable(id));
            }
        }
        ensure_private_dir(&self.setup.control_dir).map_err(|e| SshError::new(ErrorKind::Other, e))?;
        if self.control_path.exists() {
            stop_master(&self.setup, &self.control_path, None);
        }
        let mut c = self.setup.command(&logic::master_args(t, &self.setup.base(&self.control_path)));
        c.env(crate::askpass::ENV_HOST, &t.id).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
        let mut child = c.spawn().map_err(|e| SshError::new(ErrorKind::Other, format!("Couldn't run ssh: {e}")))?;
        self.shared.masters_started.fetch_add(1, Ordering::SeqCst);
        let errbuf = Arc::new(Mutex::new(Vec::<u8>::new()));
        if let Some(mut err) = child.stderr.take() {
            let buf = errbuf.clone();
            let _ = std::thread::Builder::new().name("ssh-master-err".into()).spawn(move || {
                let mut chunk = [0u8; 4096];
                while let Ok(n) = err.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    if let Ok(mut b) = buf.lock() {
                        b.extend_from_slice(&chunk[..n]);
                        // Keep the tail.
                        if b.len() > 64 * 1024 {
                            let cut = b.len() - 32 * 1024;
                            b.drain(..cut);
                        }
                    }
                }
            });
        }
        let mut deadline = Instant::now() + self.setup.connect_wait;
        loop {
            if is_socket(&self.control_path) {
                // stderr keeps draining into errbuf for the master's life.
                if let Ok(mut b) = errbuf.lock() {
                    b.clear();
                }
                self.watch_stderr(errbuf);
                return Ok(child);
            }
            if let Ok(Some(_)) = child.try_wait() {
                // Give the reader the last bytes.
                std::thread::sleep(Duration::from_millis(30));
                let text = errbuf.lock().map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
                return Err(logic::error_from_stderr(&text, &t.label));
            }
            if self.shared.prompts_open(&t.id) {
                deadline = Instant::now() + self.setup.connect_wait;
            }
            if self.cancel.load(Ordering::SeqCst) || Instant::now() > deadline {
                let cancelled = self.cancel.load(Ordering::SeqCst);
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(&self.control_path);
                return Err(if cancelled {
                    SshError::new(ErrorKind::Cancelled, "Cancelled.")
                } else {
                    SshError::new(ErrorKind::Timeout, format!("Timed out connecting to {}.", t.label))
                });
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn watch_stderr(&self, buf: Arc<Mutex<Vec<u8>>>) {
        if let Ok(mut s) = self.master_err.lock() {
            *s = Some(buf);
        }
    }

    /// Waits for the master to end. If nobody closed it, the host is lost:
    /// say so at once and try one reconnect right away (the next command also
    /// reconnects; the full backoff loop comes with P3-M2).
    fn watch(self: Arc<Self>, mut child: Child, gen: u64) {
        let _ = child.wait();
        let lost = {
            let Ok(mut st) = self.st.lock() else { return };
            if st.gen != gen || st.conn != Conn::Up {
                false
            } else {
                st.conn = Conn::Idle;
                st.pid = None;
                let text = self
                    .master_err
                    .lock()
                    .ok()
                    .and_then(|b| b.as_ref().and_then(|b| b.lock().ok().map(|b| String::from_utf8_lossy(&b).into_owned())))
                    .unwrap_or_default();
                let tail = logic::stderr_tail(&text, 6);
                let mut e = SshError::new(ErrorKind::Lost, format!("The connection to {} was lost.", self.target.label));
                e.detail = Some(tail).filter(|t| !t.is_empty());
                st.last_error = Some(e.clone());
                true
            }
        };
        let _ = std::fs::remove_file(&self.control_path);
        if lost {
            if let Some(e) = self.last_error() {
                self.shared.emit(&self.target.id, HostEvent::Lost(e));
            }
            let _ = self.ensure();
        }
    }

    /// Ends the connection on purpose.
    fn close(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        let pid = {
            let Ok(mut st) = self.st.lock() else { return };
            st.conn = Conn::Closed;
            st.pid.take()
        };
        self.cv.notify_all();
        if pid.is_some() || is_socket(&self.control_path) {
            stop_master(&self.setup, &self.control_path, pid);
        }
        self.shared.emit(&self.target.id, HostEvent::Closed);
    }

    /// Runs `command` in a login shell on the host (`sh -lc`).
    pub fn exec_sh(self: &Arc<Self>, command: &str, o: &ExecOpts) -> Result<Output, SshError> {
        self.exec(&logic::sh_lc(command), o)
    }

    /// Runs a remote command line over the master, connecting first if needed;
    /// if the master turns out to be gone, connects again and retries once.
    pub fn exec(self: &Arc<Self>, remote_command: &str, o: &ExecOpts) -> Result<Output, SshError> {
        self.ensure()?;
        match self.run_once(remote_command, o) {
            Err(e) if e.kind == ErrorKind::Lost => {
                self.ensure()?;
                self.run_once(remote_command, o)
            }
            r => r,
        }
    }

    /// Writes `data` to `remote_path` (through a temp file and `mv`, so a
    /// broken upload never leaves half a file under the real name).
    pub fn upload(self: &Arc<Self>, data: Vec<u8>, remote_path: &str, timeout: Duration) -> Result<(), SshError> {
        let tmp = format!("{remote_path}.part-{}", std::process::id());
        let cmd =
            format!("cat > {q_tmp} && mv -f {q_tmp} {q_dst}", q_tmp = logic::shell_quote(&tmp), q_dst = logic::shell_quote(remote_path));
        let o = ExecOpts { timeout, max_bytes: 64 * 1024, stdin: Some(Arc::new(data)) };
        let out = self.exec_sh(&cmd, &o)?;
        if out.success() {
            Ok(())
        } else {
            Err(SshError::new(ErrorKind::Other, format!("Upload to {remote_path} failed: {}", logic::stderr_tail(&out.stderr_text(), 3))))
        }
    }

    /// P3-M2 (SSH-005): the master forwards the local Unix socket `local` to
    /// `remote` on the host (`ssh -O forward -L local:remote`). A forward of
    /// the same socket left from before is cancelled first; the forward ends
    /// with the master.
    pub fn forward(self: &Arc<Self>, local: &Path, remote: &str) -> Result<(), SshError> {
        self.ensure()?;
        self.cancel_forward(local, remote);
        let local_s = local.to_string_lossy();
        let b = self.setup.base(&self.control_path);
        let mut c = self.setup.command(&logic::forward_args(&self.target, &b, "forward", &local_s, remote));
        let out = run_capped(&mut c, None, Duration::from_secs(10), 64 * 1024)
            .map_err(|e| SshError::new(ErrorKind::Other, format!("Couldn't run ssh: {e}")))?;
        if out.success() && is_socket(local) {
            return Ok(());
        }
        let text = out.stderr_text();
        let mut e = logic::error_from_stderr(&text, &self.target.label);
        if e.kind == ErrorKind::Other {
            e = SshError::new(ErrorKind::NoStreamLocal, format!("Couldn't forward the engine's socket from {}.", self.target.label));
            e.detail = Some(logic::stderr_tail(&text, 6)).filter(|d| !d.is_empty());
        }
        Err(e)
    }

    /// Ends a forward made by [`Self::forward`] (no-op if there is none).
    pub fn cancel_forward(&self, local: &Path, remote: &str) {
        if is_socket(&self.control_path) {
            let b = self.setup.base(&self.control_path);
            let mut c = self.setup.command(&logic::forward_args(&self.target, &b, "cancel", &local.to_string_lossy(), remote));
            let _ = run_capped(&mut c, None, Duration::from_secs(5), 64 * 1024);
        }
        let _ = std::fs::remove_file(local);
    }

    /// The master's last stderr lines (why a forwarded connection was refused:
    /// "administratively prohibited: open failed" without streamlocal).
    pub fn master_stderr(&self) -> String {
        self.master_err
            .lock()
            .ok()
            .and_then(|b| b.as_ref().and_then(|b| b.lock().ok().map(|b| String::from_utf8_lossy(&b).into_owned())))
            .unwrap_or_default()
    }

    fn session(&self, open: bool) {
        let Ok(mut st) = self.st.lock() else { return };
        if open {
            while st.sessions >= MAX_SESSIONS {
                st = match self.cv.wait(st) {
                    Ok(s) => s,
                    Err(_) => return,
                };
            }
            st.sessions += 1;
        } else {
            st.sessions = st.sessions.saturating_sub(1);
            drop(st);
            self.cv.notify_all();
        }
    }

    fn run_once(&self, remote_command: &str, o: &ExecOpts) -> Result<Output, SshError> {
        self.session(true);
        let r = self.run_mux(remote_command, o);
        self.session(false);
        r
    }

    fn run_mux(&self, remote_command: &str, o: &ExecOpts) -> Result<Output, SshError> {
        let label = &self.target.label;
        let mut c = self.setup.command(&logic::exec_args(&self.target, &self.setup.base(&self.control_path), remote_command));
        let out = match run_capped(&mut c, o.stdin.clone(), o.timeout, o.max_bytes) {
            Ok(out) => out,
            Err(RunError::Spawn(e)) => return Err(SshError::new(ErrorKind::Other, format!("Couldn't run ssh: {e}"))),
            Err(RunError::Timeout) => {
                return Err(SshError::new(
                    ErrorKind::Timeout,
                    format!("A command on {label} took longer than {} s and was stopped.", o.timeout.as_secs_f32().round()),
                ))
            }
            Err(RunError::TooLarge) => {
                return Err(SshError::new(
                    ErrorKind::TooLarge,
                    format!("A command on {label} printed more than {} MB.", (o.max_bytes as f64 / 1048576.0 * 10.0).round() / 10.0),
                ))
            }
        };
        // 255 is ssh's own failure — unless the master is fine and it was the
        // command's exit code.
        if out.code == Some(255) && !self.master_alive() {
            self.mark_lost();
            let mut e = SshError::new(ErrorKind::Lost, format!("The connection to {label} was lost."));
            e.detail = Some(logic::stderr_tail(&out.stderr_text(), 4)).filter(|d| !d.is_empty());
            return Err(e);
        }
        Ok(out)
    }

    fn master_alive(&self) -> bool {
        let pid = self.st.lock().ok().and_then(|s| if s.conn == Conn::Up { s.pid } else { None });
        pid.is_some_and(|p| signal(p, 0)) && is_socket(&self.control_path)
    }

    /// A command found the master gone before its watcher did.
    fn mark_lost(&self) {
        let pid = {
            let Ok(mut st) = self.st.lock() else { return };
            if st.conn != Conn::Up {
                return;
            }
            st.conn = Conn::Idle;
            st.gen += 1;
            st.pid.take()
        };
        if let Some(p) = pid {
            signal(p, SIGTERM);
        }
        let _ = std::fs::remove_file(&self.control_path);
    }
}

enum RunError {
    Spawn(std::io::Error),
    Timeout,
    TooLarge,
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RunError::Spawn(e) => write!(f, "{e}"),
            RunError::Timeout => f.write_str("timed out"),
            RunError::TooLarge => f.write_str("output too large"),
        }
    }
}

/// Runs `c` with optional stdin, a timeout and a stdout cap; stdout / stderr
/// are collected as bytes (decoded by the caller once complete).
fn run_capped(c: &mut Command, stdin: Option<Arc<Vec<u8>>>, timeout: Duration, cap: usize) -> Result<Output, RunError> {
    c.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().map_err(RunError::Spawn)?;
    let over = Arc::new(AtomicBool::new(false));
    let reader = |pipe: Option<Box<dyn Read + Send>>, cap: usize, over: Option<Arc<AtomicBool>>| {
        std::thread::spawn(move || {
            let mut out = Vec::new();
            let Some(mut p) = pipe else { return out };
            let mut chunk = [0u8; 16 * 1024];
            loop {
                match p.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if out.len() + n > cap {
                            if let Some(o) = &over {
                                o.store(true, Ordering::SeqCst);
                                break;
                            }
                            // stderr: keep the head, drop the rest.
                            continue;
                        }
                        out.extend_from_slice(&chunk[..n]);
                    }
                }
            }
            out
        })
    };
    let so = reader(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>), cap, Some(over.clone()));
    let se = reader(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>), STDERR_CAP, None);
    if let (Some(data), Some(mut pipe)) = (stdin, child.stdin.take()) {
        std::thread::spawn(move || {
            let _ = pipe.write_all(&data);
        });
    }
    let start = Instant::now();
    let mut nap = Duration::from_millis(1);
    let status = loop {
        if over.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(RunError::TooLarge);
        }
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {}
            Err(e) => return Err(RunError::Spawn(e)),
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(RunError::Timeout);
        }
        std::thread::sleep(nap);
        nap = (nap * 2).min(Duration::from_millis(20));
    };
    let stdout = so.join().unwrap_or_default();
    let stderr = se.join().unwrap_or_default();
    if over.load(Ordering::SeqCst) {
        return Err(RunError::TooLarge);
    }
    Ok(Output { code: status.code(), stdout, stderr })
}
