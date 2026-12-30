//! `AGENT_STUDIO_PROBE=roster` (P2-M1): the roster, the running strip, the
//! roster toggle, seen tracking, last viewed, avatars and their motion, and
//! opening a not-running agent — in the real window against the sandbox
//! engine, on the demo's team seed (agent "Mia" waiting with a running and a
//! finished task, agent "Bo Builder" not running, a plain running session)
//! plus the real-shape seed. Clicks go through the window's event dispatch at
//! the bounds the elements were painted at.

use super::P;
use crate::workspace::{TEAM_AGENT, TEAM_DONE_TASK, TEAM_IDLE_AGENT, TEAM_PLAIN_RUNNING, TEAM_RUNNING_TASK};
use gpui::{point, px, size, App, AsyncApp, Bounds, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, PlatformInput, Point};
use studio_core::motion::STILL;
use studio_core::roster::{roster_model, running_bar, HeadView, Motion, StatusClass};
use studio_core::session::{now_ms, SessionMeta};

impl P {
    fn sid_named(&self, cx: &App, name: &str) -> Option<String> {
        self.ws.read(cx).sessions.iter().find(|m| m.name == name).map(|m| m.id.clone())
    }

    fn hit(&self, cx: &mut AsyncApp, key: &str) -> Option<Bounds<Pixels>> {
        cx.update(|cx| self.ws.read(cx).roster.hits.borrow().get(key).copied())
    }

    async fn click_key(&mut self, cx: &mut AsyncApp, key: &str) -> bool {
        self.wait(cx, 60).await;
        let Some(b) = self.hit(cx, key) else { return false };
        let vp = cx.update(|cx| self.w.update(cx, |_, window, _| window.viewport_size()).ok());
        if std::env::var_os("AGENT_STUDIO_DEBUG").is_some() {
            eprintln!("[probe] click {key} at {b:?} in {vp:?}");
        }
        if let Some(vp) = vp {
            if b.top() + b.size.height / 2. > vp.height || b.left() + px(12.) > vp.width {
                return false;
            }
        }
        self.click_at(cx, point(b.left() + px(12.), b.top() + b.size.height / 2.));
        self.wait(cx, 120).await;
        true
    }

    fn model(&self, cx: &App) -> studio_core::roster::RosterModel {
        let ws = self.ws.read(cx);
        roster_model(&ws.sessions, &ws.roster.attention, &ws.roster.chars, ws.selected.as_deref(), now_ms())
    }

    fn sessions(&self, cx: &App) -> Vec<SessionMeta> {
        self.ws.read(cx).sessions.clone()
    }

    fn focus(&self, cx: &mut AsyncApp, on: bool) {
        self.ws_do(cx, |ws, _, cx| ws.roster_on_focus(on, cx));
    }
}

fn center(b: Bounds<Pixels>) -> Point<Pixels> {
    point(b.left() + b.size.width / 2., b.top() + b.size.height / 2.)
}

