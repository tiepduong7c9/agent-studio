//! P2-M3: agent tasks and the controller. "Open task" on a task-update card
//! (AGENT-007, NAV-017: the targets come from `studio_core::app_messages::
//! task_session`), the controller role (SESS-010: session menu item, badge on
//! the pill, strip cards and roster rows) and the studio relay answered by
//! this app (STUDIO-001…008, `engine_client::studio::serve`), so a controller
//! session works without Electron running; when both apps are attached the
//! engine's claim makes sure only one answers.

use crate::workspace::{bg_spawn, Msg, Workspace};
use engine_client::studio::{serve, ClientOps, StudioTools};
use engine_client::Subscription;
use gpui::{div, prelude::*, px, rgb, AnyElement, Context, SharedString};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use studio_core::app_messages::task_session;
use ui::assets::icon;
use ui::theme::*;

/// The controller badge's tooltip (SESS-010).
pub const CONTROLLER_TIP: &str = "Controller session: can see and drive other sessions";

/// What the relay answered: (tool, caller sid, is error), newest last (logs, probes).
pub type RelayLog = Arc<Mutex<Vec<(String, String, bool)>>>;

/// SESS-010: the network badge (tooltip on hover).
pub fn controller_badge(id: impl Into<SharedString>) -> AnyElement {
    div()
        .id(id.into())
        .flex_none()
        .flex()
        .items_center()
        .tooltip(|_, cx| cx.new(|_| crate::chrome::Tip(CONTROLLER_TIP.into())).into())
        .child(icon("network", px(12.), rgb(ACCENT())))
        .into_any_element()
}

/// Start answering this client's relayed studio tool calls.
pub fn start_relay(client: &engine_client::Client, log: RelayLog) -> Subscription {
    let tools = Arc::new(StudioTools::new(ClientOps { client: client.clone() }));
    serve(client, tools, move |req, res| {
        eprintln!("[studio] {} from {}: {}", req.tool, req.caller_sid, if res.is_error { "error" } else { "ok" });
        if let Ok(mut l) = log.lock() {
            l.push((req.tool.clone(), req.caller_sid.clone(), res.is_error));
            let n = l.len();
            if n > 200 {
                l.drain(..n - 200);
            }
        }
    })
}

impl Workspace {
    pub(crate) fn is_controller(&self, sid: &str) -> bool {
        self.sessions.iter().any(|m| m.id == sid && m.controller == Some(true))
    }

    /// AGENT-007 / NAV-017: the task sessions the open chat's cards can open.
    pub(crate) fn push_task_sessions(&mut self, cx: &mut Context<Self>) {
        let mut map = HashMap::new();
        if let Some(chat) = self.selected.as_deref() {
            for task in self.sessions.iter().filter_map(|m| m.agent_task.as_deref()).filter(|t| !t.is_empty()) {
                if let Some(sid) = task_session(&self.sessions, chat, task) {
                    map.insert(task.to_string(), sid.to_string());
                }
            }
        }
        self.thread_view_entity().update(cx, |tv, cx| tv.set_task_sessions(map, cx));
    }

    /// SESS-010: "Make Controller Session" / "Remove Controller Role". The
    /// engine moves the role; its live sessions whose role changed restart so
    /// their tools change (the conversation reloads), as Electron does.
    pub(crate) fn toggle_controller(&mut self, sid: String, cx: &mut Context<Self>) {
        let Some(m) = self.sessions.iter().find(|m| m.id == sid) else { return };
        if self.chrome.busy.contains_key(&sid) || m.host.is_some() {
            return;
        }
        let target = (m.controller != Some(true)).then(|| sid.clone());
        self.chrome.busy.insert(sid.clone(), "restarting");
        let (c, t) = (self.client.clone(), self.tx.clone());
        bg_spawn(cx, move || {
            match c.set_controller(target.as_deref()) {
                Ok(changed) => {
                    let live: Vec<String> = c
                        .list_sessions()
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|m| m.status == "running" && changed.contains(&m.id))
                        .map(|m| m.id)
                        .collect();
                    for id in live {
                        if c.restart(&id).is_ok() {
                            let _ = t.unbounded_send(Msg::Restarted(id));
                        }
                    }
                }
                Err(e) => {
                    let _ = t.unbounded_send(Msg::Error(e.message));
                }
            }
            let _ = t.unbounded_send(Msg::ActionDone(sid));
        });
        cx.notify();
    }
}
