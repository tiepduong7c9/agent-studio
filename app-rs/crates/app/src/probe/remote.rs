//! `AGENT_STUDIO_PROBE=remote` (P3-M2): the engine on SSH hosts in the window,
//! against two throw-away local sshds (PLAN D28) — gear → Remote Hosts (the
//! empty state), Connect host…, the provisioning status ("Installing Agent
//! Studio on …") while the sandbox's engine is installed, connected; a session
//! on the host in the roster with its host, opened and prompted (non-ASCII both
//! ways); the remote daemon killed → reconnecting → connected again with the
//! open chat resynced (no duplicate prompt); a second host beside it and the
//! local engine; a host whose sshd went away → reconnecting, its banner, then
//! Disconnect / Edit / Forget; saved hosts reconnecting "on launch"
//! (`remote_launch`, quietly). AGENT_STUDIO_PROBE_SHOTS=<dir> saves
//! screenshots (docs/p3-m2-*.png).
//!
//! SAFETY: the test sshd runs as this user, so the "remote" home would be the
//! real one. The app's `--sandbox` mode gives every host a temp remote home
//! inside the sandbox (`RemoteCfg::setup_for`: HOME / XDG_RUNTIME_DIR /
//! TMPDIR set for every remote command, and the connect stops if `$HOME`
//! isn't that folder); this probe also checks the host's `$HOME` before the
//! first engine start. The sandbox stops the remote daemons by pid (command
//! lines inside its folder) when it is dropped.

#[path = "../../../host/tests/support/sshd.rs"]
mod sshd;

use super::P;
use crate::hosts::ConnectDialog;
use gpui::{px, App, AsyncApp, Entity};
use sshd::TestSshd;
use std::time::Duration;
use studio_core::remote::RemoteState;
use studio_core::thread::ThreadItem;

impl P {
    fn rstate(&self, cx: &App, id: &str) -> Option<RemoteState> {
        self.ws.read(cx).hosts.remotes.get(id).map(|r| r.state)
    }

    fn cdlg(&self, cx: &App) -> Option<Entity<ConnectDialog>> {
        self.ws.read(cx).hosts.connect.as_ref().map(|(d, _)| d.clone())
    }