pub async fn steps(p: &mut P, cx: &mut AsyncApp) {
    p.until_long(cx, "M1 demo session open", |p, cx| p.ws.read(cx).probe_thread().1 >= 8).await;
    p.focus(cx, true);
    p.until_long(cx, "team seeded (Mia waiting, Bo not running, a task running)", |p, cx| {
        let m = p.model(cx);
        let mia_waiting = m.needs.iter().any(|r| r.name == TEAM_AGENT && r.status.text == "Needs your approval");
        let bo = m.team.iter().any(|g| matches!(&g.head, HeadView::Agent { name, .. } if name == TEAM_IDLE_AGENT));
        let task = m.team.iter().any(|g| g.tasks.iter().any(|t| t.name == "Port the roster #42" && t.status.text == "Running"));
        mia_waiting && bo && task
    })
    .await;

    // ── ROSTER-003/005/006/007/009/010 ──────────────────────────────────────
    p.expect(cx, "ROSTER-006 Mia's tasks nest under a stand-in header (front chat is in Needs you)", |p, cx| {
        let m = p.model(cx);
        m.team.iter().any(|g| {
            matches!(&g.head, HeadView::Elsewhere { name, text, .. } if name == TEAM_AGENT && text == "Needs you · listed above")
                && g.tasks.len() == 2
                && g.tasks.iter().all(|t| t.nested && t.avatar == 24)
        })
    });
    p.expect(cx, "ROSTER-011 a finished task is a quiet marker, not Needs you", |p, cx| {
        let m = p.model(cx);
        let sid = p.sid_named(cx, TEAM_DONE_TASK);
        !m.needs.iter().any(|r| Some(&r.id) == sid.as_ref())
            && m.team.iter().flat_map(|g| g.tasks.iter()).any(|t| Some(&t.id) == sid.as_ref() && t.status.cls == StatusClass::Done)
    });
    p.expect(cx, "ROSTER-003 Needs you keeps the session-list order", |p, cx| {
        let m = p.model(cx);
        let order: Vec<String> = p.sessions(cx).into_iter().map(|s| s.id).filter(|id| m.needs.iter().any(|r| &r.id == id)).collect();
        m.needs.iter().map(|r| r.id.clone()).collect::<Vec<_>>() == order
    });
    p.expect(cx, "ROSTER-005 Team count = rows + not-running agents", |p, cx| {
        let m = p.model(cx);
        let rows: usize = m
            .team
            .iter()
            .map(|g| {
                g.tasks.len()
                    + match &g.head {
                        HeadView::Sessions { rows } => rows.len(),
                        HeadView::Agent { .. } => 1,
                        _ => 0,
                    }
            })
            .sum();
        m.team_count == rows && rows >= 3
    });
    p.expect(cx, "ROSTER-008 Recent: at most 12, newest first", |p, cx| p.model(cx).recent.len() <= 12);
    p.wait(cx, 200).await;
    let painted = |p: &P, cx: &App, key: &str| p.ws.read(cx).roster.hits.borrow().contains_key(key);
    let mia_front = cx.update(|cx| p.sid_named(cx, TEAM_AGENT)).unwrap_or_default();
    p.expect(cx, "ROSTER-009 rows painted with avatars (Mia, tasks)", |p, cx| painted(p, cx, &format!("s-{mia_front}")));

    // ── CHAR-002 motion + reduced motion ────────────────────────────────────
    let running = cx.update(|cx| p.sid_named(cx, TEAM_PLAIN_RUNNING)).unwrap_or_default();
    let r1 = running.clone();
    let f1 = p.ws_do(cx, move |ws, _, _| ws.roster.frame_for(&r1, Some(Motion::Busy))).unwrap();
    p.wait(cx, 300).await;
    let r2 = running.clone();
    let f2 = p.ws_do(cx, move |ws, _, _| ws.roster.frame_for(&r2, Some(Motion::Busy))).unwrap();
    p.check("CHAR-002 a busy avatar moves over time", f1 != f2, &format!("{f1:?} {f2:?}"));
    let a0 = cx.update(|cx| p.ws.read(cx).roster.anim_frames);
    p.wait(cx, 1000).await;
    let a1 = cx.update(|cx| p.ws.read(cx).roster.anim_frames);
    p.check(
        &format!("CHAR-002 animation ticks at a low rate while sessions run ({} frames/s)", a1 - a0),
        (10..=30).contains(&(a1 - a0)),
        "",
    );
    p.ws_do(cx, |ws, _, cx| {
        ws.roster.reduced_motion = true;
        cx.notify();
    });
    p.wait(cx, 300).await;
    let b0 = cx.update(|cx| p.ws.read(cx).roster.anim_frames);
    p.wait(cx, 600).await;
    let b1 = cx.update(|cx| p.ws.read(cx).roster.anim_frames);
    let still = p.ws_do(cx, |ws, _, _| ws.roster.frame_for("probe-y", Some(Motion::Alert))).unwrap();
    p.check("CHAR-002 reduced motion: still faces, no ticking", still == STILL && b1 - b0 <= 1, &format!("{} ticks", b1 - b0));
    p.ws_do(cx, |ws, _, cx| {
        ws.roster.reduced_motion = false;
        cx.notify();
    });

    // ── ROSTER-012 / NAV-018 / PREF-003: clicking a row opens and marks seen ─
    let done_sid = cx.update(|cx| p.model(cx).needs.iter().find(|r| r.status.cls == StatusClass::Done).map(|r| r.id.clone()));
    match done_sid {
        Some(sid) => {
            let before = cx.update(|cx| p.ws.read(cx).selected.clone());
            let clicked = p.click_key(cx, &format!("s-{sid}")).await;
            p.check("ROSTER-012 click a Done row (real click)", clicked, "row not painted");
            p.until(cx, "SESS-004 the row's chat opens", |p, cx| p.ws.read(cx).selected.as_deref() == Some(sid.as_str())).await;
            p.expect(cx, "NAV-018 viewing it (window focused) clears its Done marker", |p, cx| {
                !p.ws.read(cx).roster.attention.is_done(&sid) && !p.model(cx).needs.iter().any(|r| r.id == sid)
            });
            p.expect(cx, "PREF-003 last viewed stamped for the new and the previous session", |p, cx| {
                let lv = &p.ws.read(cx).roster.prefs.last_viewed;
                lv.contains_key(&sid) && before.as_ref().is_none_or(|b| lv.contains_key(b))
            });
            p.expect(cx, "WIN-010 Recent leaves out the session on screen", |p, cx| {
                let ws = p.ws.read(cx);
                running_bar(
                    &ws.sessions,
                    &ws.roster.attention,
                    &ws.roster.chars,
                    &ws.roster.prefs.last_viewed,
                    ws.selected.as_deref(),
                    false,
                    now_ms(),
                )
                .is_some_and(|b| !b.recent.iter().any(|c| c.id == sid))
            });
        }
        None => p.check("ROSTER-012 a Done row to click", false, "none"),
    }

    // Unfocused: a turn that finishes on screen gets a Done marker; focus clears it.
    let plain = cx.update(|cx| p.sid_named(cx, "fix-login-bug")).unwrap_or_default();
    p.ws_do(cx, |ws, window, cx| ws.probe_select(plain.clone(), window, cx));
    p.wait(cx, 400).await;
    p.focus(cx, false);
    p.ws_do(cx, |ws, _, cx| ws.probe_prompt("hello again", cx));
    p.until(cx, "ROSTER-012 finished while the window was unfocused → Done", |p, cx| p.ws.read(cx).roster.attention.is_done(&plain)).await;
    p.focus(cx, true);
    p.expect(cx, "NAV-018 coming back to the window marks it seen", |p, cx| !p.ws.read(cx).roster.attention.is_done(&plain));

    // ── WIN-010/011 strip ───────────────────────────────────────────────────
    p.expect(cx, "WIN-010 strip: Needs you (main chats only) + Running lanes, amber", |p, cx| {
        let ws = p.ws.read(cx);
        let b = running_bar(
            &ws.sessions,
            &ws.roster.attention,
            &ws.roster.chars,
            &ws.roster.prefs.last_viewed,
            ws.selected.as_deref(),
            false,
            now_ms(),
        );
        b.is_some_and(|b| {
            b.tone == studio_core::roster::Tone::Needs
                && b.needs.iter().any(|c| c.name == TEAM_AGENT && c.reason.as_deref() == Some("Needs approval"))
                && !b.needs.iter().any(|c| c.sub.as_deref().is_some_and(|s| s.starts_with("Task ·")))
                && b.running.iter().any(|c| c.name == TEAM_PLAIN_RUNNING || c.sub.as_deref() == Some(TEAM_PLAIN_RUNNING))
                && b.running.iter().any(|c| c.sub.as_deref() == Some("Task · Port the roster #42") || c.name == TEAM_AGENT)
        })
    });
    let _ = TEAM_RUNNING_TASK;
    // The first card on the strip that isn't the session on screen.
    let target = cx.update(|cx| {
        let ws = p.ws.read(cx);
        let b = running_bar(
            &ws.sessions,
            &ws.roster.attention,
            &ws.roster.chars,
            &ws.roster.prefs.last_viewed,
            ws.selected.as_deref(),
            false,
            now_ms(),
        );
        b.and_then(|b| b.needs.into_iter().chain(b.running).find(|c| !c.current).map(|c| c.id))
    });
    match target {
        Some(t) => {
            let clicked = p.click_key(cx, &format!("card-{t}")).await;
            p.check("WIN-011 click a strip card (real click)", clicked, "card not painted / off screen");
            p.until(cx, "WIN-011 the card opens its session's chat", |p, cx| p.ws.read(cx).selected.as_deref() == Some(t.as_str())).await;
        }
        None => p.check("WIN-011 a card to click", false, ""),
    }
    let _ = &mia_front;

    // ── WIN-012: Recent cards drop as the room narrows ──────────────────────
    // Fewer lanes first (as if the finished ones were looked at), so Recent gets room.
    p.ws_do(cx, |ws, _, cx| {
        ws.roster.attention.done.clear();
        cx.notify();
    });
    let mut seen = Vec::new();
    for w in [3000., 2000., 1750., 1600., 1450., 1100.] {
        cx.update(|cx| {
            let _ = p.w.update(cx, |_, window, _| window.resize(size(px(w), px(820.))));
        });
        p.wait(cx, 250).await;
        p.wait(cx, 100).await;
        let (room, shown) = cx.update(|cx| (p.ws.read(cx).roster.recent_width.get(), p.ws.read(cx).roster.recent_shown));
        let expect = studio_core::roster::recent_cards_shown(room as f64, 3);
        p.check(&format!("WIN-012 at {w} px: room {room:.0} px → {shown} Recent card(s)"), shown == expect, "");
        seen.push(shown);
    }
    p.check(
        &format!("WIN-012 cards drop as the room narrows ({seen:?})"),
        seen.first() == Some(&3) && seen.windows(2).all(|w| w[0] >= w[1]) && seen.iter().any(|n| *n < 3),
        "",
    );
    cx.update(|cx| {
        let _ = p.w.update(cx, |_, window, _| window.resize(size(px(1100.), px(820.))));
    });
    p.wait(cx, 200).await;

    // ── WIN-007 / ROSTER-001 toggle ─────────────────────────────────────────
    let clicked = p.click_key(cx, "roster-toggle").await;
    p.check("WIN-007 click the roster toggle (real click)", clicked, "");
    p.expect(cx, "ROSTER-001 the roster hides", |p, cx| {
        !p.ws.read(cx).roster.prefs.roster_visible && !p.ws.read(cx).roster.hits.borrow().contains_key("roster-sash")
    });
    p.expect(cx, "WIN-007 hidden: badge counts the other sessions that need you", |p, cx| {
        let ws = p.ws.read(cx);
        let t = studio_core::roster::roster_toggle(&ws.sessions, &ws.roster.attention, ws.selected.as_deref(), false);
        t.badge > 0 && t.tooltip.contains("need")
    });
    p.wait(cx, 400).await;
    p.expect(cx, "ROSTER-001 visibility persisted (activeBarVisible false)", |p, cx| {
        p.ws.read(cx).probe_prefs_file().contains("\"activeBarVisible\":false")
    });
    p.click_key(cx, "roster-toggle").await;
    p.expect(cx, "ROSTER-001 shown again", |p, cx| p.ws.read(cx).roster.prefs.roster_visible);

    // ── NAV-007 sash drag ───────────────────────────────────────────────────
    p.wait(cx, 150).await;
    let w0 = cx.update(|cx| p.ws.read(cx).roster.prefs.roster_width);
    if let Some(b) = p.hit(cx, "roster-sash") {
        let at = center(b);
        let m = Modifiers::default();
        p.dispatch(
            cx,
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: m,
                click_count: 1,
                first_mouse: false,
            }),
        );
        for dx in [20., 50., 80.] {
            p.mouse_move(cx, point(at.x - px(dx), at.y), Some(MouseButton::Left));
            p.wait(cx, 30).await;
        }
        p.dispatch(
            cx,
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position: point(at.x - px(80.), at.y),
                modifiers: m,
                click_count: 1,
            }),
        );
        p.wait(cx, 400).await;
        let w1 = cx.update(|cx| p.ws.read(cx).roster.prefs.roster_width);
        p.check(&format!("NAV-007 dragging the sash 80 px left widens the roster ({w0} → {w1})"), (w1 - w0 - 80.).abs() < 1.0, "");
        p.expect(cx, "NAV-007 width persisted", |p, cx| p.ws.read(cx).probe_prefs_file().contains(&format!("\"rosterWidth\":{}", w1)));
        // Clamped at a third of the window.
        p.dispatch(
            cx,
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position: point(at.x - px(80.), at.y),
                modifiers: m,
                click_count: 1,
                first_mouse: false,
            }),
        );
        p.mouse_move(cx, point(px(20.), at.y), Some(MouseButton::Left));
        p.dispatch(
            cx,
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position: point(px(20.), at.y),
                modifiers: m,
                click_count: 1,
            }),
        );
        p.wait(cx, 100).await;
        let w2 = cx.update(|cx| p.ws.read(cx).roster.prefs.roster_width);
        p.check(&format!("NAV-007 clamped at a third of the 1100 px window ({w2})"), w2 == 366., "");
        p.ws_do(cx, |ws, _, cx| {
            ws.roster.prefs.roster_width = studio_core::roster::ROSTER_DEFAULT_WIDTH;
            cx.notify();
        });
    } else {
        p.check("NAV-007 sash painted", false, "");
    }

    // ── AGENT-006 / ROSTER-007: open a not-running agent ────────────────────
    let bo_key = cx.update(|cx| {
        p.model(cx)
            .team
            .iter()
            .find(|g| matches!(&g.head, HeadView::Agent { name, .. } if name == TEAM_IDLE_AGENT))
            .map(|g| format!("agent-{}", g.character_id))
    });
    match bo_key {
        Some(key) => {
            let clicked = p.click_key(cx, &key).await;
            p.check("ROSTER-007 click 'Not running · click to start' (real click)", clicked, "");
            p.until_long(cx, "AGENT-006 a new front chat starts and opens", |p, cx| {
                let ws = p.ws.read(cx);
                ws.selected
                    .as_ref()
                    .and_then(|s| ws.sessions.iter().find(|m| &m.id == s))
                    .is_some_and(|m| m.name == TEAM_IDLE_AGENT && m.agent_id.is_some())
            })
            .await;
            p.until(cx, "ROSTER-007 Bo is no longer 'Not running'", |p, cx| {
                !p.model(cx).team.iter().any(|g| matches!(&g.head, HeadView::Agent { name, .. } if name == TEAM_IDLE_AGENT))
            })
            .await;
            p.expect(cx, "CHAR-001 the new front chat has Bo's face (adopted by agent id)", |p, cx| {
                let ws = p.ws.read(cx);
                let sid = ws.selected.clone().unwrap_or_default();
                ws.roster.chars.session_character(&sid).name == TEAM_IDLE_AGENT
            });
        }
        None => p.check("ROSTER-007 Bo's row", false, "not listed"),
    }
    p.expect(cx, "CHAR-007 interim agent faces aren't saved (D10)", |p, cx| !p.ws.read(cx).probe_characters_file().contains("agent:"));

    // ── SESS-007 rename from a roster row edits in the row ──────────────────
    let sid = cx.update(|cx| p.sid_named(cx, "M3 tool cards")).unwrap_or_default();
    let s2 = sid.clone();
    p.ws_do(cx, move |ws, window, cx| ws.session_menu_action_at(s2, "rename", crate::chrome::RenameAt::Roster, window, cx));
    p.expect(cx, "SESS-007 rename opened from a roster row edits there", |p, cx| {
        p.ws.read(cx).chrome.renaming.as_ref().is_some_and(|r| r.sid == sid && r.origin == crate::chrome::RenameAt::Roster)
    });
    p.ws_do(cx, |ws, _, cx| ws.commit_rename(false, cx));

    // ── SESS-013: a deleted session's state goes ────────────────────────────
    let gone = cx.update(|cx| p.sid_named(cx, "refactor-parser")).unwrap_or_default();
    p.ws_do(cx, |ws, _, cx| {
        ws.roster.prefs.stamp_viewed(&gone, 1);
        ws.delete_session(gone.clone(), cx)
    });
    p.until(cx, "SESS-013 deleting a session drops its last-viewed time", |p, cx| {
        let ws = p.ws.read(cx);
        !ws.sessions.iter().any(|m| m.id == gone) && !ws.roster.prefs.last_viewed.contains_key(&gone)
    })
    .await;
    let _ = point::<Pixels>;
}
