//! `AGENT_STUDIO_PROBE=theme` (P2-M6): the colour theme — the demo's
//! Electron export brings Dark Modern (THEME-002 import), the activity bar's
//! sun/moon button opens the menu (real click), Light Modern / Dark Modern /
//! System re-theme live (palette, gpui-component's mode, the stored file), a
//! re-import keeps the Rust app's choice — and the notifications: a
//! Vietnamese-named session finishing and waiting while the window is
//! unfocused (recorded, never sent to the OS in the sandbox), nothing while
//! focused, a click opening the session and dismissing the rest, focus
//! dismissing them, the dock badge following the needs-you count (snoozed
//! excluded), and the prune gate (PREF-004). AGENT_STUDIO_PROBE_SHOTS=<dir>
//! saves every view in both themes (docs/p2-m6-*.png).

use super::P;
use crate::workspace::Msg;
use engine_client::hub::EngineStatus;
use gpui::{App, AsyncApp, WindowAppearance};

const VI: &str = "Sửa lỗi đăng nhập – ⌘K 🚀";
const ACCOUNT: &str = "Thảo – ⌘ 🌙";

impl P {
    fn theme_id(&self) -> &'static str {
        ui::theme::current_id()
    }

    fn theme_menu(&self, cx: &App) -> Option<Vec<String>> {
        let ws = self.ws.read(cx);
        let m = ws.chrome.menu.as_ref().filter(|m| m.tag == "theme")?;
        Some(m.menu.read(cx).labels())
    }

    fn stored_theme(&self, cx: &App) -> Option<String> {
        crate::theme_ctl::read_choice(self.ws.read(cx).import.data_dir.as_deref())
    }

    /// The window gaining / losing focus (what `observe_window_activation` reports).
    fn set_focus(&self, cx: &mut AsyncApp, on: bool) {
        self.ws_do(cx, move |ws, _, cx| {
            ws.roster.probe_focus = Some(on);
            ws.roster_on_focus(on, cx)
        });
    }

    fn posted(&self, cx: &App) -> Vec<crate::notifications::Posted> {
        self.ws.read(cx).notify.posted.clone()
    }

    async fn bg<R: Send + 'static>(&self, cx: &mut AsyncApp, f: impl FnOnce(engine_client::Client) -> R + Send + 'static) -> R {
        let c = cx.update(|cx| self.ws.read(cx).client.clone());
        cx.background_executor().spawn(async move { f(c) }).await
    }

    /// Every view drawn so far, in the current theme.
    async fn view_shots(&mut self, cx: &mut AsyncApp, suffix: &str, account: &engine_client::api::ClaudeAccount) {
        if std::env::var_os("AGENT_STUDIO_PROBE_SHOTS").is_none() {
            return;
        }
        let shot = |n: &str| format!("p2-m6-{suffix}-{n}.png");
        // Chat (markdown, code, table) with the status bar.
        let m1 = cx.update(|cx| self.named_sid(cx, "M1 thread demo"));
        if let Some(s) = m1.clone() {
            self.ws_do(cx, move |ws, w, cx| ws.select(s, w, cx));
        }
        self.wait(cx, 600).await;
        self.shot(cx, &shot("chat")).await;
        // Tool cards, expanded.
        if let Some(s) = cx.update(|cx| self.named_sid(cx, "M3 tool cards")) {
            self.ws_do(cx, move |ws, w, cx| ws.select(s, w, cx));
            self.wait(cx, 600).await;
            for _ in 0..4 {
                self.ws_do(cx, |ws, _, cx| ws.demo_expand(cx));
                self.wait(cx, 200).await;
            }
            self.shot(cx, &shot("cards")).await;
        }
        // The board.
        self.ws_do(cx, |ws, w, cx| ws.toggle_board(w, cx));
        self.wait(cx, 500).await;
        self.shot(cx, &shot("board")).await;
        self.ws_do(cx, |ws, w, cx| ws.close_board(w, cx));
        // A dialog (New Agent) and the theme menu.
        self.ws_do(cx, |ws, w, cx| ws.open_new_agent(w, cx));
        self.wait(cx, 500).await;
        self.shot(cx, &shot("dialog")).await;
        self.ws_do(cx, |ws, _, cx| {
            ws.chrome.agent_dialog = None;
            cx.notify()
        });
        // The sign-in dialog's terminal pane (the sandbox's fake login).
        let a = account.clone();
        self.ws_do(cx, move |ws, w, cx| ws.open_login(a, w, cx));
        self.wait(cx, 2500).await;
        self.shot(cx, &shot("sign-in")).await;
        self.ws_do(cx, |ws, _, cx| {
            ws.chrome.login = None;
            cx.notify()
        });
        // The status bar's usage popover.
        self.ws_do(cx, |ws, _, cx| ws.toggle_usage_popover(cx));
        self.wait(cx, 500).await;
        self.shot(cx, &shot("status-popover")).await;
        self.ws_do(cx, |ws, _, cx| ws.toggle_usage_popover(cx));
        if let Some(s) = m1 {
            self.ws_do(cx, move |ws, w, cx| ws.select(s, w, cx));
        }
        self.wait(cx, 300).await;
    }
}

