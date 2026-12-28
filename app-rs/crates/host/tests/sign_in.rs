//! ACCT-003 end to end below the UI: a sandboxed engine's account, its login
//! command run in a real PTY shell (`host::pty`) and drawn by the sign-in
//! pane's screen model, the code typed as the dialog's field sends it. The
//! login is the sandbox's FAKE `claude` (tests/engine/fake-claude.sh) — never
//! the real CLI. Needs engine/dist.

use engine_client::sandbox::Sandbox;
use host::pty::{shell_of, Pty, PtySpec};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use studio_core::accounts::login_code_input;
use studio_core::terminal::Screen;

fn until(what: &str, secs: u64, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while !f() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

struct Term {
    pty: Pty,
    screen: Arc<Mutex<Screen>>,
    exit: Arc<Mutex<Option<Option<u32>>>>,
}

fn login_terminal(sb: &Sandbox, cwd: &str, command: &str) -> Term {
    let screen = Arc::new(Mutex::new(Screen::new(80, 16)));
    let exit = Arc::new(Mutex::new(None));
    let (s, e) = (screen.clone(), exit.clone());
    let spec = PtySpec {
        program: shell_of(Some(&sb.env)),
        args: vec![],
        cwd: cwd.into(),
        env: Some(sb.env.clone()),
        cols: 80,
        rows: 16,
    };
    assert_eq!(spec.program, "/bin/sh", "the sandbox's shell");
    let pty = Pty::spawn(&spec, move |b| s.lock().unwrap().feed(&b), move |code| *e.lock().unwrap() = Some(code)).expect("pty");
    // As Electron's LoginDialog: the command typed into the shell, then Enter.
    pty.write(format!("{command}\r").as_bytes()).unwrap();
    Term { pty, screen, exit }
}

impl Term {
    fn text(&self) -> String {
        self.screen.lock().unwrap().text()
    }
}

#[test]
fn sign_in_with_the_fake_login() {
    let mut sb = Sandbox::new().expect("sandbox");
    let c = sb.connect("rust-sign-in").expect("connect");
    let acct = c.create_account("Công việc – ⌘ 🚀").unwrap();
    assert!(!acct.logged_in);
    let cmd = c.account_login_command(&acct.id).unwrap();
    assert!(cmd.starts_with(&format!("CLAUDE_CONFIG_DIR='{}' ", acct.config_dir)), "{cmd}");
    assert!(cmd.ends_with("'claude' auth login --claudeai"), "the sandbox engine has no bundled CLI: {cmd}");

    // A wrong code first: the login says so and ends.
    let t = login_terminal(&sb, &acct.config_dir, &cmd);
    until("the login asks for the code", 15, || t.text().contains("Paste code here if prompted >"));
    let links = t.screen.lock().unwrap().links();
    assert!(links.iter().any(|l| l.starts_with("https://claude.ai/oauth/authorize?")), "{links:?}");
    t.pty.write(login_code_input(" no-hash \n").unwrap().as_bytes()).unwrap();
    until("the wrong code is refused", 15, || t.text().contains("OAuth error: Invalid code"));
    assert!(!t.text().contains("no-hash"), "the CLI reads the code with echo off: {}", t.text());
    t.pty.kill();
    drop(t);

    // "Start again": a fresh terminal, the whole code (pasted with junk).
    let t = login_terminal(&sb, &acct.config_dir, &cmd);
    until("the login asks again", 15, || t.text().contains("Paste code here if prompted >"));
    t.pty.write(login_code_input("\u{1b}[200~ abc123\n#state-xyz \u{1b}[201~").unwrap().as_bytes()).unwrap();
    until("signed in", 15, || t.text().contains("Login successful."));
    assert!(t.text().contains("Logged in as nguyễn.thảo.sandbox@ví-dụ.example"), "{}", t.text());
    assert!(!t.text().contains("abc123"), "{}", t.text());
    // The shell is still there after the login (as in Electron); Done kills it.
    assert!(t.exit.lock().unwrap().is_none());
    t.pty.kill();
    until("the shell ended", 10, || t.exit.lock().unwrap().is_some());

    // ACCT-001 after Done: the account shows its email.
    let listed = c.list_accounts().unwrap().into_iter().find(|a| a.id == acct.id).unwrap();
    assert!(listed.logged_in);
    assert_eq!(listed.email.as_deref(), Some("nguyễn.thảo.sandbox@ví-dụ.example"));

    // ACCT-004: getUsage for the account — the account from `claude auth
    // status` (fake), no numbers (the sandbox has no network).
    let u = c.get_usage(Some(&acct.id)).unwrap();
    let a = u.account.expect("account");
    assert_eq!(a.email.as_deref(), Some("nguyễn.thảo.sandbox@ví-dụ.example"));
    assert_eq!(a.subscription_type.as_deref(), Some("max"));
    assert!(u.usage.is_none());
    drop(c);
    sb.stop_daemon();
}
