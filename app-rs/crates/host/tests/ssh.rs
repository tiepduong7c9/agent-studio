//! P3-M1: `host::ssh` + askpass + the auth broker against a throw-away local
//! sshd (PLAN D28; tests/support/sshd.rs). Skips with a message when
//! /usr/sbin/sshd is missing. Never the real `~/.ssh`, agent or known_hosts.

#[path = "support/sshd.rs"]
mod sshd;

use host::askpass;
use host::secrets::{MemoryStore, SecretStore};
use host::ssh::{ExecOpts, HostEvent, Ssh, SshSetup};
use host::ssh_auth::{handler, Broker, UiAnswer, UiRequest};
use sshd::{start_or_skip, TestSshd, PASSPHRASE};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use studio_core::ssh::{ErrorKind, FormTarget, Prompt};

struct Rig {
    ssh: Arc<Ssh>,
    store: Arc<MemoryStore>,
    asked: Arc<Mutex<Vec<UiRequest>>>,
    answers: Arc<Mutex<VecDeque<UiAnswer>>>,
    events: Arc<Mutex<Vec<(String, HostEvent)>>>,
    broker: Arc<Broker>,
    _server: askpass::Server,
    // Last: the server goes after every connection to it.
    sshd: TestSshd,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.ssh.shutdown();
    }
}

fn rig(password_auth: bool) -> Option<Rig> {
    let sshd = start_or_skip(password_auth)?;
    let mut setup = SshSetup::new(sshd.control_dir());
    setup.config_file = Some(sshd.client_config());
    setup.env_remove = vec!["SSH_AUTH_SOCK".into()];
    setup.connect_wait = Duration::from_secs(20);
    let ssh = Arc::new(Ssh::new(setup.clone()));
    let asked = Arc::new(Mutex::new(Vec::new()));
    let answers = Arc::new(Mutex::new(VecDeque::new()));
    let (a, q) = (asked.clone(), answers.clone());
    let store = Arc::new(MemoryStore::default());
    let broker = Arc::new(Broker::new(
        Some(store.clone() as Arc<dyn SecretStore>),
        Arc::new(move |r: UiRequest| {
            a.lock().unwrap().push(r);
            q.lock().unwrap().pop_front().unwrap_or(UiAnswer::Cancel)
        }),
    ));
    let server = askpass::Server::start(&sshd.control_dir(), handler(ssh.clone(), broker.clone())).unwrap();
    setup.env = server.env(Path::new(env!("CARGO_BIN_EXE_ssh-askpass-helper")));
    ssh.set_setup(setup);
    let events = Arc::new(Mutex::new(Vec::new()));
    let (ev, b) = (events.clone(), broker.clone());
    // As the app does: an attempt's questions end with it.
    ssh.set_listener(Arc::new(move |id: &str, e: &HostEvent| {
        match e {
            HostEvent::Connected => {
                b.finish(id, true);
            }
            HostEvent::Lost(_) | HostEvent::Closed => {
                b.finish(id, false);
            }
            HostEvent::Connecting => {}
        }
        ev.lock().unwrap().push((id.to_string(), e.clone()))
    }));
    Some(Rig { ssh, store, asked, answers, events, broker, _server: server, sshd })
}

impl Rig {
    fn answer(&self, a: UiAnswer) {
        self.answers.lock().unwrap().push_back(a);
    }

    fn asked(&self) -> Vec<UiRequest> {
        self.asked.lock().unwrap().clone()
    }
}