pub async fn steps(p: &mut P, cx: &mut AsyncApp) {
    p.until_long(cx, "demo seeded (M1 demo session open)", |p, cx| p.ws.read(cx).probe_thread().1 >= 8).await;
    cx.update(|cx| {
        let _ = p.w.update(cx, |_, window, _| window.resize(gpui::size(gpui::px(1300.), gpui::px(860.))));
    });

    // ── THEME-002: the Electron import brings its theme ─────────────────────
    p.until_long(cx, "THEME-002 the demo's Electron export brings Dark Modern (no own choice yet)", |p, cx| {
        p.ws.read(cx).theme.choice.as_deref() == Some("dark-modern") && p.theme_id() == "dark-modern"
    })
    .await;
    p.expect(cx, "THEME-003 Dark Modern's colours: editor #1f1f1f, side bar #181818, foreground #cccccc", |_, _| {
        let pl = ui::theme::palette();
        pl.dark && (pl.bg, pl.panel, pl.text) == (0x1f1f1f, 0x181818, 0xcccccc)
    });
    p.expect(cx, "THEME-001 gpui-component (composer, inputs) is in dark mode", |_, cx| gpui_component::Theme::global(cx).is_dark());

    let account = p.bg(cx, |c| c.create_account(ACCOUNT).map_err(|e| e.message)).await;
    let Ok(account) = account else {
        p.check("sandbox account for the sign-in screenshots", false, &format!("{account:?}"));
        return;
    };
    p.view_shots(cx, "dark", &account).await;

    // ── THEME-001: the menu from the activity bar (real click) ──────────────
    let clicked = p.click_hit(cx, "theme-button", false).await;
    p.check("THEME-001 the sun/moon button is painted in the activity bar and takes a click", clicked, "not painted");
    p.until(cx, "THEME-001 the menu lists Light Modern, Dark Modern ✓, —, System", |p, cx| {
        p.theme_menu(cx).as_deref()
            == Some(&["Light Modern".to_string(), "Dark Modern ✓".into(), "—".into(), "System (Light / Dark Modern)".into()][..])
    })
    .await;
    p.shot(cx, "p2-m6-dark-theme-menu.png").await;
    let chose = p.choose_menu(cx, "light-modern");
    p.check("THEME-001 choose Light Modern", chose, "menu item missing");
    p.wait(cx, 150).await;
    p.expect(cx, "THEME-001 the whole UI re-themes live: Light Modern palette (#ffffff / #f8f8f8 / #3b3b3b)", |_, _| {
        let pl = ui::theme::palette();
        !pl.dark && (pl.bg, pl.panel, pl.text) == (0xffffff, 0xf8f8f8, 0x3b3b3b)
    });
    p.expect(cx, "THEME-001 gpui-component switched to light mode", |_, cx| !gpui_component::Theme::global(cx).is_dark());
    p.expect(cx, "THEME-003 code colours from Light Modern's tokenColors (keyword #af00db)", |_, _| ui::theme::SYN().keyword == 0xaf00db);
    p.expect(cx, "THEME-002 the choice is saved (studio.colorTheme.json = \"light-modern\")", |p, cx| {
        p.stored_theme(cx).as_deref() == Some("light-modern")
    });
    p.expect(cx, "THEME-001 the menu closed", |p, cx| p.theme_menu(cx).is_none());
    let _ = p.click_hit(cx, "theme-button", false).await;
    p.until(cx, "THEME-001 reopened: ✓ on Light Modern", |p, cx| {
        p.theme_menu(cx).is_some_and(|l| l.first().map(String::as_str) == Some("Light Modern ✓"))
    })
    .await;
    p.shot(cx, "p2-m6-light-theme-menu.png").await;
    p.key(cx, "escape");
    p.ws_do(cx, |ws, _, cx| {
        ws.chrome.menu = None;
        cx.notify()
    });
    p.view_shots(cx, "light", &account).await;

    // ── System (Rust-only): follows the OS appearance ───────────────────────
    p.ws_do(cx, |ws, _, cx| ws.choose_theme(studio_core::theme::SYSTEM_ID, cx));
    p.ws_do(cx, |ws, _, cx| ws.theme_on_appearance(WindowAppearance::Dark, cx));
    p.expect(cx, "System + OS dark → Dark Modern", |p, _| p.theme_id() == "dark-modern");
    p.ws_do(cx, |ws, _, cx| ws.theme_on_appearance(WindowAppearance::VibrantLight, cx));
    p.expect(cx, "System + OS light → Light Modern", |p, _| p.theme_id() == "light-modern");
    p.expect(cx, "System is stored as \"system\" and read back on start", |p, cx| {
        let dir = p.ws.read(cx).import.data_dir.clone();
        p.stored_theme(cx).as_deref() == Some("system")
            && crate::theme_ctl::ThemeCtl::load(dir.as_deref(), true).manifest().id == "dark-modern"
    });
    p.ws_do(cx, |ws, _, cx| ws.choose_theme("dark-modern", cx));
    p.ws_do(cx, |ws, _, cx| ws.theme_on_appearance(WindowAppearance::Light, cx));
    p.expect(cx, "a fixed choice ignores the OS appearance", |p, _| p.theme_id() == "dark-modern");
    p.ws_do(cx, |ws, _, cx| ws.choose_theme("light-modern", cx));
    // A re-import (any Electron change) must not undo the Rust app's choice.
    p.ws_do(cx, |ws, _, cx| ws.electron_check(true, cx));
    p.wait(cx, 200).await;
    p.expect(cx, "THEME-002 a forced re-import keeps the Rust app's choice (Electron still says dark-modern)", |p, cx| {
        p.stored_theme(cx).as_deref() == Some("light-modern") && p.theme_id() == "light-modern"
    });

    // ── NOTIF-001…005 / SESS-014 ────────────────────────────────────────────
    p.expect(cx, "the sandbox never reaches the OS (notifications and badge recorded only)", |p, cx| !p.ws.read(cx).notify.system);
    let cwd = cx.update(|cx| p.ws.read(cx).sessions.first().map(|m| m.cwd.clone())).unwrap_or_default();
    let made = p.bg(cx, move |c| c.create_session(&cwd, Some(VI)).map(|m| m.id).map_err(|e| e.message)).await;
    let Ok(sid) = made else {
        p.check("a Vietnamese-named session", false, &format!("{made:?}"));
        return;
    };
    p.until_long(cx, "the new session is listed", |p, cx| p.ws.read(cx).sessions.iter().any(|m| m.id == sid)).await;
    p.expect(cx, "no turn has run yet (no status)", |p, cx| {
        p.ws.read(cx).sessions.iter().any(|m| m.id == sid && m.claude_status.as_deref().is_none_or(|s| s == "idle"))
    });
    let n0 = cx.update(|cx| p.posted(cx).len());
    p.set_focus(cx, true);
    let s1 = sid.clone();
    let _ = p.bg(cx, move |c| c.prompt_text(&s1, "xin chào").ok()).await;
    // The fake adapter echoes in well under a second.
    p.wait(cx, 2000).await;
    let s1 = sid.clone();
    p.expect(cx, "the focused turn finished", move |p, cx| {
        p.ws.read(cx).sessions.iter().any(|m| m.id == s1 && m.claude_status.as_deref() == Some("idle"))
    });
    p.expect(cx, "NOTIF-001 / SESS-014 step 3: nothing while the window is focused", move |p, cx| p.posted(cx).len() == n0);

    p.set_focus(cx, false);
    let s1 = sid.clone();
    let _ = p.bg(cx, move |c| c.prompt_text(&s1, "lần nữa – ⌘").ok()).await;
    let s1 = sid.clone();
    p.until_long(cx, "NOTIF-001 unfocused: '<session name>' / 'Finished responding.' (Vietnamese title intact)", move |p, cx| {
        p.posted(cx).iter().skip(n0).any(|n| n.sid == s1 && n.title == VI && n.body == "Finished responding.")
    })
    .await;
    let s1 = sid.clone();
    let _ = p.bg(cx, move |c| c.prompt_text(&s1, "permission").ok()).await;
    let s1 = sid.clone();
    p.until_long(cx, "NOTIF-002 a permission prompt: 'Waiting for your input.'", move |p, cx| {
        p.posted(cx).iter().skip(n0).any(|n| n.sid == s1 && n.body == "Waiting for your input.")
    })
    .await;
    p.expect(cx, "exactly one notification per transition (2 so far)", move |p, cx| p.posted(cx).len() == n0 + 2);
    p.expect(cx, "both are outstanding", |p, cx| p.ws.read(cx).notify.outstanding.tags().len() == 2);

    // ROSTER-014 / NOTIF-005: the badge follows the needs-you count.
    p.wait(cx, 200).await;
    p.expect(cx, "ROSTER-014 / NOTIF-005 the dock badge (recorded) = the board button's count", |p, cx| {
        let ws = p.ws.read(cx);
        ws.notify.badge == Some(ws.needs_count()) && ws.needs_count() > 0
    });
    let before = cx.update(|cx| p.ws.read(cx).needs_count());
    let s1 = sid.clone();
    p.ws_do(cx, move |ws, _, cx| {
        ws.roster.attention.snooze(&s1);
        cx.notify()
    });
    p.wait(cx, 200).await;
    p.expect(cx, "NOTIF-005 step 3: snoozing the waiting prompt drops the badge by one", move |p, cx| {
        p.ws.read(cx).notify.badge == Some(before - 1)
    });
    p.expect(cx, "the badge isn't put on the dock in the sandbox", |p, cx| !p.ws.read(cx).notify.badge_supported);

    // NOTIF-003: a click dismisses all and opens the session (NAV-017).
    let first = cx.update(|cx| p.posted(cx).iter().skip(n0).find(|n| n.sid == sid).map(|n| n.tag.clone())).unwrap_or_default();
    p.ws_do(cx, |ws, w, cx| ws.toggle_board(w, cx));
    let tag = first.clone();
    p.ws_do(cx, move |ws, w, cx| ws.notification_clicked(&tag, w, cx));
    let s1 = sid.clone();
    p.until(cx, "NOTIF-003 / NAV-017 the click opens that session's chat (board closed)", move |p, cx| {
        let ws = p.ws.read(cx);
        ws.selected.as_deref() == Some(s1.as_str()) && !ws.board.open
    })
    .await;
    p.expect(cx, "NOTIF-003 every outstanding notification is dismissed", move |p, cx| {
        let ws = p.ws.read(cx);
        ws.notify.outstanding.tags().is_empty() && ws.notify.dismissed.len() >= 2 && ws.notify.dismissed.contains(&first)
    });

    p.expect(cx, "NOTIF-003 the click asked for the window (activate + restore)", |p, cx| p.ws.read(cx).notify.activations == 1);

    // NOTIF-004: focus dismisses them. (Cancelling the prompt resumes the
    // turn — waiting → working → idle — so it may notify "done" itself.)
    p.set_focus(cx, false);
    let s1 = sid.clone();
    let _ = p.bg(cx, move |c| c.cancel(&s1).ok()).await;
    let s1 = sid.clone();
    p.until_long(cx, "the prompt is cancelled (idle again)", move |p, cx| {
        p.ws.read(cx).sessions.iter().any(|m| m.id == s1 && m.claude_status.as_deref() == Some("idle"))
    })
    .await;
    p.wait(cx, 500).await;
    let n1 = cx.update(|cx| p.posted(cx).len());
    p.expect(cx, "a cancelled prompt sends no 'waiting' again", move |p, cx| {
        p.posted(cx).iter().skip(n0 + 2).all(|n| n.body == "Finished responding.")
    });
    let s1 = sid.clone();
    let _ = p.bg(cx, move |c| c.prompt_text(&s1, "🚀 một lần nữa").ok()).await;
    p.until_long(cx, "another finish while away", move |p, cx| p.posted(cx).len() == n1 + 1).await;
    p.set_focus(cx, true);
    p.expect(cx, "NOTIF-004 coming back to the window dismisses every notification", |p, cx| {
        let ws = p.ws.read(cx);
        ws.notify.outstanding.tags().is_empty() && ws.notify.posted.last().is_some_and(|n| ws.notify.dismissed.contains(&n.tag))
    });
    p.ws_do(cx, |ws, _, _| ws.roster.probe_focus = None);

    // ── PREF-004: the prune gate ────────────────────────────────────────────
    let s1 = sid.clone();
    p.ws_do(cx, move |ws, _, cx| {
        if !ws.roster.prefs.is_pinned(&s1) {
            ws.roster.prefs.toggle_pin(&s1);
        }
        cx.notify()
    });
    p.ws_do(cx, |ws, _, _| ws.engine_status = EngineStatus::Reconnecting);
    p.expect(cx, "PREF-004 no pruning while the connection is down", |p, cx| !p.ws.read(cx).may_prune());
    let s1 = sid.clone();
    p.ws_do(cx, move |ws, _, _| {
        let rest: Vec<_> = ws.sessions.iter().filter(|m| m.id != s1).cloned().collect();
        let _ = ws.tx.unbounded_send(Msg::Sessions(rest));
    });
    p.wait(cx, 300).await;
    let s1 = sid.clone();
    p.expect(cx, "PREF-004 a list without the session, connection down: its pin stays", move |p, cx| {
        p.ws.read(cx).roster.prefs.is_pinned(&s1)
    });
    p.ws_do(cx, |ws, _, _| ws.engine_status = EngineStatus::Connected);
    let s1 = sid.clone();
    let _ = p.bg(cx, move |c| c.kill(&s1).ok()).await;
    let s1 = sid.clone();
    p.until_long(cx, "PREF-004 step 2: deleting the session (all connected) drops its pin and last-viewed time", move |p, cx| {
        let ws = p.ws.read(cx);
        !ws.sessions.iter().any(|m| m.id == s1) && !ws.roster.prefs.is_pinned(&s1) && !ws.roster.prefs.last_viewed.contains_key(&s1)
    })
    .await;
}