    fn fill_connect(&self, cx: &mut AsyncApp, s: &TestSshd) {
        let vals = [
            ("host", "127.0.0.1".to_string()),
            ("port", s.port.to_string()),
            ("user", s.user.clone()),
            ("key", s.key("id_plain").to_string_lossy().into_owned()),
        ];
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

    async fn connect_via_dialog(&mut self, cx: &mut AsyncApp, s: &TestSshd, what: &str) {
        if !cx.update(|cx| self.ws.read(cx).hosts.dialog) {
            self.ws_do(cx, |ws, _, cx| ws.open_remote_hosts(cx));
            self.wait(cx, 150).await;
        }
        let clicked = self.click_hit(cx, "rh-connect", false).await;
        self.check(&format!("SSH-001 {what}: Remote Hosts → Connect host… (real click)"), clicked, "not painted");
        self.until(cx, "SSH-001 the Connect dialog is open", |p, cx| p.cdlg(cx).is_some()).await;
        self.fill_connect(cx, s);
        self.wait(cx, 100).await;
        let clicked = self.click_hit(cx, "ssh-connect", false).await;
        self.check(&format!("SSH-001 {what}: Connect (real click)"), clicked, "not painted");
    }

    /// Polls fast (50 ms) for up to `secs`, recording whether `seen` ever held.
    async fn watch_until(
        &mut self,
        cx: &mut AsyncApp,
        secs: u64,
        seen: impl Fn(&P, &App) -> bool,
        done: impl Fn(&P, &App) -> bool,
    ) -> (bool, bool) {
        let mut saw = false;
        for _ in 0..secs * 20 {
            let (s, d) = cx.update(|cx| (seen(self, cx), done(self, cx)));
            saw |= s;
            if d {
                return (saw, true);
            }
            self.wait(cx, 50).await;
        }
        (saw, false)
    }
}

/// known_hosts lines for `s` (the app uses one client config for both servers).
fn known_line(s: &TestSshd) -> String {
    let pubkey = std::fs::read_to_string(s.dir.join("host_key.pub")).unwrap_or_default();
    let mut it = pubkey.split_whitespace();
    format!("{} {} {}\n", s.known_name(), it.next().unwrap_or(""), it.next().unwrap_or(""))
}

pub async fn steps(p: &mut P, cx: &mut AsyncApp) {
    p.until_long(cx, "demo seeded (M1 demo session open)", |p, cx| p.ws.read(cx).probe_thread().1 >= 8).await;
    if !sshd::available() {
        eprintln!("[probe] INFO skipped: {} not found", sshd::SSHD);
        return;
    }
    let s1 = TestSshd::start(false).expect("test sshd");
    let mut s2 = Some(TestSshd::start(false).expect("second test sshd"));
    let s2r = s2.as_ref().unwrap();
    // Both servers' keys known (no host-key question in this probe; `hosts` covers it).
    let _ = std::fs::write(s1.known_hosts(), format!("{}{}", known_line(&s1), known_line(s2r)));
    let cfg = s1.client_config();
    p.ws_do(cx, move |ws, _, _| {
        let mut s = (*ws.hosts.ssh.setup()).clone();
        s.config_file = Some(cfg);
        ws.hosts.ssh.set_setup(s);
    });
    cx.update(|cx| {
        let _ = p.w.update(cx, |_, window, _| window.resize(gpui::size(px(1280.), px(880.))));
    });
    let local_before = cx.update(|cx| p.ws.read(cx).local_sessions.len());
    let id1 = studio_core::ssh::host_id(&s1.user, "127.0.0.1", s1.port);
    let id2 = studio_core::ssh::host_id(&s2r.user, "127.0.0.1", s2r.port);

    // ── NAV-004 / SSH-008: Remote Hosts, empty ──────────────────────────────
    let clicked = p.click_hit(cx, "gear", false).await;
    p.check("NAV-004 gear clicked (real click)", clicked, "not painted");
    p.check("NAV-004 gear → Remote Hosts", p.choose_menu(cx, "Remote Hosts"), "no such item");
    p.until(cx, "SSH-008 the Remote Hosts dialog opens", |p, cx| p.ws.read(cx).hosts.dialog).await;
    p.expect(cx, "SSH-008 empty state 'No remote hosts yet. Connect one to get started.'", |p, cx| {
        p.ws.read(cx).remote_rows().is_empty() && studio_core::remote::EMPTY_HOSTS == "No remote hosts yet. Connect one to get started."
    });
    p.shot(cx, "p3-m2-empty.png").await;

    // ── SSH-003/004/005: connect = SSH + install + start + tunnel ───────────
    p.connect_via_dialog(cx, &s1, "first host").await;
    let id = id1.clone();
    let (saw_installing, up) = p
        .watch_until(
            cx,
            60,
            |p, cx| {
                p.cdlg(cx).and_then(|d| d.read(cx).progress.clone()).is_some_and(|t| t.starts_with("Installing Agent Studio on"))
                    || matches!(p.rstate(cx, &id1), Some(RemoteState::Installing))
            },
            move |p, cx| p.rstate(cx, &id) == Some(RemoteState::Connected) && p.cdlg(cx).is_none(),
        )
        .await;
    p.check("SSH-004 'Installing Agent Studio on …' shown while provisioning", saw_installing, "never seen");
    p.check("SSH-003 connected: the Connect dialog closes, the host is connected", up, "not connected");
    let home = cx.update(|cx| p.ws.read(cx).hosts.remote.sandbox_home(&id1)).unwrap_or_default();
    let real_home = std::env::var("HOME").unwrap_or_default();
    let h = home.display().to_string();
    p.check(
        "SAFETY the host's HOME is the sandbox's temp remote home, not the real one",
        (h.starts_with("/private/tmp/") || h.starts_with("/tmp/")) && h != real_home,
        &h,
    );
    let (i, hh) = (id1.clone(), h.clone());
    p.expect(cx, "SSH-004 the engine was installed (uploaded) into <home>/.agent-studio-server/<id>", move |p, cx| {
        let ws = p.ws.read(cx);
        let installed = home.join(".agent-studio-server").join(&ws.hosts.remote.engine_id).join("dist/cli.js").is_file();
        ws.hosts.remotes.get(&i).is_some_and(|r| r.uploaded && r.info.as_ref().is_some_and(|x| x.home == hh)) && installed
    });
    p.expect(cx, "SSH-008 the row says 'connected'", |p, cx| {
        p.ws.read(cx)
            .remote_rows()
            .iter()
            .any(|r| r.state == RemoteState::Connected && studio_core::remote::state_label(r.state) == "connected")
    });
    p.shot(cx, "p3-m2-connected.png").await;

    // ── a session on the host: in the roster, with its host ────────────────
    let client = cx.update(|cx| p.ws.read(cx).hosts.remotes.get(&id1).and_then(|r| r.client.clone()));
    let cwd = std::path::PathBuf::from(&h).join("dự án từ xa ✨");
    let _ = std::fs::create_dir_all(&cwd);
    let created = match client.clone() {
        Some(c) => {
            let cwd = cwd.to_string_lossy().into_owned();
            cx.background_executor().spawn(async move { c.create_session(&cwd, Some("phiên trên máy chủ 🌏")).ok() }).await
        }
        None => None,
    };
    let sid = created.map(|m| m.id).unwrap_or_default();
    p.check("SSH-005 a session created on the host's engine (over the tunnel)", !sid.is_empty(), "create failed");
    let (s, i) = (sid.clone(), id1.clone());
    p.until(cx, "SSH-005 the remote session joins the window's list, its host set", move |p, cx| {
        p.ws.read(cx).sessions.iter().any(|m| m.id == s && m.host.as_deref() == Some(i.as_str()) && m.name == "phiên trên máy chủ 🌏")
    })
    .await;
    p.expect(cx, "Hub: the local sessions are all still listed", move |p, cx| p.ws.read(cx).local_sessions.len() >= local_before);
    p.ws_do(cx, |ws, window, cx| ws.close_remote_hosts(window, cx));
    let s = sid.clone();
    p.until(cx, "ROSTER the remote session's row is painted in the roster", move |p, cx| {
        p.ws.read(cx).roster.hits.borrow().contains_key(&format!("s-{s}"))
    })
    .await;
    p.shot(cx, "p3-m2-roster.png").await;

    // Open it and prompt: the events come back over the tunnel.
    let s = sid.clone();
    p.ws_do(cx, move |ws, window, cx| ws.probe_select(s, window, cx));
    p.until_long(cx, "SSH-005 the remote session opens (snapshot over the tunnel)", |p, cx| {
        let ws = p.ws.read(cx);
        ws.selected.is_some() && ws.thread.acp_session_id.is_some()
    })
    .await;
    p.ws_do(cx, |ws, _, cx| ws.probe_prompt("xin chào máy chủ 🌏", cx));
    p.until_long(cx, "SSH-005 the reply streams back from the host's engine", |p, cx| {
        p.ws.read(cx).probe_items().iter().any(|i| matches!(i, ThreadItem::Assistant { text, .. } if text.contains("xin chào máy chủ 🌏")))
    })
    .await;
    let users_before = cx.update(|cx| p.ws.read(cx).probe_thread().0.len());

    // ── SSH-007 the remote daemon dies → reconnecting → connected, resynced ─
    let pid: Option<u32> =
        std::fs::read_to_string(std::path::Path::new(&h).join(".agent-studio/daemon.pid")).ok().and_then(|t| t.trim().parse().ok());
    p.check("SSH-005 the remote daemon runs in the temp home", pid.is_some(), "no daemon.pid");
    let gen = cx.update(|cx| p.ws.read(cx).hosts.remotes.get(&id1).map_or(0, |r| r.gen));
    if let Some(pid) = pid {
        let _ = std::process::Command::new("kill").args(["-KILL", &pid.to_string()]).status();
    }
    let id = id1.clone();
    let i2 = id1.clone();
    let (saw_reconnecting, back) = p
        .watch_until(
            cx,
            30,
            move |p, cx| p.rstate(cx, &id) == Some(RemoteState::Reconnecting) && p.ws.read(cx).remote_banner().is_some(),
            move |p, cx| p.ws.read(cx).hosts.remotes.get(&i2).is_some_and(|r| r.state == RemoteState::Connected && r.gen > gen),
        )
        .await;
    p.check("SSH-007 'reconnecting…' with the banner for the open session's host", saw_reconnecting, "never seen");
    p.check("SSH-007 connected again (a new daemon, a new client)", back, "not reconnected");
    let s = sid.clone();
    p.until(cx, "SSH-005 the session survived the daemon (persisted)", move |p, cx| p.ws.read(cx).sessions.iter().any(|m| m.id == s)).await;
    p.until_long(cx, "CHAT-003 the open chat resynced: same prompts, no duplicates", move |p, cx| {
        let (users, n) = p.ws.read(cx).probe_thread();
        users.len() == users_before && n > 0 && users.iter().any(|u| u.contains("xin chào máy chủ 🌏"))
    })
    .await;
    p.expect(cx, "SSH-007 the banner is gone once connected", |p, cx| p.ws.read(cx).remote_banner().is_none());

    // ── a second host beside it, and the local engine ───────────────────────
    let s2r = s2.as_ref().unwrap();
    p.connect_via_dialog(cx, s2r, "second host").await;
    let id = id2.clone();
    let (_, up2) =
        p.watch_until(cx, 60, |_, _| false, move |p, cx| p.rstate(cx, &id) == Some(RemoteState::Connected) && p.cdlg(cx).is_none()).await;
    p.check("Hub: a second host connects beside the first", up2, "not connected");
    let (a, b) = (id1.clone(), id2.clone());
    p.expect(cx, "Hub: two hosts connected, each with its own temp home", move |p, cx| {
        let ws = p.ws.read(cx);
        let (ha, hb) = (ws.hosts.remote.sandbox_home(&a), ws.hosts.remote.sandbox_home(&b));
        ws.hosts.remotes.values().filter(|r| r.state == RemoteState::Connected).count() == 2 && ha.is_some() && ha != hb
    });
    p.expect(cx, "SSH-008 the status bar's item: '2/2 hosts'", |p, cx| p.ws.read(cx).roster.hits.borrow().contains_key("hosts-item"));
    p.shot(cx, "p3-m2-remote-hosts.png").await;

    // ── the second host's sshd goes away: reconnecting, then Disconnect ─────
    // The listener goes (no reconnect can succeed), and the live connection
    // with it: its master is killed, as a dropped network would end it.
    if let Some(s) = s2.as_mut() {
        s.stop();
    }
    let m2 = cx.update(|cx| p.ws.read(cx).hosts.ssh.get(&id2).and_then(|h| h.master_pid()));
    if let Some(pid) = m2 {
        let _ = std::process::Command::new("kill").args(["-KILL", &pid.to_string()]).status();
    }
    let id = id2.clone();
    p.until_long(cx, "SSH-007 the gone host shows 'reconnecting…' (try n of 10)", move |p, cx| {
        p.ws.read(cx).hosts.remotes.get(&id).is_some_and(|r| r.state == RemoteState::Reconnecting && r.attempt >= 1)
    })
    .await;
    p.expect(cx, "Hub: the first host stays connected", |p, cx| p.rstate(cx, &id1) == Some(RemoteState::Connected));
    p.shot(cx, "p3-m2-reconnecting.png").await;
    let row = cx.update(|cx| p.rh_row(cx, &id2)).unwrap_or(1);
    let clicked = p.click_hit(cx, &format!("rh-disconnect-{row}"), false).await;
    p.check("SSH-009 Disconnect while reconnecting (real click)", clicked, "not painted");
    let id = id2.clone();
    p.until(cx, "SSH-009 the host is off, its loop stopped", move |p, cx| p.rstate(cx, &id) == Some(RemoteState::Off)).await;
    let data = cx.update(|cx| p.ws.read(cx).import.data_dir.clone()).unwrap_or_default();
    let file = data.join(crate::hosts::HOSTS_FILE);
    let i = id2.clone();
    let f2 = file.clone();
    p.expect(cx, "SSH-006/009 remote-hosts.json keeps it with autoConnect: false (not reconnected on launch)", move |_, _| {
        let hs = studio_core::ssh::parse_saved_hosts(&std::fs::read_to_string(&f2).unwrap_or_default());
        hs.iter().any(|h| h.id() == i && h.auto_connect == Some(false))
    });
    // Edit opens the Connect dialog filled from the saved host.
    let clicked = p.click_hit(cx, &format!("rh-edit-{row}"), false).await;
    p.check("SSH-008 Edit (real click)", clicked, "not painted");
    let port2 = studio_core::ssh::port_of(id2.rsplit(':').next().unwrap_or(""));
    p.until(cx, "SSH-008 Edit fills the Connect dialog from the saved host", move |p, cx| {
        p.cdlg(cx).is_some_and(|d| {
            let d = d.read(cx);
            ConnectDialog::text(&d.host, cx) == "127.0.0.1" && ConnectDialog::text(&d.port, cx) == port2.to_string()
        })
    })
    .await;
    p.key(cx, "escape");
    p.until(cx, "SSH-001 Escape closes it (Remote Hosts stays)", |p, cx| p.cdlg(cx).is_none() && p.ws.read(cx).hosts.dialog).await;
    let clicked = p.click_hit(cx, &format!("rh-forget-{row}"), false).await;
    p.check("SSH-009 Forget (real click)", clicked, "not painted");
    let i = id2.clone();
    p.until(cx, "SSH-009 forgotten: gone from Remote Hosts and remote-hosts.json", move |p, cx| {
        let hs = studio_core::ssh::parse_saved_hosts(&std::fs::read_to_string(&file).unwrap_or_default());
        p.rh_row(cx, &i).is_none() && !hs.iter().any(|h| h.id() == i)
    })
    .await;

    // ── SSH-006 "launch": saved hosts reconnect quietly ─────────────────────
    let s = sid.clone();
    p.ws_do(cx, |ws, window, cx| ws.remote_disconnect(&id1, window, cx));
    p.until(cx, "SSH-009 the first host disconnected: its session leaves the list", move |p, cx| {
        !p.ws.read(cx).sessions.iter().any(|m| m.id == s)
    })
    .await;
    let i = id1.clone();
    p.ws_do(cx, move |ws, _, cx| {
        for h in ws.hosts.saved.iter_mut() {
            if h.id() == i {
                h.auto_connect = None;
            }
        }
        ws.remote_launch(cx)
    });
    let id = id1.clone();
    p.until_long(cx, "SSH-006 a saved host reconnects on launch, without asking", move |p, cx| {
        p.rstate(cx, &id) == Some(RemoteState::Connected) && p.ws.read(cx).hosts.ask.is_none()
    })
    .await;
    let s = sid.clone();
    p.until(cx, "SSH-006 …and its sessions reappear", move |p, cx| p.ws.read(cx).sessions.iter().any(|m| m.id == s)).await;
    p.expect(cx, "SSH-004 the reconnect reused the cached install", |p, cx| {
        p.ws.read(cx).hosts.remotes.get(&id1).is_some_and(|r| !r.uploaded)
    });
    let clicked = p.click_hit(cx, "rh-close", false).await;
    p.check("SSH-008 Close (real click)", clicked, "not painted");
    p.until(cx, "SSH-008 closed", |p, cx| !p.ws.read(cx).hosts.dialog).await;
    p.ws_do(cx, |ws, _, _| ws.hosts_shutdown());
    p.wait(cx, 200).await;
    drop(s1);
    drop(s2);
    let _ = Duration::ZERO;
}