#[test]
fn key_login_exec_and_non_ascii_split_across_reads() {
    let Some(r) = rig(false) else { return };
    r.sshd.trust();
    let t = r.sshd.target(Some("id_plain"));
    let h = r.ssh.connect(&t).unwrap();
    assert!(r.asked().is_empty(), "a trusted host and an unprotected key ask nothing");
    // A three-byte "ệ" and a two-byte "é" split across two writes (and reads).
    let cmd = r"printf 'Vi\341\273'; sleep 0.3; printf '\207t – ⌘ 🎉\n'; printf 'l\303' >&2; sleep 0.2; printf '\251i\n' >&2";
    let out = h.exec_sh(cmd, &ExecOpts::default()).unwrap();
    assert!(out.success(), "{out:?}");
    assert_eq!(out.stdout_text(), "Việt – ⌘ 🎉\n");
    assert_eq!(out.stderr_text(), "léi\n");
    // Non-ASCII paths, quoted.
    let dir = "Dự án 🎉 'x'";
    let q = studio_core::ssh::shell_quote(dir);
    let out = h.exec_sh(&format!("mkdir -p {q} && cd {q} && pwd"), &ExecOpts::default()).unwrap();
    assert_eq!(out.stdout_text().trim_end(), format!("{}/{dir}", r.sshd.dir.join("home").display()));
    // The first command after connect (home + system).
    let info =
        studio_core::ssh::parse_info(&h.exec_sh(studio_core::ssh::INFO_COMMAND, &ExecOpts::default()).unwrap().stdout_text()).unwrap();
    assert_eq!(info.home, r.sshd.dir.join("home").to_string_lossy());
    // Exit codes are the command's, 255 included (the master is fine).
    assert_eq!(h.exec_sh("exit 3", &ExecOpts::default()).unwrap().code, Some(3));
    assert_eq!(h.exec_sh("exit 255", &ExecOpts::default()).unwrap().code, Some(255));
    // Upload through cat > tmp && mv.
    let data = "Nội dung ⌘ – 🎉\n".repeat(1000).into_bytes();
    h.upload(data.clone(), "up.txt", Duration::from_secs(10)).unwrap();
    assert_eq!(h.exec_sh("cat up.txt", &ExecOpts::default()).unwrap().stdout, data);
    assert!(r.events.lock().unwrap().iter().any(|(_, e)| *e == HostEvent::Connected));
}

#[test]
fn new_host_key_is_asked_with_its_fingerprint() {
    let Some(r) = rig(false) else { return };
    // The startup clean-up of stale masters leaves the askpass socket alone.
    r.ssh.cleanup_stale();
    assert!(r.sshd.control_dir().join("askpass.sock").exists());
    let t = r.sshd.target(Some("id_plain"));
    // Refused: no connection, nothing written to known_hosts.
    r.answer(UiAnswer::Cancel);
    // A connect someone waits for (the dialog) may ask; P3-M2: others never do.
    r.broker.begin(&t.id, &t.label, None);
    let e = r.ssh.connect(&t).map(|_| ()).unwrap_err();
    assert_eq!(e.kind, ErrorKind::HostKeyRejected, "{e:?}");
    assert_eq!(r.sshd.known_hosts_text(), "");
    // Accepted: ssh writes it, and the next connect asks nothing.
    r.answer(UiAnswer::Yes);
    r.broker.begin(&t.id, &t.label, None);
    r.ssh.connect(&t).unwrap();
    let asked = r.asked();
    assert_eq!(asked.len(), 2);
    let Prompt::HostKey(hk) = &asked[1].prompt else { panic!("{:?}", asked[1].prompt) };
    assert_eq!(hk.fingerprint, r.sshd.fingerprint);
    assert_eq!(hk.host, r.sshd.known_name());
    assert_eq!(hk.key_type, "ED25519");
    assert!(r.sshd.known_hosts_text().starts_with(&r.sshd.known_name()));
    r.ssh.disconnect(&t.id);
    r.ssh.connect(&t).unwrap();
    assert_eq!(r.asked().len(), 2);
}

#[test]
fn changed_host_key_is_refused_without_asking() {
    let Some(r) = rig(false) else { return };
    r.sshd.trust_wrong_key();
    let e = r.ssh.connect(&r.sshd.target(Some("id_plain"))).map(|_| ()).unwrap_err();
    assert_eq!(e.kind, ErrorKind::HostKeyChanged, "{e:?}");
    assert!(e.message.contains("has changed"), "{}", e.message);
    assert!(r.asked().is_empty(), "never offered to accept a changed key");
    assert_eq!(r.ssh.masters_started(), 1);
}

