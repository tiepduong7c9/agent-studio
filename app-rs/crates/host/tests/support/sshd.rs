//! A throw-away local sshd for SSH tests (PLAN D28). Also compiled into the
//! app's `hosts` probe (`#[path]` in crates/app/src/main.rs).
//!
//! `/usr/sbin/sshd -D -f <temp config>` runs unprivileged on 127.0.0.1 and a
//! free port, with a temp host key and `authorized_keys`, `UsePAM no`,
//! `StrictModes no`, `PerSourcePenalties no` (OpenSSH ≥ 9.8 would penalise
//! the tests' quick reconnects) and a `ForceCommand` wrapper that sets HOME to
//! a temp folder. The client side gets a temp `-F` config (no agent, a temp
//! known_hosts, no global known_hosts) and temp keys. Nothing touches the real
//! `~/.ssh`, ssh-agent or known_hosts. An unprivileged sshd only lets in the
//! user it runs as, so the tests log in as that user.

#![allow(dead_code)]

use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

pub const SSHD: &str = "/usr/sbin/sshd";
/// The passphrase of the `pass` key (non-ASCII on purpose).
pub const PASSPHRASE: &str = "bí mật ⌘ – 🔑";

static N: AtomicUsize = AtomicUsize::new(0);

pub fn available() -> bool {
    Path::new(SSHD).is_file() && Path::new("/usr/bin/ssh-keygen").is_file() && Path::new("/usr/bin/ssh").is_file()
}

/// Prints why and returns None when there is no sshd (Linux CI without
/// `openssh-server`).
pub fn start_or_skip(password_auth: bool) -> Option<TestSshd> {
    if !available() {
        eprintln!("skipped: {SSHD} not found (install openssh-server)");
        return None;
    }
    Some(TestSshd::start(password_auth).expect("start the test sshd"))
}

pub struct TestSshd {
    /// Short (socket paths): /tmp/as-sshd-<pid>-<n>.
    pub dir: PathBuf,
    pub port: u16,
    pub user: String,
    /// "SHA256:…" of the host key.
    pub fingerprint: String,
    child: Child,
}

fn keygen(path: &Path, passphrase: &str) {
    let ok = Command::new("/usr/bin/ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", passphrase, "-C", "agent-studio-test", "-f"])
        .arg(path)
        .stdin(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    assert!(ok, "ssh-keygen {}", path.display());
}

fn whoami() -> String {
    std::env::var("USER").ok().filter(|u| !u.is_empty()).unwrap_or_else(|| {
        let out = Command::new("id").arg("-un").output().expect("id -un");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    })
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map(|a| a.port()).expect("a free port")
}

