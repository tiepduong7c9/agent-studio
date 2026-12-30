//! P2-M5 status bar: the plan label (STATUS-001), the active session's
//! subscription usage (STATUS-004 / ACCT-004) with its popover (STATUS-005 /
//! ACCT-005), polling at start and every 5 minutes (ACCT-006) and the 50 % /
//! 75 % toasts (STATUS-006 / ACCT-007). What it shows is
//! `studio_core::accounts` (fixture `accounts.json`); `getUsage` runs on the
//! background executor. The sign-in dialog (ACCT-003) opens from here too.

use crate::chrome::ToastKind;
use crate::login::{LoginDialog, LoginEvent, LoginTarget};
use crate::workspace::{now_ms_u64, Msg, Workspace};
use engine_client::api::{ClaudeAccount, UsageDetail};
use gpui::{canvas, div, prelude::*, px, rgb, AnyElement, Bounds, Context, MouseButton, Pixels, Window};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;
use studio_core::accounts::{self as logic, UsageState, UsageTarget, UsageWarnings};
use ui::theme::*;

pub const STATUS_H: f32 = 22.;

#[derive(Default)]
pub struct UsageCtl {
    /// usageKey → state, in first-seen order (Electron's `byKey` Map).
    pub states: Vec<(String, UsageState)>,
    pub warnings: UsageWarnings,
    /// The polled logins (a change restarts the 5-minute timer).
    pub targets: Vec<UsageTarget>,
    timer_gen: u64,
    pub popover: bool,
    /// The usage button's painted bounds: a press there toggles, not closes.
    button: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The poll interval instead of 5 minutes (probe).
    pub poll_override_ms: Option<u64>,
    /// getUsage calls made (probe).
    pub fetches: u64,
}

impl UsageCtl {
    pub fn get(&self, key: &str) -> UsageState {
        self.states.iter().find(|(k, _)| k == key).map(|(_, s)| s.clone()).unwrap_or_default()
    }

    fn set(&mut self, key: &str, s: UsageState) {
        match self.states.iter_mut().find(|(k, _)| k == key) {
            Some((_, v)) => *v = s,
            None => self.states.push((key.to_string(), s)),
        }
    }

    fn has(&self, key: &str) -> bool {
        self.states.iter().any(|(k, _)| k == key)
    }
}

fn dot_color(level: &str) -> u32 {
    match level {
        "danger" => RED(),
        "warn" => YELLOW(),
        _ => GREEN(),
    }
}

impl Workspace {
    /// The login the status bar shows: the open session's (host + account),
    /// else this machine's own (no workspace hosts before Phase 3).
    pub(crate) fn usage_target(&self) -> UsageTarget {
        let s = self.selected.as_ref().and_then(|sid| self.sessions.iter().find(|m| &m.id == sid));
        logic::usage_target_of(s.map(|m| (m.host.as_deref(), m.account_id.as_deref())), None)
    }