#[test]
fn passphrase_key_through_askpass_then_remembered() {
    let Some(r) = rig(false) else { return };
    r.sshd.trust();
    let t = r.sshd.target(Some("id_pass"));
    // A wrong passphrase first: ssh asks again (retry).
    r.answer(UiAnswer::Text { value: "wrong".into(), remember: true });
    r.answer(UiAnswer::Text { value: PASSPHRASE.into(), remember: true });
    r.broker.begin(&t.id, &t.label, None);
    let h = r.ssh.connect(&t).unwrap();
    assert_eq!(r.broker.finish(&t.id, true), None);
    let asked = r.asked();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(matches!(&asked[0].prompt, Prompt::Passphrase { key } if key.ends_with("id_pass")), "{:?}", asked[0].prompt);
    assert!(!asked[0].retry && asked[1].retry && asked[0].can_remember);
    assert_eq!(h.exec_sh("echo ok", &ExecOpts::default()).unwrap().stdout_text(), "ok\n");
    let account = format!("passphrase {}", r.sshd.key("id_pass").display());
    assert_eq!(r.store.get(&account).as_deref(), Some(PASSPHRASE));
    // Reconnect: the remembered passphrase answers, nobody is asked.
    r.ssh.disconnect(&t.id);
    r.broker.begin(&t.id, &t.label, None);
    r.ssh.connect(&t).unwrap();
    r.broker.finish(&t.id, true);
    assert_eq!(r.asked().len(), 2);
}

#[test]
fn passphrase_key_loaded_in_an_agent_asks_nothing() {
    // Electron bug 6: with the key's path given *and* the key in the agent,
    // ssh2 failed on the encrypted file. OpenSSH uses the agent's copy.
    let Some(r) = rig(false) else { return };
    r.sshd.trust();
    let (mut agent, sock) = r.sshd.agent_with_pass_key();
    let mut s = (*r.ssh.setup()).clone();
    s.config_file = Some(r.sshd.client_config_with_agent(&sock));
    r.ssh.set_setup(s);
    let h = r.ssh.connect(&r.sshd.target(Some("id_pass"))).map(|h| h.exec_sh("echo agent", &ExecOpts::default()));
    let _ = agent.kill();
    let _ = agent.wait();
    assert_eq!(h.unwrap().unwrap().stdout_text(), "agent\n");
    assert!(r.asked().is_empty(), "no passphrase question: {:?}", r.asked());
}

#[test]
fn password_prompt_reaches_the_app() {
    // An unprivileged sshd can't check a real password, so the test only
    // checks the question arrives as a password prompt and that cancelling
    // ends the connect cleanly (no password is ever sent). The user checks a
    // real password host by hand (p3-m1-acceptance.md).
    let Some(r) = rig(true) else { return };
    r.sshd.trust();
    let t = r.sshd.target(Some("id_other"));
    r.broker.begin(&t.id, &t.label, None);
    let e = r.ssh.connect(&t).map(|_| ()).unwrap_err();
    r.broker.finish(&t.id, false);
    assert_eq!(e.kind, ErrorKind::AuthFailed, "{e:?}");
    let asked = r.asked();
    assert_eq!(asked.len(), 1, "Cancel ends the attempt's questions (ssh would ask 3 times)");
    assert_eq!(asked[0].prompt, Prompt::Password { who: format!("{}@127.0.0.1", r.sshd.user) });
    assert!(asked[0].can_remember);
    assert!(r.store.is_empty());
}

#[test]
fn a_dead_master_reconnects_within_seconds() {
    let Some(r) = rig(false) else { return };
    r.sshd.trust();
    let t = r.sshd.target(Some("id_plain"));
    let h = r.ssh.connect(&t).unwrap();
    let pid = h.master_pid().unwrap();
    assert!(std::process::Command::new("kill").args(["-9", &pid.to_string()]).status().unwrap().success());
    let t0 = Instant::now();
    let out = h.exec_sh("echo back", &ExecOpts::default()).unwrap();
    let took = t0.elapsed();
    assert_eq!(out.stdout_text(), "back\n");
    assert!(took < Duration::from_secs(5), "reconnect took {took:?}");
    assert_ne!(h.master_pid(), Some(pid));
    assert_eq!(r.ssh.masters_started(), 2);
    let ev = r.events.lock().unwrap().clone();
    assert!(ev.iter().any(|(_, e)| matches!(e, HostEvent::Lost(_))), "{ev:?}");
    assert_eq!(ev.last().map(|(_, e)| e.clone()), Some(HostEvent::Connected));
}

