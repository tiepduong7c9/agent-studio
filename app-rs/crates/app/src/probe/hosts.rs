//! `AGENT_STUDIO_PROBE=hosts` (P3-M1, updated for P3-M2): SSH hosts in the window against two
//! throw-away local sshds (PLAN D28; crates/host/tests/support/sshd.rs) —
//! gear → Remote Hosts → Connect host…, the Connect dialog (fields, enablement,
//! Connecting…, inline errors), ssh's questions as app dialogs through the
//! app binary as askpass (the new host key with its fingerprint, a key
//! passphrase typed wrong then right and remembered, a password prompt
//! cancelled), the engine on the host (connected → the master killed →
//! connected again, Disconnect from Remote Hosts), a remote command's non-ASCII output,
//! a changed host key refused, the saved hosts file and the Electron import.
//! Never the real `~/.ssh`, agent, known_hosts or Keychain (the sandbox's own
//! config and a memory store). AGENT_STUDIO_PROBE_SHOTS=<dir> saves
//! screenshots (docs/p3-m1-*.png).

#[path = "../../../host/tests/support/sshd.rs"]
mod sshd;

use super::P;
use crate::hosts::{AskDialog, ConnectDialog};
use gpui::{px, App, AsyncApp, Entity};
use host::ssh::ExecOpts;
use sshd::{TestSshd, PASSPHRASE};
use std::time::Duration;
use studio_core::remote::RemoteState;
use studio_core::ssh::{ErrorKind, Prompt};

impl P {
    fn connect_dlg(&self, cx: &App) -> Option<Entity<ConnectDialog>> {
        self.ws.read(cx).hosts.connect.as_ref().map(|(d, _)| d.clone())
    }

    fn ask_dlg(&self, cx: &App) -> Option<Entity<AskDialog>> {
        self.ws.read(cx).hosts.ask.as_ref().map(|(d, _)| d.clone())
    }

    fn ask_prompt(&self, cx: &App) -> Option<Prompt> {
        self.ask_dlg(cx).map(|d| d.read(cx).req.prompt.clone())
    }

    fn dlg_error(&self, cx: &App) -> Option<(ErrorKind, String)> {
        self.connect_dlg(cx).and_then(|d| d.read(cx).error.clone()).map(|e| (e.kind, e.message))
    }

    fn fill(&self, cx: &mut AsyncApp, vals: &[(&str, String)]) {
        let vals: Vec<(String, String)> = vals.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        self.ws_do(cx, move |ws, window, cx| {
            if let Some((d, _)) = &ws.hosts.connect {
                d.update(cx, |d, cx| {
                    for (k, v) in &vals {
                        d.set(k, v, window, cx);
                    }
                });
            }
        });
    }

    fn host_state(&self, cx: &App, id: &str) -> Option<RemoteState> {
        self.ws.read(cx).hosts.remotes.get(id).map(|s| s.state)
    }

    /// SSH-001 / SSH-008: gear → Remote Hosts → Connect host… (P3-M2).
    async fn open_connect(&mut self, cx: &mut AsyncApp) {
        if !cx.update(|cx| self.ws.read(cx).hosts.dialog) {
            let clicked = self.click_hit(cx, "gear", false).await;
            self.check("gear clicked (real click)", clicked, "not painted");
            self.check("SSH-008 gear → Remote Hosts", self.choose_menu(cx, "Remote Hosts"), "no such item");
            self.until(cx, "SSH-008 the Remote Hosts dialog is open", |p, cx| p.ws.read(cx).hosts.dialog).await;
        }
        let clicked = self.click_hit(cx, "rh-connect", false).await;
        self.check("SSH-001 Remote Hosts → Connect host… (real click)", clicked, "not painted");
        self.until(cx, "SSH-001 the Connect dialog is open", |p, cx| p.connect_dlg(cx).is_some()).await;
    }

