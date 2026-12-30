//! PLAN D19: a session whose Claude login is gone. When the open session's
//! last turn ended on an expired / missing login (`studio_core::signin`
//! rules: the ACP adapter's "Authentication required", the CLI's "run
//! /login" texts, a 401), its chat shows a card "<account> is signed out —
//! Sign in"; the window being in the background also gets a notification and
//! (as for any turn that ended unwatched) the needs-you mark. "Sign in" opens
//! the sign-in dialog for the session's account (or this machine's own login);
//! after a successful sign-in the card offers "Retry" (the last prompt again)
//! and "Restart session". A new prompt in that chat removes the card.
//!
//! Detection reads the thread the app has: the open session's (also right
//! after opening one). Background sessions aren't peeked at — the engine's
//! `snapshot` would stamp their `lastAttachedAt` — so their card appears when
//! they are opened (their finished turn already made them "need you").

use crate::login::LoginTarget;
use crate::workspace::{bg_spawn, button, Workspace};
use engine_client::api::ClaudeAccount;
use gpui::{div, prelude::*, px, rgb, AnyElement, Context, FontWeight, Window};
use std::path::Path;
use studio_core::notify::{notification_text, Kind, Note};
use studio_core::signin::{bundled_claude_rel, own_login_command, signed_out_card, turn_item, turn_login_problem};
use studio_core::thread::ThreadItem;
use ui::theme::*;

/// One signed-out chat.
#[derive(Clone, Debug, Default)]
pub struct SignedOut {
    pub reason: String,
    pub account_id: Option<String>,
    /// The account, once listed (its name for the card, the dialog's target).
    pub account: Option<ClaudeAccount>,
    /// The sign-in dialog said it worked: Retry / Restart session.
    pub signed_in: bool,
    /// The prompt "Retry" sends again.
    pub retry: Option<String>,
}

/// This machine's own login command: the engine's bundled Claude binary
/// (as its `claudeBinary()` finds it), else `claude` on PATH.
pub fn own_command(engine_dir: Option<&Path>) -> String {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        o => o,
    };
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        a => a,
    };
    let bin = engine_dir.map(|d| d.join(bundled_claude_rel(os, arch))).filter(|p| p.is_file());
    own_login_command(bin.as_deref().map(|p| p.to_string_lossy()).as_deref().unwrap_or("claude"))
}

fn last_prompt(items: &[ThreadItem]) -> Option<String> {
    items.iter().rev().find_map(|i| match i {
        ThreadItem::User { text, .. } if !text.trim().is_empty() => Some(text.clone()),
        _ => None,
    })
}

impl Workspace {
    /// The open session's thread changed: card on / off.
    pub(crate) fn signed_out_check(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.selected.clone() else { return };
        // Only a finished turn is judged (a replay or a running turn would walk the
        // thread on every delta): a running turn means a new prompt — no card.
        if self.thread.loading || !self.thread.has_snapshot {
            return;
        }
        if self.thread.claude_status.as_deref() == Some("working") {
            if self.signed_out.remove(&sid).is_some() {
                cx.notify();
            }
            return;
        }
        let items = self.thread.thread_items();
        let problem = turn_login_problem(items.iter().map(turn_item));
        match (problem, self.signed_out.contains_key(&sid)) {
            (None, true) => {
                self.signed_out.remove(&sid);
                cx.notify();
            }
            (Some(reason), false) => {
                let meta = self.sessions.iter().find(|m| m.id == sid);
                let account_id = meta.and_then(|m| m.account_id.clone());
                let name = meta.map(|m| m.name.clone()).unwrap_or_default();
                eprintln!("[signin] {sid} is signed out: {reason}");
                self.signed_out.insert(
                    sid.clone(),
                    SignedOut { reason, account_id: account_id.clone(), retry: last_prompt(items), ..Default::default() },
                );
                if let Some(id) = account_id {
                    self.signed_out_fetch_account(sid.clone(), id, cx);
                }
                // In the background: a notification (Electron's focus rule), and
                // the needs-you mark if the turn's end didn't already set it.
                if !self.roster.focused {
                    let (title, body) = notification_text(&name, Kind::SignedOut);
                    self.post_notification(Note { sid: sid.clone(), kind: Kind::SignedOut, title, body }, cx);
                    self.roster.attention.done.entry(sid).or_insert(crate::workspace::now_ms_u64() as i64);
                }
                cx.notify();
            }
            _ => {}
        }
    }