#[test]
fn command_timeout_and_output_cap() {
    let Some(r) = rig(false) else { return };
    r.sshd.trust();
    let h = r.ssh.connect(&r.sshd.target(Some("id_plain"))).unwrap();
    let t0 = Instant::now();
    let e = h.exec_sh("sleep 5", &ExecOpts::timeout(Duration::from_millis(500))).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Timeout);
    assert!(t0.elapsed() < Duration::from_secs(2), "{:?}", t0.elapsed());
    let o = ExecOpts { max_bytes: 1000, ..Default::default() };
    assert_eq!(h.exec_sh("head -c 200000 /dev/zero", &o).unwrap_err().kind, ErrorKind::TooLarge);
    // The connection is fine afterwards.
    assert_eq!(h.exec_sh("echo still", &ExecOpts::default()).unwrap().stdout_text(), "still\n");
    assert_eq!(r.ssh.masters_started(), 1);
}

#[test]
fn concurrent_connects_share_one_master() {
    let Some(r) = rig(false) else { return };
    r.sshd.trust();
    let t = r.sshd.target(Some("id_plain"));
    let hosts: Vec<_> = (0..4)
        .map(|_| {
            let (ssh, t) = (r.ssh.clone(), t.clone());
            std::thread::spawn(move || ssh.connect(&t).map(|h| h.master_pid()))
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|j| j.join().unwrap().unwrap())
        .collect();
    assert_eq!(r.ssh.masters_started(), 1);
    assert!(hosts.iter().all(|p| *p == hosts[0]));
    // More commands at once than sshd's MaxSessions: all succeed.
    let h = r.ssh.get(&t.id).unwrap();
    let outs: Vec<_> = (0..14)
        .map(|i| {
            let h = h.clone();
            std::thread::spawn(move || h.exec_sh(&format!("sleep 0.2; echo {i}"), &ExecOpts::default()).map(|o| o.stdout_text()))
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|j| j.join().unwrap().unwrap())
        .collect();
    assert_eq!(outs.len(), 14);
    assert!(outs.iter().enumerate().all(|(i, o)| *o == format!("{i}\n")));
}

#[test]
fn clean_errors() {
    let Some(r) = rig(false) else { return };
    r.sshd.trust();
    let missing = r.sshd.target(Some("missing_key"));
    let e = r.ssh.connect(&missing).map(|_| ()).unwrap_err();
    assert_eq!(e.message, format!("Cannot read private key: {}", r.sshd.key("missing_key").display()));
    assert_eq!(r.ssh.masters_started(), 0);
    // Nothing listens on this port.
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut t = r.sshd.target(Some("id_plain"));
    t.port = Some(port);
    t.id = format!("x:{port}");
    let e = r.ssh.connect(&t).map(|_| ()).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Unreachable, "{e:?}");
    // A second failure doesn't crash anything (Electron bug 7).
    assert_eq!(r.ssh.connect(&t).map(|_| ()).unwrap_err().kind, ErrorKind::Unreachable);
    // ssh -G resolves without connecting.
    let form = FormTarget { destination: "127.0.0.1".into(), user: Some("someone".into()), port: Some(2299), key_path: None };
    let res = r.ssh.resolve(&form).unwrap();
    assert_eq!((res.user.as_str(), res.hostname.as_str(), res.port), ("someone", "127.0.0.1", 2299));
}

#[test]
fn disconnect_ends_the_master() {
    let Some(r) = rig(false) else { return };
    r.sshd.trust();
    let t = r.sshd.target(Some("id_plain"));
    let h = r.ssh.connect(&t).unwrap();
    let pid = h.master_pid().unwrap();
    let sock = h.control_path().to_path_buf();
    assert!(sock.exists());
    r.ssh.disconnect(&t.id);
    let t0 = Instant::now();
    while std::process::Command::new("kill").args(["-0", &pid.to_string()]).status().unwrap().success() {
        assert!(t0.elapsed() < Duration::from_secs(3), "master still running");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!sock.exists());
    assert_eq!(h.exec_sh("true", &ExecOpts::default()).unwrap_err().kind, ErrorKind::NotConnected);
    assert!(r.events.lock().unwrap().iter().any(|(_, e)| *e == HostEvent::Closed));
}