    /// The row of host `id` in the Remote Hosts dialog.
    pub(super) fn rh_row(&self, cx: &App, id: &str) -> Option<usize> {
        self.ws.read(cx).remote_rows().iter().position(|r| r.id == id)
    }
}

pub async fn steps(p: &mut P, cx: &mut AsyncApp) {
    p.until_long(cx, "demo seeded (M1 demo session open)", |p, cx| p.ws.read(cx).probe_thread().1 >= 8).await;
    if !sshd::available() {
        eprintln!("[probe] INFO skipped: {} not found", sshd::SSHD);
        return;
    }
    let s1 = TestSshd::start(false).expect("test sshd");
    let s2 = TestSshd::start(true).expect("test sshd with password auth");
    // The app's own askpass setup, with the test sshd's client config (its
    // known_hosts, no agent) instead of the sandbox's.
    let cfg = s1.client_config();
    p.ws_do(cx, move |ws, _, _| {
        let mut s = (*ws.hosts.ssh.setup()).clone();
        s.config_file = Some(cfg);
        ws.hosts.ssh.set_setup(s);
    });
    cx.update(|cx| {
        let _ = p.w.update(cx, |_, window, _| window.resize(gpui::size(px(1200.), px(860.))));
    });

    // ── SSH-001 the dialog ──────────────────────────────────────────────────
    p.open_connect(cx).await;
    p.expect(cx, "SSH-001 'Connect to SSH Remote', Connect disabled with an empty Host", |p, cx| {
        p.connect_dlg(cx).is_some_and(|d| !d.read(cx).can_connect(cx) && !d.read(cx).connecting)
    });
    let user = s1.user.clone();
    let id1 = studio_core::ssh::host_id(&user, "127.0.0.1", s1.port);
    p.fill(
        cx,
        &[
            ("host", "127.0.0.1".into()),
            ("port", s1.port.to_string()),
            ("user", user.clone()),
            ("key", s1.key("id_pass").to_string_lossy().into_owned()),
        ],
    );
    p.expect(cx, "SSH-001 Connect enabled once Host is filled", |p, cx| p.connect_dlg(cx).is_some_and(|d| d.read(cx).can_connect(cx)));
    p.shot(cx, "p3-m1-connect.png").await;
    let clicked = p.click_hit(cx, "ssh-connect", false).await;
    p.check("SSH-001 Connect clicked (real click)", clicked, "not painted");

    // ── D27 the new host key ────────────────────────────────────────────────
    p.until(cx, "D27 an unknown host key asks, with its fingerprint", |p, cx| matches!(p.ask_prompt(cx), Some(Prompt::HostKey(_)))).await;
    let fp = s1.fingerprint.clone();
    p.expect(cx, "D27 the dialog shows ED25519 + the server's SHA256 fingerprint", move |p, cx| {
        p.ask_dlg(cx).and_then(|d| d.read(cx).host_key.clone()).is_some_and(|h| h.fingerprint == format!("ED25519 {fp}"))
    });
    p.expect(cx, "SSH-001 'Connecting…' while ssh asks", |p, cx| p.connect_dlg(cx).is_some_and(|d| d.read(cx).connecting));
    p.expect(cx, "D27 known_hosts is untouched until the user confirms", |_, _| s1.known_hosts_text().is_empty());
    p.shot(cx, "p3-m1-host-key.png").await;
    p.click_hit(cx, "ask-submit", false).await;

    // ── SSH-002 the key passphrase (wrong, then right) ──────────────────────
    p.until(
        cx,
        "SSH-002 the key passphrase is asked (askpass → app dialog)",
        |p, cx| matches!(p.ask_prompt(cx), Some(Prompt::Passphrase { key }) if key.ends_with("id_pass")),
    )
    .await;
    p.expect(cx, "D27 known_hosts has the host after 'Trust and connect'", |_, _| s1.known_hosts_text().starts_with(&s1.known_name()));
    p.type_text(cx, "sai");
    p.wait(cx, 100).await;
    p.click_hit(cx, "ask-submit", false).await;
    p.until(cx, "SSH-002 a wrong passphrase asks again ('didn't work')", |p, cx| {
        p.ask_dlg(cx).is_some_and(|d| d.read(cx).req.retry && d.read(cx).view.retry.is_some())
    })
    .await;
    p.type_text(cx, PASSPHRASE);
    p.wait(cx, 100).await;
    p.expect(cx, "SSH-002 non-ASCII passphrase typed into the masked field", |p, cx| {
        p.ask_dlg(cx).and_then(|d| d.read(cx).input.clone()).is_some_and(|i| i.read(cx).value() == PASSPHRASE)
    });
    p.expect(cx, "D27 'Remember in Keychain' offered and on", |p, cx| {
        p.ask_dlg(cx).is_some_and(|d| d.read(cx).view.remember && d.read(cx).remember)
    });
    p.shot(cx, "p3-m1-passphrase.png").await;
    p.click_hit(cx, "ask-submit", false).await;

    // ── connected: dialog closed, status, saved, the first command ──────────
    let id = id1.clone();
    p.until(cx, "SSH-001 connected: the dialog closes", move |p, cx| {
        p.connect_dlg(cx).is_none() && p.host_state(cx, &id) == Some(RemoteState::Connected)
    })
    .await;
    let id = id1.clone();
    let home = cx.update(|cx| p.ws.read(cx).hosts.remote.sandbox_home(&id1)).map(|h| h.to_string_lossy().into_owned()).unwrap_or_default();
    p.until(cx, "P3-M2 the host's $HOME (the sandbox's temp remote home) and uname are shown", move |p, cx| {
        p.ws.read(cx).hosts.remotes.get(&id).and_then(|s| s.info.clone()).is_some_and(|i| i.home == home && !i.system.is_empty())
    })
    .await;
    p.expect(cx, "SSH-001 toast 'Connected to …'", |p, cx| {
        p.ws.read(cx).chrome.toasts.iter().any(|t| t.text.starts_with("Connected to"))
    });
    p.expect(cx, "SSH-008 the status bar's hosts item is painted", |p, cx| p.ws.read(cx).roster.hits.borrow().contains_key("hosts-item"));
    let data = cx.update(|cx| p.ws.read(cx).import.data_dir.clone()).unwrap_or_default();
    let hosts_file = data.join(crate::hosts::HOSTS_FILE);
    let port = s1.port;
    p.expect(cx, "SSH-006 remote-hosts.json has the host with its port, no password", move |_, _| {
        let t = std::fs::read_to_string(&hosts_file).unwrap_or_default();
        let h = studio_core::ssh::parse_saved_hosts(&t);
        h.iter().any(|h| h.port == Some(port) && h.host == "127.0.0.1") && !t.contains("password") && !t.contains(PASSPHRASE)
    });
    let acct = format!("passphrase {}", s1.key("id_pass").display());
    p.expect(cx, "D27 the passphrase was remembered (sandbox: memory store, not the Keychain)", move |p, cx| {
        p.ws.read(cx).hosts.broker.store().and_then(|s| s.get(&acct)).as_deref() == Some(PASSPHRASE)
    });
    p.shot(cx, "p3-m1-status.png").await;

    // A remote command, read back whole (non-ASCII split across writes).
    let h = cx.update(|cx| p.ws.read(cx).hosts.ssh.get(&id1));
    let out = match h.clone() {
        Some(h) => {
            cx.background_executor()
                .spawn(async move { h.exec_sh(r"printf 'Vi\341\273'; sleep 0.2; printf '\207t ⌘ – 🎉'", &ExecOpts::default()).ok() })
                .await
        }
        None => None,
    };
    p.check(
        "SSH-003 a command over the shared connection, UTF-8 whole",
        out.as_ref().is_some_and(|o| o.stdout_text() == "Việt ⌘ – 🎉"),
        &format!("{out:?}"),
    );

    // ── the master dies: lost, then connected again without asking ──────────
    let pid = h.as_ref().and_then(|h| h.master_pid());
    let gen = cx.update(|cx| p.ws.read(cx).hosts.remotes.get(&id1).map_or(0, |r| r.gen));
    if let Some(pid) = pid {
        let _ = std::process::Command::new("kill").args(["-9", &pid.to_string()]).status();
    }
    let t0 = std::time::Instant::now();
    let id = id1.clone();
    p.until(cx, "SSH-003/007 after the master is killed the host's engine is connected again (new master, new client)", move |p, cx| {
        let ws = p.ws.read(cx);
        ws.hosts.remotes.get(&id).is_some_and(|r| r.state == RemoteState::Connected && r.gen > gen)
            && ws.hosts.ssh.get(&id).and_then(|h| h.master_pid()) != pid
    })
    .await;
    let took = t0.elapsed();
    p.check("SSH-007 reconnect took under 5 s", took < Duration::from_secs(5), &format!("{took:?}"));
    p.expect(cx, "D27 the remembered passphrase answered (no dialog)", |p, cx| p.ask_dlg(cx).is_none());

    // ── SSH-009 Disconnect from Remote Hosts ────────────────────────────────
    let id = id1.clone();
    p.until(cx, "SSH-008 the host's row in Remote Hosts", move |p, cx| p.ws.read(cx).hosts.dialog && p.rh_row(cx, &id).is_some()).await;
    let row = cx.update(|cx| p.rh_row(cx, &id1)).unwrap_or(0);
    let clicked = p.click_hit(cx, &format!("rh-disconnect-{row}"), false).await;
    p.check("SSH-009 Disconnect (real click)", clicked, "not painted");
    let id = id1.clone();
    p.until(cx, "SSH-009 disconnected: the host stays listed, off", move |p, cx| p.host_state(cx, &id) == Some(RemoteState::Off)).await;
    let id = id1.clone();
    p.until(cx, "SSH-009 …and its SSH master ends", move |p, cx| p.ws.read(cx).hosts.ssh.get(&id).is_none()).await;

    // ── SSH-002 a password prompt (cancelled) and inline errors ─────────────
    p.open_connect(cx).await;
    p.fill(
        cx,
        &[
            ("host", "127.0.0.1".into()),
            ("port", s2.port.to_string()),
            ("user", user.clone()),
            ("key", s2.key("id_other").to_string_lossy().into_owned()),
        ],
    );
    p.click_hit(cx, "ssh-connect", false).await;
    p.until(cx, "D27 second host: its own new host key asks", |p, cx| matches!(p.ask_prompt(cx), Some(Prompt::HostKey(_)))).await;
    p.click_hit(cx, "ask-submit", false).await;
    let who = format!("{user}@127.0.0.1");
    p.until(cx, "SSH-002 a password prompt becomes 'Password for user@host'", move |p, cx| {
        p.ask_dlg(cx).is_some_and(|d| {
            d.read(cx).req.prompt == Prompt::Password { who: who.clone() } && d.read(cx).view.title == format!("Password for {who}")
        })
    })
    .await;
    p.expect(cx, "D27 Remember in Keychain offered for a password", |p, cx| p.ask_dlg(cx).is_some_and(|d| d.read(cx).view.remember));
    p.shot(cx, "p3-m1-password.png").await;
    // No password is ever sent to the test sshd: Cancel.
    p.click_hit(cx, "ask-cancel", false).await;
    p.until(cx, "SSH-001 a refused login shows inline, the dialog stays", |p, cx| {
        p.dlg_error(cx).is_some_and(|(k, m)| k == ErrorKind::AuthFailed && m.starts_with("Authentication failed"))
            && p.connect_dlg(cx).is_some_and(|d| !d.read(cx).connecting)
    })
    .await;
    p.shot(cx, "p3-m1-error.png").await;

    // A port nothing listens on.
    let free = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map(|a| a.port()).unwrap_or(1);
    p.fill(cx, &[("port", free.to_string())]);
    p.click_hit(cx, "ssh-connect", false).await;
    p.until(cx, "SSH-001 a host that refuses shows 'refused the connection'", |p, cx| {
        p.dlg_error(cx).is_some_and(|(k, m)| k == ErrorKind::Unreachable && m.contains("refused the connection"))
    })
    .await;
    // A missing key (SSH-002).
    p.fill(cx, &[("port", s1.port.to_string()), ("key", s1.key("missing_key").to_string_lossy().into_owned())]);
    p.click_hit(cx, "ssh-connect", false).await;
    let want = format!("Cannot read private key: {}", s1.key("missing_key").display());
    p.until(cx, "SSH-002 'Cannot read private key: <path>'", move |p, cx| p.dlg_error(cx).is_some_and(|(_, m)| m == want)).await;
    // D27: a changed host key is refused, never asked.
    s1.trust_wrong_key();
    p.fill(cx, &[("key", s1.key("id_plain").to_string_lossy().into_owned())]);
    p.click_hit(cx, "ssh-connect", false).await;
    p.until(cx, "D27 a changed host key is refused with OpenSSH's reason", |p, cx| {
        p.dlg_error(cx).is_some_and(|(k, m)| k == ErrorKind::HostKeyChanged && m.contains("has changed"))
    })
    .await;
    p.expect(cx, "D27 …without offering to accept it", |p, cx| p.ask_dlg(cx).is_none());
    p.shot(cx, "p3-m1-changed-key.png").await;
    // Escape closes it.
    p.key(cx, "escape");
    p.until(cx, "SSH-001 Escape closes the dialog", |p, cx| p.connect_dlg(cx).is_none()).await;

    // ── SSH-006 / D27 the Electron import (read-only) ───────────────────────
    let electron = cx.update(|cx| p.ws.read(cx).import.electron.clone());
    if let Some(dir) = electron {
        let _ = std::fs::create_dir_all(&dir);
        let src = r#"[{"host":"vm.example","port":22,"username":"tiep","privateKeyPath":"~/.ssh/id_ed25519","passwordEnc":"djEw"},{"host":"máy-chủ.local","port":2222,"username":"người"}]"#;
        let file = dir.join(crate::hosts::HOSTS_FILE);
        let _ = std::fs::write(&file, src);
        p.ws_do(cx, |ws, _, cx| ws.hosts_import(true, cx));
        p.expect(cx, "D27 Re-import adds Electron's hosts (port kept, no password)", |p, cx| {
            let s = &p.ws.read(cx).hosts.saved;
            s.iter().any(|h| h.id() == "tiep@vm.example") && s.iter().any(|h| h.id() == "người@máy-chủ.local:2222")
        });
        p.expect(cx, "D27 Electron's file is left as it was", move |_, _| std::fs::read_to_string(&file).ok().as_deref() == Some(src));
        p.ws_do(cx, |ws, _, cx| ws.hosts_import(true, cx));
        p.expect(cx, "D27 a second import adds nothing", |p, cx| p.ws.read(cx).hosts.saved.len() == 3);
        p.open_connect(cx).await;
        p.expect(cx, "SSH-006 the dialog lists the saved hosts", |p, cx| p.connect_dlg(cx).is_some_and(|d| d.read(cx).saved.len() == 3));
        p.click_hit(cx, "saved-host-1", false).await;
        p.expect(cx, "SSH-006 picking a saved host fills the fields", |p, cx| {
            p.connect_dlg(cx).is_some_and(|d| {
                let t = |f: &Entity<gpui_component::input::InputState>| ConnectDialog::text(f, cx);
                let d = d.read(cx);
                t(&d.host) == "vm.example" && t(&d.user) == "tiep" && t(&d.port).is_empty() && t(&d.key) == "~/.ssh/id_ed25519"
            })
        });
        p.shot(cx, "p3-m1-saved.png").await;
        p.key(cx, "escape");
    }
    p.ws_do(cx, |ws, _, _| ws.hosts_shutdown());
    drop(s1);
    drop(s2);
}
