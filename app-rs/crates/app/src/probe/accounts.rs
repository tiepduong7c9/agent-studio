//! `AGENT_STUDIO_PROBE=accounts` (P2-M5): the status bar's plan label and
//! usage item against the sandbox engine (real `getUsage` answers, and
//! numbers handed in as engine answers — the sandbox has no network), the
//! popover (real clicks, outside click, second click), the 50 % / 75 % toasts,
//! "Add account…" and the sign-in dialog driven with real clicks and keys
//! against the sandbox's FAKE `claude auth login` (wrong code, whole code,
//! keys into the terminal, Start again, Done), the picker after sign-in, the
//! new agent's session switching the usage item to its account, polling and a
//! failed fetch keeping the last value. AGENT_STUDIO_PROBE_SHOTS=<dir> saves
//! screenshots (docs/p2-m5-*.png).

use super::P;
use crate::agents::AgentMode;
use crate::login::LoginDialog;
use gpui::{point, px, App, AsyncApp, Entity};
use studio_core::accounts::{UsageAccount, UsageData, UsageDetail, UsageWindow, CODE_HINT};
use studio_core::agents::ADD_ACCOUNT;
use studio_core::signin::Phase;

const FAKE_EMAIL: &str = "nguyễn.thảo.sandbox@ví-dụ.example";
const ACCOUNT_NAME: &str = "Công việc – ⌘ 🚀";

fn win(util: f64, in_ms: u64) -> Option<UsageWindow> {
    let at = crate::workspace::now_ms_u64() + in_ms;
    let secs = (at / 1000) as i64;
    Some(UsageWindow { utilization: util, resets_at: Some(iso(secs)) })
}