impl TestSshd {
    pub fn start(password_auth: bool) -> std::io::Result<TestSshd> {
        let dir = PathBuf::from(format!("/tmp/as-sshd-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("home"))?;
        std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
        keygen(&dir.join("host_key"), "");
        keygen(&dir.join("id_plain"), "");
        keygen(&dir.join("id_pass"), PASSPHRASE);
        keygen(&dir.join("id_other"), "");
        let auth = format!("{}{}", std::fs::read_to_string(dir.join("id_plain.pub"))?, std::fs::read_to_string(dir.join("id_pass.pub"))?);
        std::fs::write(dir.join("authorized_keys"), auth)?;
        let wrap = dir.join("wrap.sh");
        std::fs::write(
            &wrap,
            format!(
                "#!/bin/sh\nexport HOME='{home}'\ncd \"$HOME\" || exit 1\nif [ -n \"$SSH_ORIGINAL_COMMAND\" ]; then exec /bin/sh -c \"$SSH_ORIGINAL_COMMAND\"; else exec /bin/sh; fi\n",
                home = dir.join("home").display()
            ),
        )?;
        std::fs::set_permissions(&wrap, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
        let fp_out = Command::new("/usr/bin/ssh-keygen").arg("-lf").arg(dir.join("host_key.pub")).output()?;
        let fingerprint = String::from_utf8_lossy(&fp_out.stdout).split_whitespace().nth(1).unwrap_or_default().to_string();
        let user = whoami();
        let mut last_err = None;
        for _ in 0..5 {
            let port = free_port();
            let cfg = dir.join("sshd_config");
            std::fs::write(
                &cfg,
                format!(
                    "Port {port}\nListenAddress 127.0.0.1\nHostKey {d}/host_key\nAuthorizedKeysFile {d}/authorized_keys\nPidFile {d}/sshd.pid\nUsePAM no\nStrictModes no\nPasswordAuthentication {pw}\nKbdInteractiveAuthentication no\nPerSourcePenalties no\nMaxStartups 100\nForceCommand {d}/wrap.sh\nAllowStreamLocalForwarding yes\nAllowTcpForwarding yes\n",
                    d = dir.display(),
                    pw = if password_auth { "yes" } else { "no" }
                ),
            )?;
            let log = std::fs::File::create(dir.join("sshd.log"))?;
            let mut child = Command::new(SSHD)
                .arg("-D")
                .arg("-e")
                .arg("-f")
                .arg(&cfg)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(log)
                .spawn()?;
            let t0 = Instant::now();
            loop {
                if TcpStream::connect(("127.0.0.1", port)).is_ok() {
                    let s = TestSshd { dir: dir.clone(), port, user: user.clone(), fingerprint: fingerprint.clone(), child };
                    s.write_client_config()?;
                    return Ok(s);
                }
                if let Ok(Some(st)) = child.try_wait() {
                    last_err = Some(format!("sshd exited ({st}): {}", std::fs::read_to_string(dir.join("sshd.log")).unwrap_or_default()));
                    break;
                }
                if t0.elapsed() > Duration::from_secs(5) {
                    let _ = child.kill();
                    let _ = child.wait();
                    last_err = Some("sshd didn't listen within 5 s".into());
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        Err(std::io::Error::other(last_err.unwrap_or_default()))
    }

    fn write_client_config(&self) -> std::io::Result<()> {
        let mut f = std::fs::File::create(self.client_config())?;
        write!(
            f,
            "Host *\n  IdentityAgent none\n  IdentitiesOnly yes\n  UserKnownHostsFile {kh}\n  GlobalKnownHostsFile /dev/null\n  UpdateHostKeys no\n",
            kh = self.known_hosts().display()
        )
    }

    /// The client's `-F` file.
    pub fn client_config(&self) -> PathBuf {
        self.dir.join("ssh_config")
    }

    /// A `-F` file like [`Self::client_config`] but using the agent at `sock`
    /// (a throw-away one, never the user's).
    pub fn client_config_with_agent(&self, sock: &Path) -> PathBuf {
        let p = self.dir.join("ssh_config_agent");
        let text = std::fs::read_to_string(self.client_config())
            .unwrap_or_default()
            .replace("IdentityAgent none", &format!("IdentityAgent \"{}\"", sock.display()));
        std::fs::write(&p, text).expect("agent ssh config");
        p
    }

    /// Starts a throw-away `ssh-agent` on a socket in the temp dir and loads
    /// the passphrase-protected key into it (its passphrase given by a tiny
    /// askpass script). The agent ends when the returned child is killed.
    pub fn agent_with_pass_key(&self) -> (Child, PathBuf) {
        let sock = self.dir.join("agent.sock");
        let child = Command::new("/usr/bin/ssh-agent")
            .arg("-D")
            .arg("-a")
            .arg(&sock)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("ssh-agent");
        let t0 = Instant::now();
        while !sock.exists() {
            assert!(t0.elapsed() < Duration::from_secs(5), "ssh-agent didn't start");
            std::thread::sleep(Duration::from_millis(20));
        }
        let ask = self.dir.join("pass.sh");
        std::fs::write(&ask, format!("#!/bin/sh\nprintf '%s\\n' '{PASSPHRASE}'\n")).unwrap();
        std::fs::set_permissions(&ask, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
        let ok = Command::new("/usr/bin/ssh-add")
            .arg(self.key("id_pass"))
            .env("SSH_AUTH_SOCK", &sock)
            .env("SSH_ASKPASS", &ask)
            .env("SSH_ASKPASS_REQUIRE", "force")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        assert!(ok, "ssh-add of the passphrase key");
        (child, sock)
    }

    pub fn known_hosts(&self) -> PathBuf {
        self.dir.join("known_hosts")
    }

    /// The masters' sockets (a space in the name, like "Application Support").
    pub fn control_dir(&self) -> PathBuf {
        self.dir.join("c d")
    }

    pub fn key(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// How known_hosts names this server.
    pub fn known_name(&self) -> String {
        format!("[127.0.0.1]:{}", self.port)
    }

    /// Writes the server's real key to known_hosts.
    pub fn trust(&self) {
        let pubkey = std::fs::read_to_string(self.dir.join("host_key.pub")).unwrap();
        let mut it = pubkey.split_whitespace();
        let (ty, k) = (it.next().unwrap(), it.next().unwrap());
        std::fs::write(self.known_hosts(), format!("{} {ty} {k}\n", self.known_name())).unwrap();
    }

    /// Writes another key for this server to known_hosts (a "changed" key).
    pub fn trust_wrong_key(&self) {
        let other = std::fs::read_to_string(self.dir.join("id_other.pub")).unwrap();
        let mut it = other.split_whitespace();
        let (ty, k) = (it.next().unwrap(), it.next().unwrap());
        std::fs::write(self.known_hosts(), format!("{} {ty} {k}\n", self.known_name())).unwrap();
    }

    pub fn known_hosts_text(&self) -> String {
        std::fs::read_to_string(self.known_hosts()).unwrap_or_default()
    }

    /// The `Target` for this server with `key` (a file in the temp dir).
    pub fn target(&self, key: Option<&str>) -> studio_core::ssh::Target {
        studio_core::ssh::Target {
            id: studio_core::ssh::host_id(&self.user, "127.0.0.1", self.port),
            label: format!("test sshd :{}", self.port),
            destination: "127.0.0.1".into(),
            user: Some(self.user.clone()),
            port: Some(self.port),
            identity: key.map(|k| self.key(k).to_string_lossy().into_owned()),
        }
    }

    /// P3-M2: the server stops listening (a host gone from the network); its
    /// keys and files stay, so a reconnect fails as unreachable, not as a
    /// missing key. Connections already open stay up until their client ends.
    pub fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    pub fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("sshd.log")).unwrap_or_default()
    }
}

impl Drop for TestSshd {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
