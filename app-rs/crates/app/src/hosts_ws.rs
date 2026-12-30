//! The workspace side of SSH hosts (P3-M1, extended in P3-M2): the Connect
//! dialog's connect (SSH, then the engine on the host — SSH-003), a saved
//! host's Reconnect, ssh's questions one dialog at a time, the modal layer,
//! the Electron import. The per-host engine connections themselves are the
//! Hub (`remote_hosts.rs`).

use crate::hosts::{AskDialog, AskEvent, ConnectDialog, ConnectEvent, Connected, HostsMsg};
use crate::workspace::{Msg, Workspace};
use futures::channel::mpsc::UnboundedSender;
use gpui::{div, prelude::*, AnyElement, Context, Window};
use host::remote::{RemoteEngine, RemoteError};
use host::ssh::{HostEvent, Ssh};
use host::ssh_auth::Broker;
use std::sync::Arc;
use studio_core::remote::Step;
use studio_core::ssh::{self as logic, FormTarget, SavedHost, SshError};

impl Workspace {
    /// SSH-001: Remote Hosts' "Connect host…" (and the board's button).
    pub(crate) fn open_connect_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hosts.connect.is_some() {
            return;
        }
        self.hosts.editing = None;
        let saved = self.hosts.saved.clone();
        let d = cx.new(|cx| ConnectDialog::new(saved, window, cx));
        #[cfg(feature = "screenshot")]
        d.update(cx, |d, _| d.hits = Some(self.roster.hits.clone()));
        if let Some(e) = &self.hosts.setup_error {
            let e = SshError::new(logic::ErrorKind::Other, e.clone());
            d.update(cx, |d, _| d.error = Some(e));
        }
        let sub = cx.subscribe_in(&d, window, |this, _, ev: &ConnectEvent, window, cx| match ev {
            ConnectEvent::Cancel => {
                this.hosts.connect = None;
                this.hosts.pending = None;
                this.hosts.editing = None;
                this.refocus(window, cx);
                cx.notify();
            }
            ConnectEvent::Connect { form, password } => this.hosts_connect(form.clone(), password.clone(), cx),
        });
        self.hosts.connect = Some((d, sub));
        cx.notify();
    }

    /// Remote Hosts' "Edit": the Connect dialog filled from a saved host; a
    /// successful connect replaces that record.
    pub(crate) fn edit_saved_host(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.hosts.saved.iter().position(|h| h.id() == id) else { return };
        self.hosts.connect = None;
        self.open_connect_dialog(window, cx);
        self.hosts.editing = Some(id.to_string());
        if let Some((d, _)) = &self.hosts.connect {
            d.update(cx, |d, cx| d.pick(i, window, cx));
        }
    }

    fn hosts_tx(&self) -> UnboundedSender<Msg> {
        self.tx.clone()
    }

    /// Resolve → SSH → the engine on the host, in the background.
    pub(crate) fn hosts_connect(&mut self, form: FormTarget, password: Option<String>, cx: &mut Context<Self>) {
        self.hosts.next_req += 1;
        let req = self.hosts.next_req;
        self.hosts.pending = Some(req);
        let (ssh, broker, tx, home, cfg) =
            (self.hosts.ssh.clone(), self.hosts.broker.clone(), self.hosts_tx(), self.hosts.home.clone(), self.hosts.remote.clone());
        crate::workspace::bg_spawn(cx, move || {
            let saved = match ssh.resolve(&form) {
                Ok(r) => logic::saved_from(&form, &r),
                Err(e) => {
                    let _ = tx.unbounded_send(Msg::Hosts(HostsMsg::Done { req, host: None, result: Err(RemoteError::Ssh(e)) }));
                    return;
                }
            };
            let host = Some((saved.id(), saved.label()));
            let result = connect_saved(&ssh, &broker, &cfg, &saved, &home, password, req, &tx, true);
            let _ = tx.unbounded_send(Msg::Hosts(HostsMsg::Done { req, host, result }));
        });
    }

    /// A saved host again (Remote Hosts' Reconnect): may ask.
    pub(crate) fn hosts_reconnect(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(saved) = self.hosts.saved.iter().find(|h| h.id() == id).cloned() else { return };
        self.hosts.next_req += 1;
        let req = self.hosts.next_req;
        self.remote_connecting(id, &saved.label());
        let (ssh, broker, tx, home, cfg) =
            (self.hosts.ssh.clone(), self.hosts.broker.clone(), self.hosts_tx(), self.hosts.home.clone(), self.hosts.remote.clone());
        crate::workspace::bg_spawn(cx, move || {
            let host = Some((saved.id(), saved.label()));
            // A stale master (the network went) is replaced, not reused.
            if ssh.get(&saved.id()).is_some_and(|h| !h.is_up()) {
                ssh.disconnect(&saved.id());
            }
            let result = connect_saved(&ssh, &broker, &cfg, &saved, &home, None, req, &tx, false);
            let _ = tx.unbounded_send(Msg::Hosts(HostsMsg::Done { req, host, result }));
        });
        cx.notify();
    }

    pub(crate) fn hosts_msg(&mut self, m: HostsMsg, window: &mut Window, cx: &mut Context<Self>) {
        match m {
            // The SSH master's own events: the engine link (the Hub) tells the
            // state; a master that dies takes the tunnel with it, which the
            // engine client notices.
            HostsMsg::Event(id, ev) => {
                if let HostEvent::Lost(e) = &ev {
                    eprintln!("[ssh] {id}: {}", e.message);
                }
            }
            HostsMsg::Ask(req, answer) => {
                self.hosts.queue.push_back((req, answer));
                self.hosts_next_question(window, cx);
            }
            HostsMsg::Connecting { req, id, label } => {
                if self.hosts.pending == Some(req) {
                    self.remote_connecting(&id, &label);
                }
            }
            HostsMsg::Step { req, id, step } => {
                let label = self.hosts.label_of(&id);
                let text = studio_core::remote::step_label(&step, &label);
                if let Some(r) = self.hosts.remotes.get_mut(&id) {
                    if matches!(
                        r.state,
                        studio_core::remote::RemoteState::Connecting
                            | studio_core::remote::RemoteState::Installing
                            | studio_core::remote::RemoteState::Starting
                    ) {
                        r.state = studio_core::remote::step_state(&step);
                        r.step = Some(text.clone());
                    }
                }
                if self.hosts.pending == Some(req) {
                    if let Some((d, _)) = &self.hosts.connect {
                        d.update(cx, |d, cx| {
                            d.progress = Some(text);
                            cx.notify();
                        });
                    }
                }
            }
            HostsMsg::Done { req, host, result } => self.hosts_done(req, host, result, window, cx),
            HostsMsg::Remote(m) => self.remote_msg(m, window, cx),
        }
        cx.notify();
    }

    fn hosts_done(
        &mut self,
        req: u64,
        host: Option<(String, String)>,
        result: Result<Connected, RemoteError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let for_dialog = self.hosts.pending == Some(req);
        if for_dialog {
            self.hosts.pending = None;
        }
        match result {
            Ok(c) => {
                let id = c.saved.id();
                let label = c.saved.label();
                // Remote Hosts' Edit: the edited record is replaced.
                if let Some(old) = self.hosts.editing.take().filter(|o| *o != id && for_dialog) {
                    if let Some(r) = self.hosts.remotes.get(&old).filter(|r| r.client.is_none()) {
                        let _ = r;
                        self.hosts.remotes.remove(&old);
                    }
                    self.hosts.saved.retain(|h| h.id() != old);
                }
                logic::upsert_host(&mut self.hosts.saved, c.saved);
                self.hosts.save();
                let what = format!(" ({})", c.info.system);
                self.remote_up(id, label.clone(), c.client, c.info, c.uploaded, cx);
                let text = format!("Connected to {label}{what}");
                eprintln!("[ssh] {text}");
                self.hosts.last_note = Some(text.clone());
                if for_dialog {
                    self.hosts.connect = None;
                    self.refocus(window, cx);
                }
                self.chrome.toast(crate::chrome::ToastKind::Info, text, None, cx);
                if let Some(n) = c.note {
                    self.chrome.toast(crate::chrome::ToastKind::Warn, format!("The password wasn't saved: {n}"), None, cx);
                }
            }
            Err(e) => {
                let msg = e.message();
                eprintln!("[ssh] connect failed: {msg}");
                self.hosts.last_note = Some(msg.clone());
                if let Some((id, label)) = &host {
                    self.remote_connect_failed(id, label, &e);
                    // A first connect from the dialog that failed isn't a host yet.
                    if for_dialog && !self.hosts.saved.iter().any(|h| &h.id() == id) {
                        self.hosts.remotes.remove(id);
                    }
                }
                let se = e.to_ssh_error();
                match (&self.hosts.connect, for_dialog) {
                    (Some((d, _)), true) => d.update(cx, |d, cx| {
                        d.connecting = false;
                        d.progress = None;
                        d.error = Some(se);
                        // The fields were disabled: typing (or Escape) goes on in Host.
                        d.host.update(cx, |s, cx| s.focus(window, cx));
                        cx.notify();
                    }),
                    _ => self.chrome.toast(crate::chrome::ToastKind::Warn, msg, se.detail.clone(), cx),
                }
            }
        }
    }

    fn hosts_next_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hosts.ask.is_some() {
            return;
        }
        let Some((req, answer)) = self.hosts.queue.pop_front() else { return };
        let d = cx.new(|cx| AskDialog::new(req, window, cx));
        #[cfg(feature = "screenshot")]
        d.update(cx, |d, _| d.hits = Some(self.roster.hits.clone()));
        let sub = cx.subscribe_in(&d, window, move |this, _, ev: &AskEvent, window, cx| {
            let AskEvent::Answer(a) = ev;
            let _ = answer.send(a.clone());
            this.hosts.ask = None;
            this.hosts_next_question(window, cx);
            if this.hosts.ask.is_none() {
                this.refocus(window, cx);
            }
            cx.notify();
        });
        self.hosts.ask = Some((d, sub));
        cx.notify();
    }

    /// The host dialogs, above every other one: a question, then the Connect
    /// dialog, then Remote Hosts.
    pub(crate) fn render_hosts_modal(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view: AnyElement = match (&self.hosts.ask, &self.hosts.connect) {
            (Some((d, _)), _) => d.clone().into_any_element(),
            (None, Some((d, _))) => d.clone().into_any_element(),
            _ if self.hosts.dialog => self.render_remote_hosts(cx),
            _ => return None,
        };
        let asking = self.hosts.ask.is_some();
        let connecting = self.hosts.connect.is_some();
        Some(
            div()
                .id("hosts-overlay")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::rgba(0x0000_0066))
                .occlude()
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        // A backdrop click closes the Connect dialog or Remote
                        // Hosts (never a question).
                        if asking {
                            return;
                        }
                        if connecting {
                            if let Some(d) = this.hosts.connect.as_ref().map(|(d, _)| d.clone()) {
                                d.update(cx, |d, cx| d.cancel(cx));
                            }
                        } else {
                            this.close_remote_hosts(window, cx);
                        }
                    }),
                )
                .child(view)
                .into_any_element(),
        )
    }

    /// D27: Electron's saved hosts, from the startup import or Re-import.
    pub(crate) fn hosts_import(&mut self, force: bool, cx: &mut Context<Self>) {
        let (Some(data), Some(electron)) = (self.import.data_dir.clone(), self.import.electron.clone()) else { return };
        if let Some(n) = self.hosts.import_electron(&electron, &data, force) {
            eprintln!("[import] {n} SSH host(s) from Agent Studio (Electron)");
            if force {
                let text = match n {
                    0 => "No new SSH hosts in Agent Studio (Electron)".to_string(),
                    n => format!("Imported {n} SSH host{} from Agent Studio (Electron)", if n == 1 { "" } else { "s" }),
                };
                self.chrome.toast(crate::chrome::ToastKind::Info, text, None, cx);
            }
            // Imported hosts reconnect from the next launch (or by Connect).
            for h in self.hosts.saved.clone() {
                self.hosts.remotes.entry(h.id()).or_insert_with(|| crate::remote_hosts::off_conn(h.label()));
            }
        }
    }

    /// Quit: keepers stop, every engine client and master ends.
    pub(crate) fn hosts_shutdown(&mut self) {
        self.remote_shutdown();
        self.hosts.ssh.shutdown();
    }
}