/// Unix seconds → "YYYY-MM-DDTHH:MM:SSZ" (civil from days, no date crate).
fn iso(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

fn detail(email: &str, five: f64, seven: f64) -> UsageDetail {
    UsageDetail {
        account: Some(UsageAccount { email: Some(email.into()), subscription_type: Some("max".into()), ..Default::default() }),
        usage: Some(UsageData {
            five_hour: win(five, 2 * 3_600_000 + 60_000),
            seven_day: win(seven, 3 * 86_400_000 + 60_000),
            ..Default::default()
        }),
    }
}

impl P {
    fn login(&self, cx: &App) -> Option<Entity<LoginDialog>> {
        self.ws.read(cx).chrome.login.as_ref().map(|(d, _)| d.clone())
    }

    fn agent_dlg(&self, cx: &App) -> Option<Entity<crate::agents::AgentDialog>> {
        self.ws.read(cx).chrome.agent_dialog.as_ref().map(|(d, _)| d.clone())
    }

    fn button_now(&self, cx: &App) -> studio_core::accounts::UsageButton {
        let ws = self.ws.read(cx);
        studio_core::accounts::usage_button(&ws.usage.get(&ws.usage_target().key()))
    }

    fn inject(&self, cx: &mut AsyncApp, key: &str, d: UsageDetail) {
        let key = key.to_string();
        self.ws_do(cx, move |ws, _, cx| ws.usage_result(key, Ok(Box::new(d)), cx));
    }

    fn toast_texts(&self, cx: &App) -> Vec<String> {
        self.ws.read(cx).chrome.toasts.iter().map(|t| t.text.clone()).collect()
    }

    fn clear_toasts(&self, cx: &mut AsyncApp) {
        self.ws_do(cx, |ws, _, _| ws.chrome.toasts.clear());
    }

    fn term(&self, cx: &App) -> String {
        self.login(cx).map(|d| d.read(cx).terminal_text()).unwrap_or_default()
    }
}

pub async fn steps(p: &mut P, cx: &mut AsyncApp) {
    p.until_long(cx, "M1 demo session open", |p, cx| p.ws.read(cx).probe_thread().1 >= 8).await;
    // Tall enough that the roster's Team header (and its "+") is on screen.
    cx.update(|cx| {
        let _ = p.w.update(cx, |_, window, _| window.resize(gpui::size(px(1200.), px(1300.))));
    });
    p.until_long(cx, "team seeded (Team \"+\" painted)", |p, cx| p.ws.read(cx).roster.hits.borrow().contains_key("team-add")).await;

    // ── STATUS-004 / ACCT-006 against the sandbox engine ────────────────────
    p.until_long(cx, "ACCT-006 the local login was fetched at start (sandbox: no credentials → nulls)", |p, cx| {
        p.ws.read(cx).usage.get("").detail().is_some_and(|d| d.account.is_none() && d.usage.is_none())
    })
    .await;
    p.expect(cx, "STATUS-004 no data: 'Usage —', no plan label", |p, cx| {
        let b = p.button_now(cx);
        b.placeholder == Some("Usage —") && b.plan.is_none() && b.email.is_none()
    });
    let vp = cx.update(|cx| p.w.update(cx, |_, w, _| w.viewport_size()).ok());
    p.expect(cx, "STATUS-001 the status bar and usage item are painted at the bottom right", move |p, cx| {
        let hits = p.ws.read(cx).roster.hits.borrow().clone();
        matches!((hits.get("usage-button"), vp), (Some(b), Some(vp)) if b.bottom() >= vp.height - px(2.) && b.right() >= vp.width - px(2.))
    });

    // Numbers as the engine would answer with credentials.
    p.inject(cx, "", detail("averylongname@example.com", 12.4, 30.5));
    p.wait(cx, 100).await;
    p.expect(cx, "STATUS-001 plan label 'Claude Max' at the left", |p, cx| p.button_now(cx).plan.as_deref() == Some("Claude Max"));
    p.expect(cx, "STATUS-004 'averylongna…@example.com · ● 5h 12% · 7d 31%' (green)", |p, cx| {
        let b = p.button_now(cx);
        b.email.as_deref() == Some("averylongna…@example.com") && b.summary.as_deref() == Some("5h 12% · 7d 31%") && b.dot == Some("")
    });
    p.expect(cx, "STATUS-004 tooltip has the whole email", |p, cx| {
        p.button_now(cx).tooltip == "Subscription usage — averylongname@example.com"
    });

    // ── STATUS-005 popover ──────────────────────────────────────────────────
    let before = cx.update(|cx| p.ws.read(cx).usage.fetches);
    let clicked = p.click_hit(cx, "usage-button", false).await;
    p.check("STATUS-005 click the usage item (real click)", clicked, "not painted");
    p.expect(cx, "STATUS-005 the popover opens and the click refreshes the numbers", move |p, cx| {
        let ws = p.ws.read(cx);
        ws.usage.popover && ws.usage.fetches > before && ws.roster.hits.borrow().contains_key("usage-popover")
    });
    // The sandbox's answer (no credentials) replaces the numbers.
    p.until(cx, "ACCT-005 the refreshed answer shows 'Usage data unavailable.'", |p, cx| {
        let ws = p.ws.read(cx);
        studio_core::accounts::usage_popover(&ws.usage.get(""), 0.).empty == Some("Usage data unavailable.")
    })
    .await;
    p.inject(cx, "", detail("averylongname@example.com", 12.4, 30.5));
    p.wait(cx, 100).await;
    p.expect(cx, "ACCT-005 bars: Session (5h) 12% 'Resets in 2h', Weekly (7d) 31% 'Resets in 3d'", |p, cx| {
        let ws = p.ws.read(cx);
        let v = studio_core::accounts::usage_popover(&ws.usage.get(""), crate::workspace::now_ms_u64() as f64);
        let rows: Vec<(String, i64, String)> = v.rows.iter().map(|r| (r.label.to_string(), r.pct, r.resets.clone())).collect();
        v.email.as_deref() == Some("averylongname@example.com")
            && rows == vec![("Session (5h)".into(), 12, "Resets in 2h".into()), ("Weekly (7d)".into(), 31, "Resets in 3d".into())]
    });
    p.shot(cx, "p2-m5-popover.png").await;
    // Outside click closes.
    let thread_spot = cx.update(|cx| p.w.update(cx, |_, w, _| w.viewport_size()).ok()).map(|vp| point(px(400.), vp.height / 2.));
    if let Some(at) = thread_spot {
        p.click_at(cx, at);
    }
    p.wait(cx, 100).await;
    p.expect(cx, "STATUS-005 an outside click closes it", |p, cx| !p.ws.read(cx).usage.popover);
    p.click_hit(cx, "usage-button", false).await;
    p.expect(cx, "STATUS-005 click again: open", |p, cx| p.ws.read(cx).usage.popover);
    p.click_hit(cx, "usage-button", false).await;
    p.expect(cx, "STATUS-005 a second click on the item closes it", |p, cx| !p.ws.read(cx).usage.popover);
    p.until(cx, "refresh answers settled", |p, cx| p.ws.read(cx).usage.get("").detail().is_some_and(|d| d.usage.is_none())).await;

    // ── STATUS-006 / ACCT-007 threshold toasts ──────────────────────────────
    p.clear_toasts(cx);
    p.inject(cx, "", detail("me@example.com", 55., 10.));
    p.expect(cx, "ACCT-007 50 %: a warning toast 'Claude usage has reached 55% of the 5-hour limit.'", |p, cx| {
        let ws = p.ws.read(cx);
        ws.chrome
            .toasts
            .iter()
            .any(|t| t.text == "Claude usage has reached 55% of the 5-hour limit." && t.kind == crate::chrome::ToastKind::Warn)
    });
    p.inject(cx, "", detail("me@example.com", 60., 10.));
    p.expect(cx, "ACCT-007 no repeat inside the band", |p, cx| p.toast_texts(cx).len() == 1);
    p.inject(cx, "", detail("me@example.com", 80., 10.));
    p.expect(cx, "ACCT-007 75 %: a danger toast", |p, cx| {
        p.ws.read(cx)
            .chrome
            .toasts
            .iter()
            .any(|t| t.text == "Claude usage has reached 80% of the 5-hour limit." && t.kind == crate::chrome::ToastKind::Danger)
    });
    p.expect(cx, "STATUS-004 the dot: warn ≥ 75", |p, cx| p.button_now(cx).dot == Some("warn"));
    p.inject(cx, "", detail("me@example.com", 10., 95.));
    p.expect(cx, "STATUS-004 the dot: danger ≥ 90 (7-day window)", |p, cx| p.button_now(cx).dot == Some("danger"));
    p.inject(cx, "", detail("me@example.com", 10., 5.));
    p.clear_toasts(cx);
    p.inject(cx, "", detail("me@example.com", 51., 5.));
    p.expect(cx, "ACCT-007 below the band re-arms it: a new warning", |p, cx| {
        p.toast_texts(cx) == vec!["Claude usage has reached 51% of the 5-hour limit."]
    });
    p.clear_toasts(cx);
    // A failed fetch keeps the previous value.
    p.ws_do(cx, |ws, _, cx| ws.usage_result(String::new(), Err("socket closed".into()), cx));
    p.expect(cx, "ACCT-006 a failed fetch keeps the previous numbers", |p, cx| {
        p.button_now(cx).summary.as_deref() == Some("5h 51% · 7d 5%")
    });

    // ── ACCT-002 "Add account…" in New agent ────────────────────────────────
    p.ws_do(cx, |ws, _, _| ws.usage.poll_override_ms = Some(1500));
    let clicked = p.click_hit(cx, "team-add", false).await;
    p.check("open New agent (real click on the Team \"+\")", clicked, "not painted");
    p.until(cx, "New agent open", |p, cx| p.agent_dlg(cx).is_some_and(|d| d.read(cx).mode == AgentMode::New)).await;
    let Some(d) = cx.update(|cx| p.agent_dlg(cx)) else { return p.check("dialog present", false, "") };
    p.wait(cx, 100).await;
    p.type_text(cx, "Kế toán – ⌘");
    let clicked = p.click_hit(cx, "account-select", false).await;
    p.check("ACCT-001 click the account select (real click)", clicked, "not painted");
    p.expect(cx, "ACCT-001 options: own login, Add account…", |_, cx| {
        let labels = d.read(cx).menu_entity().map(|m| m.read(cx).labels()).unwrap_or_default();
        labels.iter().map(|l| l.trim_end_matches(" ✓").to_string()).collect::<Vec<_>>() == ["Your own Claude login", "Add account…"]
    });
    let m = cx.update(|cx| d.read(cx).menu_entity());
    let chose = m.is_some_and(|m| cx.update(|cx| m.update(cx, |m, cx| m.choose(ADD_ACCOUNT, cx))));
    p.check("ACCT-002 choose 'Add account…'", chose, "");
    p.wait(cx, 100).await;
    p.expect(cx, "ACCT-002 the name field opens ('Account name, e.g. Work'), Add disabled", |_, cx| d.read(cx).adding);
    p.type_text(cx, "Throwaway");
    p.key(cx, "escape");
    p.wait(cx, 50).await;
    p.expect(cx, "ACCT-002 Escape closes the field, not the dialog", |p, cx| !d.read(cx).adding && p.agent_dlg(cx).is_some());
    p.click_hit(cx, "account-select", false).await;
    let m = cx.update(|cx| d.read(cx).menu_entity());
    let _ = m.is_some_and(|m| cx.update(|cx| m.update(cx, |m, cx| m.choose(ADD_ACCOUNT, cx))));
    p.wait(cx, 100).await;
    p.type_text(cx, ACCOUNT_NAME);
    p.expect(cx, "ACCT-002 the typed name (non-ASCII, emoji) is in the field", |_, cx| {
        d.read(cx).new_account.read(cx).value() == ACCOUNT_NAME
    });
    p.shot(cx, "p2-m5-add-account.png").await;
    p.key(cx, "enter");
    p.until_long(cx, "ACCT-002 Enter creates it, selects it and opens 'Sign in: <name>'", |p, cx| {
        let sel = d.read(cx).account_id.clone();
        let acct = d.read(cx).accounts.iter().find(|a| Some(&a.id) == sel.as_ref()).cloned();
        acct.is_some_and(|a| a.name == ACCOUNT_NAME && !a.logged_in)
            && p.login(cx).is_some_and(|l| l.read(cx).target.name() == ACCOUNT_NAME)
            && p.agent_dlg(cx).is_some()
    })
    .await;
    p.expect(cx, "ACCT-003 title 'Sign in: Công việc – ⌘ 🚀'", |p, cx| {
        p.login(cx).is_some_and(|l| {
            studio_core::accounts::login_dialog(None, l.read(cx).target.name()).title == format!("Sign in: {ACCOUNT_NAME}")
        })
    });

    // ── ACCT-003 / D19 the sign-in dialog without a terminal, the fake login ─
    p.until_long(cx, "D19 the login runs hidden; 'Open sign-in page' is enabled for the link it printed", |p, cx| {
        p.login(cx).is_some_and(|l| {
            let v = l.read(cx).view();
            v.phase == Phase::Waiting && v.can_open && v.url.as_deref().is_some_and(|u| u.starts_with("https://claude.ai/oauth/authorize?"))
        })
    })
    .await;
    p.expect(cx, "D19 no terminal on screen (no terminal pane painted; Details collapsed)", |p, cx| {
        let hits = p.ws.read(cx).roster.hits.borrow().clone();
        !hits.contains_key("login-terminal") && p.login(cx).is_some_and(|l| !l.read(cx).details) && hits.contains_key("login-open")
    });
    p.expect(cx, "ACCT-003 the hidden command is the engine's (CLAUDE_CONFIG_DIR=… auth login --claudeai)", |p, cx| {
        let t = p.term(cx);
        t.contains("CLAUDE_CONFIG_DIR=") && t.contains("auth login --claudeai")
    });
    p.expect(cx, "D19 status line: 'Open the sign-in page, sign in, then paste the code it shows here.'", |p, cx| {
        p.login(cx).is_some_and(|l| l.read(cx).view().line == "Open the sign-in page, sign in, then paste the code it shows here.")
    });
    p.shot(cx, "p2-m6-sign-in-waiting.png").await;
    let clicked = p.click_hit(cx, "login-open", false).await;
    p.check("D19 click 'Open sign-in page'", clicked, "not painted");
    p.expect(cx, "D19 it asks for the printed link (recorded only in the sandbox: no browser)", |p, cx| {
        p.login(cx).is_some_and(|l| l.read(cx).opened.as_deref().is_some_and(|u| u.starts_with("https://claude.ai/oauth/authorize?")))
    });
    p.click_hit(cx, "login-code", false).await;
    p.type_text(cx, "abcdef");
    p.wait(cx, 50).await;
    p.expect(cx, "ACCT-003 a code without '#' warns 'That doesn't look like the whole code…'", |p, cx| {
        p.login(cx).is_some_and(|l| l.read(cx).code_state(cx).hint == Some(CODE_HINT))
    });
    p.shot(cx, "p2-m5-login-hint.png").await;
    p.click_hit(cx, "login-send", false).await;
    p.until(cx, "D19 Send code still sends it; the login refuses it: 'Sign-in failed: OAuth error: Invalid code'", |p, cx| {
        p.login(cx).is_some_and(|l| {
            let v = l.read(cx).view();
            v.phase == Phase::Failed && v.line == "Sign-in failed: OAuth error: Invalid code"
        })
    })
    .await;
    p.expect(cx, "ACCT-003 the field is empty after sending", |p, cx| p.login(cx).is_some_and(|l| l.read(cx).code_text(cx).is_empty()));
    p.expect(cx, "ACCT-003 the CLI read the code with echo off (not in the hidden output either)", |p, cx| !p.term(cx).contains("abcdef"));
    p.shot(cx, "p2-m6-sign-in-failed.png").await;
    // Details: the raw output, for troubleshooting.
    let clicked = p.click_hit(cx, "login-details", false).await;
    p.check("D19 click 'Details'", clicked, "not painted");
    p.expect(cx, "D19 Details shows the raw output", |p, cx| {
        p.login(cx).is_some_and(|l| l.read(cx).details) && p.term(cx).contains("OAuth error")
    });
    p.shot(cx, "p2-m6-sign-in-details.png").await;
    p.click_hit(cx, "login-details", false).await;
    p.expect(cx, "D19 a second click collapses it", |p, cx| p.login(cx).is_some_and(|l| !l.read(cx).details));
    p.key(cx, "escape");
    p.wait(cx, 100).await;
    p.expect(cx, "ACCT-003 Escape in the code field closes neither dialog", |p, cx| p.login(cx).is_some() && p.agent_dlg(cx).is_some());
    // Start again: a fresh run.
    let run0 = cx.update(|cx| p.login(cx).map(|l| l.read(cx).run).unwrap_or(0));
    p.click_hit(cx, "login-restart", false).await;
    p.until(cx, "ACCT-003 Start again: a fresh login waits for a code again", move |p, cx| {
        p.login(cx).is_some_and(|l| l.read(cx).run == run0 + 1 && l.read(cx).view().phase == Phase::Waiting)
    })
    .await;
    p.click_hit(cx, "login-code", false).await;
    // A paste with stray spaces and a line break, inserted at the caret as a
    // paste does (the system clipboard is left alone).
    let l = cx.update(|cx| p.login(cx));
    if let Some(l) = l {
        p.ws_do(cx, move |_, w, cx| l.update(cx, |l, cx| l.code.update(cx, |s, cx| s.insert(" abc123\n#state-xyz ", w, cx))));
    }
    p.wait(cx, 50).await;
    p.expect(cx, "ACCT-003 the whole code: no warning, Send enabled", |p, cx| {
        p.login(cx).is_some_and(|l| {
            let s = l.read(cx).code_state(cx);
            s.hint.is_none() && s.can_send && s.input.as_deref() == Some("abc123#state-xyz\r")
        })
    });
    p.key(cx, "enter");
    p.until(cx, "D19 Enter sends it: 'Signed in as <email>.'", |p, cx| {
        p.login(cx).is_some_and(|l| {
            let v = l.read(cx).view();
            v.phase == Phase::SignedIn && v.line == format!("Signed in as {FAKE_EMAIL}.") && !v.can_open
        })
    })
    .await;
    p.expect(cx, "ACCT-003 the code never shows (hidden output included)", |p, cx| !p.term(cx).contains("abc123"));
    p.shot(cx, "p2-m5-signed-in.png").await;
    p.click_hit(cx, "login-done", false).await;
    p.until(cx, "ACCT-003 Done closes it and reloads the list: '<name> — <email>', 'Signed in as …', 'Sign in again'", |p, cx| {
        let pk = d.read(cx).picker();
        p.login(cx).is_none()
            && pk.options.iter().any(|o| o.label == format!("{ACCOUNT_NAME} — {FAKE_EMAIL}"))
            && pk.status.as_ref().is_some_and(|s| s.text == format!("Signed in as {FAKE_EMAIL}.") && s.button == "Sign in again" && !s.warn)
    })
    .await;
    p.shot(cx, "p2-m5-picker.png").await;
    let clicked = p.click_hit(cx, "account-sign-in", false).await;
    p.check("ACCT-001 click 'Sign in again' (real click)", clicked, "not painted");
    p.until(cx, "ACCT-003 it opens the sign-in dialog again", |p, cx| p.login(cx).is_some()).await;
    p.click_hit(cx, "login-done", false).await;
    p.until(cx, "Done again", |p, cx| p.login(cx).is_none()).await;

    // ── ACCT-004: an agent on that account ──────────────────────────────────
    let acct_id = cx.update(|cx| d.read(cx).account_id.clone()).unwrap_or_default();
    // Back in the name field (where it was typed), Enter creates the agent.
    p.ws_do(cx, |_, w, cx| d.update(cx, |d, cx| d.name.update(cx, |s, cx| s.focus(w, cx))));
    p.key(cx, "enter");
    p.until_long(cx, "AGENT-001 the agent is created on the account and its chat opens", |p, cx| {
        let ws = p.ws.read(cx);
        ws.chrome.agent_dialog.is_none()
            && ws
                .selected
                .as_ref()
                .and_then(|s| ws.sessions.iter().find(|m| &m.id == s))
                .is_some_and(|m| m.account_id.as_deref() == Some(acct_id.as_str()))
    })
    .await;
    let key = format!("#{}", cx.update(|cx| p.ws.read(cx).usage_target().account_id.clone()).unwrap_or_default());
    let k2 = key.clone();
    p.until_long(
        cx,
        "ACCT-004 the usage item switches to the session's account: its email (from `claude auth status`), 'Usage —'",
        move |p, cx| {
            let ws = p.ws.read(cx);
            let b = p.button_now(cx);
            ws.usage_target().key() == k2 && b.email.as_deref() == Some("nguyễn.th…@ví-dụ.example") && b.placeholder == Some("Usage —")
        },
    )
    .await;
    p.expect(cx, "ACCT-006 polled: the local login and the session's account", |p, cx| {
        let t: Vec<String> = p.ws.read(cx).usage.targets.iter().map(|t| t.key()).collect();
        t.len() == 2 && t[0].is_empty() && t[1].starts_with('#')
    });
    let f0 = cx.update(|cx| p.ws.read(cx).usage.fetches);
    p.until_long(cx, "ACCT-006 polled again on the timer without interaction", move |p, cx| p.ws.read(cx).usage.fetches >= f0 + 2).await;
    p.ws_do(cx, |ws, _, _| ws.usage.poll_override_ms = None);
    p.clear_toasts(cx);
    p.inject(cx, &key, detail(FAKE_EMAIL, 20., 77.));
    p.expect(cx, "ACCT-007 an extra account's toast names its email", |p, cx| {
        p.toast_texts(cx) == vec![format!("Claude usage for {FAKE_EMAIL} has reached 77% of the 7-day limit.")]
    });
    p.expect(cx, "ACCT-004 its numbers in the item", |p, cx| p.button_now(cx).summary.as_deref() == Some("5h 20% · 7d 77%"));
    p.shot(cx, "p2-m5-status-account.png").await;
    // Back to a local session: the local login's numbers.
    let plain = cx.update(|cx| p.named_sid(cx, crate::workspace::TEAM_PLAIN_RUNNING)).unwrap_or_default();
    p.ws_do(cx, move |ws, w, cx| ws.select(plain, w, cx));
    p.wait(cx, 100).await;
    // (The 1.5 s poll replaced the local numbers with the sandbox's nulls meanwhile.)
    p.inject(cx, "", detail("me@example.com", 51., 5.));
    p.expect(cx, "STATUS-004 another session's login: the local numbers again", |p, cx| {
        let b = p.button_now(cx);
        p.ws.read(cx).usage_target().key().is_empty() && b.summary.as_deref() == Some("5h 51% · 7d 5%")
    });
    p.clear_toasts(cx);

    // ── D19: the account's login expires in a session ───────────────────────
    let acct = cx.update(|cx| d.read(cx).accounts.iter().find(|a| a.name == ACCOUNT_NAME).cloned());
    let agent_sid = cx.update(|cx| {
        p.ws.read(cx)
            .sessions
            .iter()
            .find(|m| m.account_id.is_some() && m.account_id == acct.as_ref().map(|a| a.id.clone()))
            .map(|m| m.id.clone())
    });
    let (Some(acct), Some(sid)) = (acct, agent_sid) else {
        p.check("D19 the account and its agent session", false, "missing");
        return;
    };
    // The fake adapter fails every prompt of this config folder like an expired login.
    let marker = std::path::Path::new(&acct.config_dir).join(".fake-expired");
    p.check("D19 (setup) the account's login marked expired for the fake adapter", std::fs::write(&marker, "").is_ok(), "write failed");
    let s1 = sid.clone();
    p.ws_do(cx, move |ws, w, cx| ws.select(s1, w, cx));
    p.wait(cx, 300).await;
    p.ws_do(cx, |ws, _, cx| {
        ws.roster.probe_focus = Some(false);
        ws.roster_on_focus(false, cx)
    });
    let n0 = cx.update(|cx| p.ws.read(cx).notify.posted.len());
    let c = cx.update(|cx| p.ws.read(cx).client.clone());
    let s1 = sid.clone();
    let _ = cx.background_executor().spawn(async move { c.prompt_text(&s1, "xin chào – ⌘ 🚀").ok() }).await;
    let s1 = sid.clone();
    p.until_long(cx, "D19 the turn fails on the login: the chat gets the signed-out card ('Login expired')", move |p, cx| {
        p.ws.read(cx).signed_out.get(&s1).is_some_and(|e| e.reason == "Login expired" && !e.signed_in)
    })
    .await;
    let s1 = sid.clone();
    p.expect(cx, "D19 the engine's error is the adapter's 'Authentication required: Login expired · …'", move |p, cx| {
        let ws = p.ws.read(cx);
        ws.selected.as_deref() == Some(s1.as_str())
            && ws.thread.thread_items().iter().any(|i| matches!(i, studio_core::thread::ThreadItem::Error { message, .. } if message.starts_with("Authentication required: Login expired")))
    });
    let s1 = sid.clone();
    p.expect(cx, "D19 in the background: a notification 'Signed out of Claude — sign in to continue.' (recorded)", move |p, cx| {
        p.ws.read(cx).notify.posted.iter().skip(n0).any(|n| n.sid == s1 && n.body == "Signed out of Claude — sign in to continue.")
    });
    let s1 = sid.clone();
    p.expect(cx, "D19 … and the needs-you mark", move |p, cx| p.ws.read(cx).roster.attention.done.contains_key(&s1));
    p.ws_do(cx, |ws, _, cx| {
        ws.roster.probe_focus = Some(true);
        ws.roster_on_focus(true, cx)
    });
    p.until(cx, "D19 card: '<account> is signed out — Sign in' (the account's name), painted", |p, cx| {
        let hits = p.ws.read(cx).roster.hits.borrow().clone();
        let ws = p.ws.read(cx);
        let e = ws.selected.as_ref().and_then(|s| ws.signed_out.get(s));
        hits.contains_key("signed-out-sign-in") && e.is_some_and(|e| e.account.as_ref().is_some_and(|a| a.name == ACCOUNT_NAME))
    })
    .await;
    p.shot(cx, "p2-m6-signed-out-card.png").await;
    let clicked = p.click_hit(cx, "signed-out-sign-in", false).await;
    p.check("D19 click 'Sign in' on the card", clicked, "not painted");
    p.until(cx, "D19 it opens the sign-in dialog for that session's account", |p, cx| {
        p.login(cx).is_some_and(|l| l.read(cx).target.account_id().is_some() && l.read(cx).target.name() == ACCOUNT_NAME)
    })
    .await;
    p.until_long(cx, "D19 the login waits for its code", |p, cx| p.login(cx).is_some_and(|l| l.read(cx).view().phase == Phase::Waiting))
        .await;
    p.click_hit(cx, "login-code", false).await;
    p.type_text(cx, "mã-mới#trạng-thái");
    p.key(cx, "enter");
    p.until(cx, "D19 signed in again", |p, cx| p.login(cx).is_some_and(|l| l.read(cx).view().phase == Phase::SignedIn)).await;
    p.click_hit(cx, "login-done", false).await;
    let s1 = sid.clone();
    p.until(cx, "D19 the card now says '… is signed in again' with Retry / Restart session", move |p, cx| {
        let hits = p.ws.read(cx).roster.hits.borrow().clone();
        p.login(cx).is_none() && p.ws.read(cx).signed_out.get(&s1).is_some_and(|e| e.signed_in) && hits.contains_key("signed-out-retry")
    })
    .await;
    p.expect(cx, "D19 the fake login cleared the expired marker", move |_, _| !marker.exists());
    p.shot(cx, "p2-m6-signed-in-again.png").await;
    let clicked = p.click_hit(cx, "signed-out-retry", false).await;
    p.check("D19 click 'Retry'", clicked, "not painted");
    let s1 = sid.clone();
    p.until_long(cx, "D19 Retry sends the last prompt again; it works and the card goes", move |p, cx| {
        let ws = p.ws.read(cx);
        let replies = ws
            .thread
            .thread_items()
            .iter()
            .filter(|i| matches!(i, studio_core::thread::ThreadItem::Assistant { text, .. } if text.contains("xin chào – ⌘ 🚀")))
            .count();
        !ws.signed_out.contains_key(&s1) && replies >= 1
    })
    .await;
    p.ws_do(cx, |ws, _, _| ws.roster.probe_focus = None);
}