    /// ACCT-006: (re)compute the polled logins; when they change, fetch them
    /// all now and restart the 5-minute timer (App.tsx's usageTargets effect).
    pub(crate) fn usage_sync_targets(&mut self, cx: &mut Context<Self>) {
        let targets = logic::poll_targets(&[], self.sessions.iter().map(|m| (m.host.as_deref(), m.account_id.as_deref())));
        if targets == self.usage.targets {
            return;
        }
        self.usage.targets = targets;
        self.usage.timer_gen += 1;
        let gen = self.usage.timer_gen;
        let every = self.usage.poll_override_ms.unwrap_or(logic::POLL_MS);
        self.usage_poll_now(cx);
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(every)).await;
            let alive = this
                .update(cx, |this, cx| {
                    if this.usage.timer_gen != gen {
                        return false;
                    }
                    this.usage_poll_now(cx);
                    true
                })
                .unwrap_or(false);
            if !alive {
                break;
            }
        })
        .detach();
    }

    pub(crate) fn usage_poll_now(&mut self, cx: &mut Context<Self>) {
        for t in self.usage.targets.clone() {
            self.usage_refresh(&t, cx);
        }
    }

    /// Fetch one login's usage. The first fetch shows "Usage…"; a failed one
    /// keeps what was there. Remote hosts' logins wait for Phase 3.
    pub(crate) fn usage_refresh(&mut self, t: &UsageTarget, cx: &mut Context<Self>) {
        if t.host.is_some() {
            return;
        }
        let key = t.key();
        if !self.usage.has(&key) {
            self.usage.set(&key, UsageState::Loading);
        }
        self.usage.fetches += 1;
        let (c, tx, account) = (self.client.clone(), self.tx.clone(), t.account_id.clone());
        crate::workspace::bg_spawn(cx, move || {
            let r = c.get_usage(account.as_deref()).map_err(|e| e.message);
            let _ = tx.unbounded_send(Msg::Usage(key, r.map(Box::new)));
        });
    }

    /// A `getUsage` answer: store it, then the threshold toasts.
    pub(crate) fn usage_result(&mut self, key: String, r: Result<Box<UsageDetail>, String>, cx: &mut Context<Self>) {
        match r {
            Ok(d) => self.usage.set(&key, UsageState::Loaded(d)),
            // Leave the previous value in place on a transient failure.
            Err(e) => {
                if std::env::var_os("AGENT_STUDIO_DEBUG").is_some() {
                    eprintln!("[usage] {key:?}: {e}");
                }
            }
        }
        self.usage_warn(cx);
    }

    fn usage_warn(&mut self, cx: &mut Context<Self>) {
        let states = std::mem::take(&mut self.usage.states);
        let toasts = self.usage.warnings.check(states.iter().map(|(k, s)| (k.as_str(), s.detail())));
        self.usage.states = states;
        for t in toasts {
            let kind = if t.kind == "danger" { ToastKind::Danger } else { ToastKind::Warn };
            self.chrome.toast(kind, t.text, None, cx);
        }
    }

    /// A session opened on a login not polled yet: fetch it now.
    pub(crate) fn usage_on_select(&mut self, cx: &mut Context<Self>) {
        let t = self.usage_target();
        if !self.usage.has(&t.key()) {
            self.usage_refresh(&t, cx);
        }
    }

    /// STATUS-005: the click refreshes and opens; a second click closes.
    pub(crate) fn toggle_usage_popover(&mut self, cx: &mut Context<Self>) {
        self.usage.popover = !self.usage.popover;
        if self.usage.popover {
            let t = self.usage_target();
            self.usage_refresh(&t, cx);
        }
        cx.notify();
    }

    // ── ACCT-003: the sign-in dialog ─────────────────────────────────────────

    pub(crate) fn open_login(&mut self, account: ClaudeAccount, window: &mut Window, cx: &mut Context<Self>) {
        self.open_login_target(LoginTarget::Account(account), None, window, cx);
    }

    /// The sign-in dialog for an account or this machine's own login; `for_session`:
    /// opened from that chat's signed-out card (D19).
    pub(crate) fn open_login_target(
        &mut self,
        target: LoginTarget,
        for_session: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let env = self.sandbox_env();
        let client = self.client.clone();
        let d = cx.new(|cx| LoginDialog::new(client, target, env, window, cx));
        #[cfg(feature = "screenshot")]
        d.update(cx, |d, _| d.hits = Some(self.roster.hits.clone()));
        let sub = cx.subscribe_in(&d, window, move |this, _, ev: &LoginEvent, window, cx| match ev {
            LoginEvent::Done { signed_in } => {
                this.chrome.login = None;
                if let (true, Some(sid)) = (*signed_in, &for_session) {
                    this.signed_out_signed_in(sid);
                }
                // The picker shows the account's email now.
                if let Some((d, _)) = &this.chrome.agent_dialog {
                    d.update(cx, |d, cx| {
                        d.reload_accounts(cx);
                        d.focus_dialog(window, cx);
                    });
                }
                cx.notify();
            }
        });
        self.chrome.login = Some((d, sub));
        cx.notify();
    }

    // ── rendering ────────────────────────────────────────────────────────────

    /// STATUS-001 / STATUS-004: the bottom bar — the plan label under the
    /// activity bar, the usage item at the right.
    pub(crate) fn render_status_bar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.usage_target();
        let state = self.usage.get(&t.key());
        let b = logic::usage_button(&state);
        let open = self.usage.popover;
        let bounds = self.usage.button.clone();
        let mut item = div()
            .id("usage-button")
            .relative()
            .flex()
            .items_center()
            .gap_1()
            .h_full()
            .px_2()
            .cursor_pointer()
            .when(open, |d| d.bg(rgb(SURFACE())))
            .hover(|d| d.bg(rgb(SURFACE())))
            .tooltip({
                let tip = b.tooltip.clone();
                move |_, cx| cx.new(|_| crate::chrome::Tip(tip.clone().into())).into()
            })
            .on_click(cx.listener(|this, _, _, cx| this.toggle_usage_popover(cx)))
            .child(canvas(move |bd, _, _| bounds.set(Some(bd)), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
            .children(self.roster.hit("usage-button".into()));
        if let Some(e) = &b.email {
            item = item.child(e.clone()).child(div().text_color(rgb(FAINT())).child("·"));
        }
        match (&b.summary, b.dot) {
            (Some(s), Some(level)) => {
                item = item.child(div().size(px(7.)).rounded_full().bg(rgb(dot_color(level)))).child(s.clone());
            }
            _ => item = item.child(div().text_color(rgb(DIM())).child(b.placeholder.unwrap_or("Usage —"))),
        }
        div()
            .id("status-bar")
            .flex()
            .flex_none()
            .items_center()
            .h(px(STATUS_H))
            .w_full()
            .border_t_1()
            .border_color(rgb(BORDER()))
            .bg(rgb(PANEL()))
            .text_size(px(12.))
            .text_color(rgb(DIM()))
            .child(
                div()
                    .id("status-plan")
                    .relative()
                    .flex_none()
                    .min_w(px(crate::board::ACTIVITY_W))
                    .px_2()
                    .whitespace_nowrap()
                    .children(b.plan.clone())
                    .children(self.roster.hit("status-plan".into())),
            )
            // P3-M2 (D31 (6)): one item for the SSH hosts → Remote Hosts.
            .children(self.render_hosts_summary(cx))
            .child(div().flex_1().min_w_0())
            .child(item)
            .into_any_element()
    }

    /// STATUS-005: above the usage item; an outside press closes it.
    pub(crate) fn render_usage_popover(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.usage.popover {
            return None;
        }
        let t = self.usage_target();
        let p = logic::usage_popover(&self.usage.get(&t.key()), now_ms_u64() as f64);
        let button = self.usage.button.clone();
        let mut body = div()
            .id("usage-popover")
            .absolute()
            .right(px(6.))
            .bottom(px(STATUS_H + 6.))
            .w(px(240.))
            .px_3()
            .py(px(10.))
            .flex()
            .flex_col()
            .gap_2()
            .rounded_lg()
            .bg(rgb(PANEL()))
            .border_1()
            .border_color(rgb(BORDER()))
            .shadow_lg()
            .text_size(px(12.))
            .occlude()
            .on_mouse_down_out(cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                if button.get().is_some_and(|b| b.contains(&ev.position)) {
                    return; // the button's own click toggles it
                }
                this.usage.popover = false;
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(self.roster.hit("usage-popover".into()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(TEXT())).child(p.title))
                    .children(p.email.clone().map(|e| div().flex_1().min_w_0().truncate().text_color(rgb(DIM())).child(e))),
            );
        for r in &p.rows {
            let c = dot_color(r.level);
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(div().flex().justify_between().text_color(rgb(TEXT())).child(r.label).child(format!("{}%", r.pct)))
                    .child(div().h(px(5.)).w_full().rounded(px(3.)).bg(rgb(SURFACE())).child(
                        div().h_full().w(gpui::relative(r.pct as f32 / 100.)).rounded(px(3.)).bg(rgb(if r.level.is_empty() {
                            ACCENT()
                        } else {
                            c
                        })),
                    ))
                    .child(div().text_size(px(11.)).text_color(rgb(FAINT())).child(r.resets.clone())),
            );
        }
        if let Some(x) = &p.extra {
            body = body.child(div().flex().justify_between().text_color(rgb(TEXT())).child("Extra usage").child(x.clone()));
        }
        if let Some(e) = p.empty {
            body = body.child(div().text_color(rgb(DIM())).child(e));
        }
        Some(body.into_any_element())
    }
}