/// SSH, then the engine on the host (a manual connect: questions allowed).
/// A first connect that fails is torn down so a retry starts clean (SSH-003).
#[allow(clippy::too_many_arguments)]
fn connect_saved(
    ssh: &Arc<Ssh>,
    broker: &Arc<Broker>,
    cfg: &Arc<crate::remote_hosts::RemoteCfg>,
    saved: &SavedHost,
    home: &str,
    password: Option<String>,
    req: u64,
    tx: &UnboundedSender<Msg>,
    first: bool,
) -> Result<Connected, RemoteError> {
    let target = saved.target(home);
    let id = target.id.clone();
    let _ = tx.unbounded_send(Msg::Hosts(HostsMsg::Connecting { req, id: id.clone(), label: target.label.clone() }));
    let was_up = ssh.get(&id).is_some_and(|h| h.is_up());
    let setup = cfg.setup_for(&id).map_err(|m| RemoteError::Failed { message: m, detail: None })?;
    broker.begin(&id, &target.label, password);
    let r = ssh.connect(&target);
    let note = broker.finish(&id, r.is_ok());
    let h = r?;
    let (t, i) = (tx.clone(), id.clone());
    let on_step = move |step: Step| {
        let _ = t.unbounded_send(Msg::Hosts(HostsMsg::Step { req, id: i.clone(), step }));
    };
    match RemoteEngine::new(h.clone(), setup).connect(&on_step) {
        Ok(link) => Ok(Connected { saved: saved.clone(), info: link.prov.info, note, client: link.client, uploaded: link.prov.uploaded }),
        Err(e) => {
            if first && !was_up {
                ssh.disconnect(&id);
            }
            Err(e)
        }
    }
}
