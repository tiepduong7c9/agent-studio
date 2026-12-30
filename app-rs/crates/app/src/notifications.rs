//! P2-M6: OS notifications and the dock badge (NOTIF-001…005, SESS-014,
//! ROSTER-014). The decisions are `studio_core::notify` (Electron's App.tsx
//! watcher and ipc.ts bookkeeping); delivery is gpui's own system
//! notifications (`App::show_system_notification`: UNUserNotificationCenter
//! on macOS — only inside an app bundle —, the freedesktop D-Bus service on
//! Linux) and `host::badge` for the dock.
//!
//! Every notification and badge change is recorded; it reaches the OS only
//! outside `--sandbox` (or with `AGENT_STUDIO_SYSTEM_NOTIFICATIONS=1`), so
//! probes and tests never pop real notifications.

use crate::workspace::Workspace;
use gpui::{AnyWindowHandle, App, Context, SharedString, SystemNotification, Window};
use studio_core::notify::{badge_count, badge_label, Note, Outstanding, Watcher};

/// One notification as handed to the OS (or recorded).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Posted {
    pub tag: String,
    pub sid: String,
    pub title: String,
    pub body: String,
}

#[derive(Default)]
pub struct NotifyCtl {
    pub watcher: Watcher,
    pub outstanding: Outstanding,
    /// Deliver to the OS (else record only).
    pub system: bool,
    /// Everything posted (newest last, capped).
    pub posted: Vec<Posted>,
    /// Tags taken down (newest last, capped).
    pub dismissed: Vec<String>,
    /// The badge count last set (None: never set).
    pub badge: Option<usize>,
    /// The OS has a badge (macOS).
    pub badge_supported: bool,
    /// Notification clicks that asked for the window (probe).
    pub activations: usize,
}

const KEEP: usize = 200;

fn keep<T>(v: &mut Vec<T>) {
    if v.len() > KEEP {
        v.drain(..v.len() - KEEP);
    }
}

impl NotifyCtl {
    pub fn new(sandboxed: bool) -> NotifyCtl {
        let system = !sandboxed || std::env::var_os("AGENT_STUDIO_SYSTEM_NOTIFICATIONS").is_some();
        NotifyCtl { system, ..Default::default() }
    }
}

/// `AGENT_STUDIO_NOTIFY_SELFTEST=1`: post one notification 3 s after start,
/// whatever the focus (checking a real install: does the OS show it, does a
/// click come back). Clicking it opens nothing; it is logged.
pub fn self_test(cx: &mut Context<Workspace>) {
    if std::env::var_os("AGENT_STUDIO_NOTIFY_SELFTEST").is_none() {
        return;
    }
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(std::time::Duration::from_secs(3)).await;
        let _ = this.update(cx, |ws, cx| {
            let n = Note {
                sid: "self-test".into(),
                kind: studio_core::notify::Kind::Done,
                title: "Agent Studio GPUI — notification test".into(),
                body: "Notifications work: tiếng Việt – ⌘ 🚀".into(),
            };
            ws.post_notification(n, cx);
            eprintln!("[notify] self-test posted (system: {})", ws.notify.system);
        });
    })
    .detach();
}

/// Route notification clicks to the workspace (NOTIF-003). gpui keeps one
/// handler per app.
pub fn register_click_handler(ws: gpui::WeakEntity<Workspace>, window: AnyWindowHandle, cx: &mut App) {
    cx.on_system_notification_response(move |resp, cx| {
        let tag = resp.tag.to_string();
        let ws = ws.clone();
        let _ = window.update(cx, |_, window, cx| {
            let _ = ws.update(cx, |ws, cx| ws.notification_clicked(&tag, window, cx));
        });
    });
}

impl Workspace {
    /// NOTIF-001/002, SESS-014: a new session list — send what Electron would.
    pub(crate) fn notify_on_sessions(&mut self, cx: &mut Context<Self>) {
        let notes = self.notify.watcher.watch(&self.sessions, self.roster.focused);
        for n in notes {
            self.post_notification(n, cx);
        }
    }

    pub(crate) fn post_notification(&mut self, n: Note, cx: &mut Context<Self>) {
        let tag = self.notify.outstanding.post(&n.sid);
        if self.notify.system {
            cx.show_system_notification(SystemNotification {
                tag: SharedString::from(tag.clone()),
                title: SharedString::from(n.title.clone()),
                body: SharedString::from(n.body.clone()),
                actions: Vec::new(),
            });
        }
        eprintln!("[notify] {:?} {}{}", n.kind, n.sid, if self.notify.system { "" } else { " (recorded)" });
        self.notify.posted.push(Posted { tag, sid: n.sid, title: n.title, body: n.body });
        keep(&mut self.notify.posted);
    }

    /// NOTIF-004: the window came back — take every notification down.
    pub(crate) fn dismiss_notifications(&mut self, cx: &mut Context<Self>) {
        let tags = self.notify.outstanding.dismiss_all();
        self.take_down(tags, cx);
    }

    fn take_down(&mut self, tags: Vec<String>, cx: &mut Context<Self>) {
        for t in tags {
            if self.notify.system {
                cx.dismiss_system_notification(&t).detach();
            }
            self.notify.dismissed.push(t);
        }
        keep(&mut self.notify.dismissed);
    }

    /// NOTIF-003 / NAV-017: a click dismisses them all, brings the window
    /// back (restored if minimized, focused) and opens that session.
    pub(crate) fn notification_clicked(&mut self, tag: &str, window: &mut Window, cx: &mut Context<Self>) {
        eprintln!("[notify] clicked {tag}");
        let (tags, sid) = self.notify.outstanding.click(tag);
        self.take_down(tags, cx);
        // A probe window counts the request but stays behind the person's work.
        if !crate::quiet::probe_window() {
            cx.activate(true);
            window.activate_window();
        }
        self.notify.activations += 1;
        if let Some(sid) = sid.filter(|s| self.sessions.iter().any(|m| &m.id == s)) {
            self.select(sid, window, cx);
        }
        cx.notify();
    }

    /// ROSTER-014 / NOTIF-005: mirror the needs-you count onto the dock icon
    /// when it changes (0 clears it).
    pub(crate) fn sync_badge(&mut self) {
        let n = badge_count(&self.sessions, &self.roster.attention);
        if self.notify.badge == Some(n) {
            return;
        }
        self.notify.badge = Some(n);
        if self.notify.system {
            self.notify.badge_supported = host::badge::set_badge(badge_label(n).as_deref());
        }
    }
}