    fn signed_out_fetch_account(&mut self, sid: String, id: String, cx: &mut Context<Self>) {
        let c = self.client.clone();
        cx.spawn(async move |this, cx| {
            let list = cx.background_executor().spawn(async move { c.list_accounts() }).await;
            let _ = this.update(cx, |this, cx| {
                if let (Ok(list), Some(e)) = (list, this.signed_out.get_mut(&sid)) {
                    e.account = list.into_iter().find(|a| a.id == id);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The sign-in dialog opened from `sid`'s card says it worked.
    pub(crate) fn signed_out_signed_in(&mut self, sid: &str) {
        if let Some(e) = self.signed_out.get_mut(sid) {
            e.signed_in = true;
        }
    }

    pub(crate) fn signed_out_sign_in(&mut self, sid: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.signed_out.get(&sid).cloned() else { return };
        let target = match (&e.account_id, e.account) {
            (None, _) => LoginTarget::Own { command: own_command(self.engine_dir.as_deref()) },
            (Some(_), Some(a)) => LoginTarget::Account(a),
            (Some(id), None) => {
                // Not listed yet (or gone): list now, then open.
                let (c, id) = (self.client.clone(), id.clone());
                cx.spawn_in(window, async move |this, cx| {
                    let list = cx.background_executor().spawn(async move { c.list_accounts() }).await;
                    let _ = this.update_in(cx, |this, window, cx| match list.ok().and_then(|l| l.into_iter().find(|a| a.id == id)) {
                        Some(a) => this.open_login_target(LoginTarget::Account(a), Some(sid), window, cx),
                        None => this.chrome.toast(crate::chrome::ToastKind::Warn, format!("Unknown account {id}"), None, cx),
                    });
                })
                .detach();
                return;
            }
        };
        self.open_login_target(target, Some(sid), window, cx);
    }

    fn signed_out_retry(&mut self, sid: String, cx: &mut Context<Self>) {
        let Some(text) = self.signed_out.get(&sid).and_then(|e| e.retry.clone()) else { return };
        let Some(c) = self.client_or_status(&sid) else { return };
        bg_spawn(cx, move || {
            let _ = c.prompt_text(&sid, &text);
        });
    }

    fn signed_out_restart(&mut self, sid: String, cx: &mut Context<Self>) {
        self.signed_out.remove(&sid);
        let Some(c) = self.client_or_status(&sid) else { return };
        bg_spawn(cx, move || {
            let _ = c.restart(&sid);
        });
        cx.notify();
    }

    /// The card above the composer of a signed-out chat.
    pub(crate) fn render_signed_out(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let sid = self.selected.clone()?;
        let e = self.signed_out.get(&sid)?;
        let label = e.account.as_ref().map(|a| a.name.clone()).or_else(|| e.account_id.clone());
        let card = signed_out_card(label.as_deref(), &e.reason, e.signed_in);
        let hit = |k: &str| self.roster.hit(k.into());
        let mut actions = div().flex().items_center().gap_2();
        for a in card.actions {
            let s = sid.clone();
            actions = actions.child(match a {
                "Sign in" => button("signed-out-sign-in", "Sign in", ACCENT())
                    .children(hit("signed-out-sign-in"))
                    .on_click(cx.listener(move |this, _, window, cx| this.signed_out_sign_in(s.clone(), window, cx))),
                "Retry" => button("signed-out-retry", "Retry", ACCENT())
                    .children(hit("signed-out-retry"))
                    .on_click(cx.listener(move |this, _, _, cx| this.signed_out_retry(s.clone(), cx))),
                _ => button("signed-out-restart", "Restart session", DIM())
                    .children(hit("signed-out-restart"))
                    .on_click(cx.listener(move |this, _, _, cx| this.signed_out_restart(s.clone(), cx))),
            });
        }
        Some(
            div()
                .id("signed-out-card")
                .mx_4()
                .mb_2()
                .px_3()
                .py_2()
                .flex()
                .items_center()
                .gap_3()
                .rounded_md()
                .bg(rgb(if e.signed_in { SURFACE() } else { WARN_BG() }))
                .border_1()
                .border_color(rgb(if e.signed_in { BORDER() } else { YELLOW() }))
                .children(hit("signed-out-card"))
                .child(ui::assets::icon(
                    if e.signed_in { "circle-check" } else { "lock" },
                    px(16.),
                    rgb(if e.signed_in { GREEN() } else { YELLOW() }),
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(rgb(TEXT())).child(card.title))
                        .child(div().text_size(px(12.)).text_color(rgb(DIM())).child(card.detail)),
                )
                .child(actions)
                .into_any_element(),
        )
    }
}
