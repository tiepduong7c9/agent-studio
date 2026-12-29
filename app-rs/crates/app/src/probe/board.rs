//! `AGENT_STUDIO_PROBE=board` (P2-M4): the frameless title bar and the
//! activity bar (WIN-001…003, NAV-002), the board (BOARD-001…013: columns,
//! ordering, idle collapse, filters, search with captures, Review /
//! Later, the pinned strip with "+N more" and an offline pin, card badge fit),
//! pins and unread from the title bar and the session menu (WIN-006,
//! SESS-006, COMP-008, PREF-002), the roster's "Open the board" (ROSTER-002),
//! the palette (NAV-011/012) and the switcher (NAV-013) from their
//! shortcuts with the caret in the composer (NAV-014). Real clicks and keys
//! wherever a person would use them. AGENT_STUDIO_PROBE_SHOTS=<dir> saves
//! screenshots.

use super::P;
use gpui::{point, px, App, AsyncApp, Bounds, Pixels};
use studio_core::board::{Capture, Filter, PinnedMeta};
use studio_core::session::Lane;

const OFFLINE_PIN: &str = "offline-pin-id";
const OFFLINE_HOST: &str = "tiep@agent-vm1";
const VIET: &str = "Sửa lỗi đăng nhập";

impl P {
    fn board_open(&self, cx: &App) -> bool {
        self.ws.read(cx).board.open
    }

    pub(super) fn bmodel(&self, cx: &App) -> Option<studio_core::board::BoardModel> {
        self.ws.read(cx).board.last.clone()
    }

    pub(super) fn drawn(&self, cx: &App) -> Vec<String> {
        self.ws.read(cx).board.drawn.get("local").cloned().unwrap_or_default()
    }

    pub(super) fn mod_key(&self, k: &str) -> String {
        if cfg!(target_os = "macos") {
            format!("cmd-{k}")
        } else {
            format!("ctrl-{k}")
        }
    }

    fn palette_rows(&self, cx: &App) -> Vec<String> {
        self.ws.read(cx).chrome.palette.as_ref().map(|p| p.read(cx).probe_rows(cx).into_iter().map(|r| r.0).collect()).unwrap_or_default()
    }

    pub(super) fn switcher_ids(&self, cx: &App) -> Option<Vec<String>> {
        self.ws.read(cx).chrome.switcher.as_ref().map(|(s, _)| s.read(cx).model(cx).results.into_iter().map(|r| r.id).collect())
    }

    /// Scroll the board's local column until `key` is in view, then click it.
    async fn click_board(&mut self, cx: &mut AsyncApp, key: &str, right: bool) -> bool {
        let vp = cx.update(|cx| self.w.update(cx, |_, window, _| window.viewport_size()).ok());
        for _ in 0..30 {
            let Some(b) = self.hit_rect(cx, key) else { return false };
            let Some(vp) = vp else { break };
            // Visible = above the column footer ("+ New session on …", ~44 px) and
            // the status bar (22 px), which cover the bottom of the card list.
            if b.bottom() < vp.height - px(44. + crate::usage::STATUS_H) {
                break;
            }
            // Over the card list (mid-window), not the column footer above the status bar.
            self.wheel(cx, point(b.left() + px(20.), vp.height / 2.), -150.).await;
            self.wait(cx, 60).await;
        }
        self.click_hit(cx, key, right).await
    }

    fn hit_of(&self, cx: &mut AsyncApp, key: &str) -> Option<Bounds<Pixels>> {
        self.hit_rect(cx, key)
    }
}

pub async fn steps(p: &mut P, cx: &mut AsyncApp) {
    p.until_long(cx, "demo seeded (M1 demo session open)", |p, cx| p.ws.read(cx).probe_thread().1 >= 8).await;
    p.until(cx, "the real-shape sessions are listed", |p, cx| {
        p.ws.read(cx).sessions.iter().filter(|m| m.name.starts_with(VIET)).count() >= 4
    })
    .await;
    // Wait until every real-shape turn has finished (each lands in "done"):
    // one finishing after the clear below would become a new needs-you card,
    // grow the column past the window and move the cards under later clicks
    // (the cause of the earlier "Later click missed" flake).
    for _ in 0..600 {
        let finished = cx.update(|cx| {
            let ws = p.ws.read(cx);
            let seed: Vec<&engine_client::SessionMeta> = ws
                .sessions
                .iter()
                .filter(|m| m.name == crate::workspace::REAL_SHAPE_SESSION || crate::workspace::is_real_shape_name(&m.name))
                .collect();
            seed.len() > crate::workspace::REAL_SHAPE_COUNT && seed.iter().all(|m| ws.roster.attention.done.contains_key(&m.id))
        });
        if finished {
            break;
        }
        p.wait(cx, 100).await;
    }
    p.until(cx, "the real-shape seed's turns have all finished", |p, cx| {
        let ws = p.ws.read(cx);
        ws.sessions
            .iter()
            .filter(|m| m.name == crate::workspace::REAL_SHAPE_SESSION || crate::workspace::is_real_shape_name(&m.name))
            .all(|m| ws.roster.attention.done.contains_key(&m.id))
    })
    .await;
    // They finished while nobody watched: say they were looked at, so most
    // cards are idle (BOARD-004's collapse).
    p.ws_do(cx, |ws, _, cx| {
        ws.roster_on_focus(true, cx);
        ws.roster.attention.done.clear();
        cx.notify();
    });
    p.wait(cx, 300).await;

    // WIN-001…003, NAV-002: the frameless bar and the activity bar.
    let vp = cx.update(|cx| p.w.update(cx, |_, window, _| window.viewport_size()).ok());
    p.check("WIN-001 the window is at least 800×500", vp.is_some_and(|s| s.width >= px(800.) && s.height >= px(500.)), &format!("{vp:?}"));
    let bar = p.hit_of(cx, "session-pill");
    p.check(
        "WIN-003 the session pill sits in the 44 px title bar",
        bar.is_some_and(|b| b.top() >= px(0.) && b.bottom() <= px(44.)),
        &format!("{bar:?}"),
    );
    let n = cx.update(|cx| p.ws.read(cx).needs_count());
    p.expect(cx, "NAV-002 the board button's badge counts the sessions needing you", move |p, cx| {
        n > 0 && p.ws.read(cx).needs_count() == n && studio_core::board::board_button_title(false, n).ends_with("need you")
    });
    p.check("NAV-002 the gear sits in the activity bar", p.hit_of(cx, "gear").is_some_and(|b| b.left() < px(48.)), "");
    let clicked = p.click_hit(cx, "gear", false).await;
    p.until(cx, "NAV-004 the gear opens its menu (New Agent… … About)", move |p, cx| {
        clicked && p.menu_labels_now(cx).first().map(String::as_str) == Some("New Agent…")
    })
    .await;
    p.ws_do(cx, |ws, _, cx| {
        ws.chrome.menu = None;
        cx.notify();
    });

    // WIN-005 / NAV-013: a real click on the pill opens the switcher.
    let clicked = p.click_hit(cx, "session-pill", false).await;
    p.until(cx, "WIN-005 a click on the pill opens the session switcher", move |p, cx| clicked && p.switcher_ids(cx).is_some()).await;
    p.key(cx, "escape");
    p.until(cx, "NAV-013 Escape closes the switcher", |p, cx| p.switcher_ids(cx).is_none()).await;

    // NAV-014 + BOARD-001: Mod+Space from the composer opens the board.
    p.ws_do(cx, |ws, window, cx| ws.composer_focus(window, cx));
    p.key(cx, &p.mod_key("space"));
    p.until(cx, "NAV-014 Mod+Space in the composer opens the board", |p, cx| p.board_open(cx) && p.bmodel(cx).is_some()).await;
    p.expect(cx, "NAV-014 Mod+Space typed nothing into the composer", |p, cx| p.text(cx).is_empty());
    p.check(
        "WIN-008 board title bar: search and '+ New'",
        p.hit_of(cx, "board-search").is_some() && p.hit_of(cx, "board-new").is_some(),
        "",
    );
    p.expect(cx, "NAV-001 the roster hides while the board is open", |p, cx| p.hit_rect_now(cx, "roster-sash").is_none());
    p.shot(cx, "p2-m4-board.png").await;

    // BOARD-002/003/006: one column for this machine, urgency order, texts.
    p.expect(cx, "BOARD-002 one column 'local' with a summary of its lanes", |p, cx| {
        p.bmodel(cx).is_some_and(|m| m.columns.len() == 1 && m.columns[0].label == "local" && m.columns[0].summary.contains("needs you"))
    });
    p.expect(cx, "BOARD-003 cards in lane order (needs, running, scheduled, idle)", |p, cx| {
        let Some(m) = p.bmodel(cx) else { return false };
        let ranks: Vec<u8> = m.columns[0]
            .cards
            .iter()
            .map(|c| match c.lane {
                Lane::Needs => 0,
                Lane::Running => 1,
                Lane::Scheduled => 2,
                Lane::Idle => 3,
            })
            .collect();
        ranks.windows(2).all(|w| w[0] <= w[1])
    });
    p.expect(cx, "BOARD-006 waiting cards read 'Waiting for your approval', running 'Running · turn in progress'", |p, cx| {
        let Some(m) = p.bmodel(cx) else { return false };
        let texts: Vec<String> = m.columns[0].cards.iter().filter_map(|c| c.status.as_ref().map(|s| s.text.clone())).collect();
        texts.iter().any(|t| t == "Waiting for your approval") && texts.iter().any(|t| t == "Running · turn in progress")
    });

    // BOARD-004: idle cards collapse behind "Show N more idle".
    p.expect(cx, "BOARD-004 idle cards shown: max(3, 5 − active)", |p, cx| {
        let Some(m) = p.bmodel(cx) else { return false };
        let col = &m.columns[0];
        let idle = col.cards.iter().filter(|c| c.lane == Lane::Idle).count();
        let active = col.cards.len() - idle;
        let idle_drawn = p.drawn(cx).iter().filter(|id| col.cards.iter().any(|c| &c.id == *id && c.lane == Lane::Idle)).count();
        idle > 5 && idle_drawn == 3.max(5usize.saturating_sub(active)).min(idle)
    });
    let clicked = p.click_board(cx, "col-more-local", false).await;
    p.until(cx, "BOARD-004 'Show N more idle' shows them all", move |p, cx| {
        clicked && p.bmodel(cx).is_some_and(|m| p.drawn(cx).len() == m.columns[0].cards.len())
    })
    .await;
    let clicked = p.click_board(cx, "col-less-local", false).await;
    p.until(cx, "BOARD-004 'Show less' collapses them again", move |p, cx| {
        clicked && p.bmodel(cx).is_some_and(|m| p.drawn(cx).len() < m.columns[0].cards.len())
    })
    .await;

    // BOARD-009: search by title (Vietnamese), tag name, captured PR; Escape twice.
    p.type_text(cx, "đăng nhập");
    p.until(cx, "BOARD-009 search by a Vietnamese title fragment", |p, cx| {
        p.bmodel(cx).is_some_and(|m| {
            !m.columns[0].cards.is_empty() && m.columns[0].cards.iter().all(|c| c.tooltip.to_lowercase().contains("đăng nhập"))
        })
    })
    .await;
    p.key(cx, "escape");
    p.until(cx, "BOARD-001 first Escape clears the search", |p, cx| p.board_open(cx) && p.ws.read(cx).board.query.is_empty()).await;
    p.type_text(cx, "zzzz-không");
    p.until(cx, "BOARD-008/009 no matches → 'No matches'", |p, cx| {
        p.bmodel(cx).is_some_and(|m| m.columns[0].cards.is_empty() && m.columns[0].empty_text == Some("No matches"))
    })
    .await;
    p.key(cx, "escape");
    p.key(cx, "escape");
    p.until(cx, "BOARD-001 second Escape closes the board", |p, cx| !p.board_open(cx)).await;

    // Captures (put straight into the capture store) and the imported "bug" tag (ignored, D21).
    let Some(plain) = cx.update(|cx| p.named_sid(cx, crate::workspace::TEAM_PLAIN_RUNNING)) else {
        p.check("the demo's plain running session", false, "");
        return;
    };
    let Some(viet) = cx.update(|cx| p.ws.read(cx).sessions.iter().find(|m| m.name.starts_with(VIET)).map(|m| m.id.clone())) else {
        p.check("a Vietnamese real-shape session", false, "");
        return;
    };
    let v2 = viet.clone();
    p.ws_do(cx, move |ws, _, cx| {
        let cap = |id: &str, kind: &str| Capture {
            pattern_id: kind.into(),
            kind: kind.into(),
            id: id.into(),
            label: if kind == "pr" { format!("#{id}") } else { id.into() },
            url: format!("https://example.com/{id}"),
        };
        let mut list = vec![cap("4002", "pr")];
        for i in 0..7 {
            list.push(cap(&format!("WOLF-12{i}45"), "ticket"));
        }
        ws.links.store.captures_by_sid.insert(v2, list);
        cx.notify();
    });
    p.key(cx, &p.mod_key("space"));
    p.until(cx, "board reopened", |p, cx| p.board_open(cx)).await;
    p.type_text(cx, "4002");
    let v3 = viet.clone();
    p.until(cx, "BOARD-009 search by a captured PR number", move |p, cx| {
        p.bmodel(cx).is_some_and(|m| m.columns[0].cards.iter().map(|c| c.id.clone()).collect::<Vec<_>>() == [v3.clone()])
    })
    .await;
    p.wait(cx, 200).await;
    let v4 = viet.clone();
    p.expect(cx, "BOARD-005 as many capture badges as fit, then '+N'", move |p, cx| {
        p.ws.read(cx).board.fit.get(&v4).is_some_and(|(k, n)| *n == 8 && *k >= 1 && *k < 8)
    });
    p.shot(cx, "p2-m4-search-badges.png").await;
    p.key(cx, "escape");
    p.type_text(cx, "BUG");
    let pl = plain.clone();
    p.until(cx, "BOARD-009 a tag name no longer matches (tags dropped, D21): only titles with 'bug'", move |p, cx| {
        // The plain session carries Electron's "bug" tag; "bug" still matches the title "fix-login-bug".
        p.bmodel(cx).is_some_and(|m| {
            !m.columns[0].cards.is_empty()
                && m.columns[0].cards.iter().all(|c| c.tooltip.to_lowercase().contains("bug"))
                && m.columns[0].cards.iter().all(|c| c.id != pl || c.tooltip.to_lowercase().contains("bug"))
        })
    })
    .await;
    p.key(cx, "escape");

    // BOARD-008: filters (real clicks); kept after closing.
    let clicked = p.click_hit(cx, "board-filter-active", false).await;
    p.until(cx, "BOARD-008 'Active only' hides idle cards", move |p, cx| {
        clicked && p.bmodel(cx).is_some_and(|m| !m.columns[0].cards.is_empty() && m.columns[0].cards.iter().all(|c| c.lane != Lane::Idle))
    })
    .await;
    let clicked = p.click_hit(cx, "board-filter-needs", false).await;
    p.until(cx, "BOARD-008 'Needs me' shows only needs-you cards", move |p, cx| {
        clicked && p.bmodel(cx).is_some_and(|m| m.columns[0].cards.iter().all(|c| c.lane == Lane::Needs && !c.snoozed))
    })
    .await;
    p.key(cx, "escape");
    p.until(cx, "board closed", |p, cx| !p.board_open(cx)).await;
    p.key(cx, &p.mod_key("space"));
    p.until(cx, "BOARD-008 the filter is kept when the board reopens", |p, cx| {
        p.board_open(cx) && p.ws.read(cx).board.filter == Filter::Needs
    })
    .await;

    // BOARD-007: Later on a waiting card, then Review on another.
    let asking: Vec<String> = cx.update(|cx| {
        p.bmodel(cx).map(|m| m.columns[0].cards.iter().filter(|c| c.asking).map(|c| c.id.clone()).collect()).unwrap_or_default()
    });
    if asking.len() < 2 {
        p.check("two waiting cards", false, &format!("{asking:?}"));
        return;
    }
    let (later, review) = (asking[0].clone(), asking[1].clone());
    // The board was just reopened: wait for a frame that drew the card's
    // buttons (asking for their place before that found nothing — the old
    // flake). Then one real click: the seed's turns have all finished
    // (above), so cards no longer move under the pointer.
    let lk = format!("later-{later}");
    p.until(cx, "the waiting card's Later button is drawn", move |p, cx| p.ws.read(cx).roster.hits.borrow().contains_key(&lk)).await;
    let clicked = p.click_board(cx, &format!("later-{later}"), false).await;
    let l2 = later.clone();
    p.until(cx, "BOARD-007 'Later' snoozes it: off Needs me and the needs-you count", move |p, cx| {
        let ws = p.ws.read(cx);
        let snoozed = ws.sessions.iter().find(|m| m.id == l2).is_some_and(|m| ws.roster.attention.is_snoozed(m));
        let counted = ws.roster.attention.needs_you_list(&ws.sessions).iter().any(|m| m.id == l2);
        clicked && ws.board.open && snoozed && !counted && p.bmodel(cx).is_some_and(|m| !m.columns[0].cards.iter().any(|c| c.id == l2))
    })
    .await;
    let clicked = p.click_hit(cx, "board-filter-all", false).await;
    let l3 = later.clone();
    p.until(cx, "BOARD-006 the snoozed card reads 'Waiting — snoozed', no Review / Later", move |p, cx| {
        clicked
            && p.bmodel(cx).is_some_and(|m| {
                m.columns[0]
                    .cards
                    .iter()
                    .any(|c| c.id == l3 && !c.asking && c.status.as_ref().is_some_and(|s| s.text == "Waiting — snoozed"))
            })
    })
    .await;
    let clicked = p.click_board(cx, &format!("review-{review}"), false).await;
    let r2 = review.clone();
    p.until(cx, "BOARD-007 'Review' opens the session and closes the board", move |p, cx| {
        clicked && !p.board_open(cx) && p.ws.read(cx).selected.as_deref() == Some(r2.as_str())
    })
    .await;

    // WIN-006 / BOARD-012: the title bar's Pin button (real click).
    let clicked = p.click_hit(cx, "pin-toggle", false).await;
    let r3 = review.clone();
    p.until(cx, "WIN-006 Pin in the title bar pins the session", move |p, cx| clicked && p.ws.read(cx).roster.prefs.is_pinned(&r3)).await;
    p.wait(cx, 400).await;
    let r4 = review.clone();
    p.expect(cx, "BOARD-012 the pin is saved with its metadata (PREF-002)", move |p, cx| {
        let f = p.ws.read(cx).probe_prefs_file();
        f.contains("\"pinnedSessions\"") && f.contains(&r4) && f.contains("\"pinnedMeta\"")
    });

    // SESS-006 / BOARD-012 / BOARD-013 from the session menu.
    p.open_menu_for(cx, &viet);
    let labels = cx.update(|cx| p.menu_labels_now(cx));
    p.check(
        "SESS-006 the menu starts Pin, Mark as unread, Character",
        labels.len() > 3 && labels[0] == "Pin" && labels[1] == "Mark as unread" && labels[2].contains("Character"),
        &format!("{labels:?}"),
    );
    let chose = p.choose_menu(cx, "pin");
    let v5 = viet.clone();
    p.until(cx, "BOARD-012 Pin from the session menu", move |p, cx| chose && p.ws.read(cx).roster.prefs.is_pinned(&v5)).await;
    p.open_menu_for(cx, &viet);
    let chose = p.choose_menu(cx, "unread");
    let v6 = viet.clone();
    p.until(cx, "BOARD-013 Mark as unread from the session menu", move |p, cx| chose && p.ws.read(cx).roster.prefs.is_unread(&v6)).await;
    let v7 = viet.clone();
    p.ws_do(cx, move |ws, window, cx| ws.select(v7, window, cx));
    p.wait(cx, 300).await;
    p.check("BOARD-013 the pill shows the mail icon; viewing keeps it", p.hit_of(cx, "pill-unread").is_some(), "");
    p.open_menu_for(cx, &viet);
    p.expect(cx, "BOARD-013 the menu now reads 'Unpin' / 'Mark as read'", |p, cx| {
        let l = p.menu_labels_now(cx);
        l.len() > 2 && l[0] == "Unpin" && l[1] == "Mark as read"
    });
    p.ws_do(cx, |ws, window, cx| {
        ws.chrome.menu = None;
        ws.composer_focus(window, cx);
        cx.notify();
    });
    p.type_text(cx, "Xin chào – gửi đi ⌘");
    p.key(cx, "enter");
    let v8 = viet.clone();
    p.until(cx, "COMP-008 sending a prompt clears the unread flag", move |p, cx| !p.ws.read(cx).roster.prefs.is_unread(&v8)).await;

    // BOARD-011: many pins → "+N more", "Show all pinned", "Show less"; a card's pin icon.
    let ids: Vec<String> =
        cx.update(|cx| p.ws.read(cx).sessions.iter().filter(|m| m.name.contains('#')).take(9).map(|m| m.id.clone()).collect());
    p.ws_do(cx, move |ws, _, cx| {
        for id in &ids {
            if !ws.roster.prefs.is_pinned(id) {
                ws.toggle_pin(id, cx);
            }
        }
        // PREF-002 / BOARD-012: a pin cached on a host this app can't reach yet.
        ws.roster.prefs.toggle_pin(OFFLINE_PIN);
        ws.roster.prefs.remember_pinned(&[(
            OFFLINE_PIN.into(),
            PinnedMeta { name: "Phiên cũ – máy ảo ⌘".into(), cwd: "/home/tiep/app".into(), host: Some(OFFLINE_HOST.into()) },
        )]);
        cx.notify();
    });
    let clicked = p.click_hit(cx, "roster-open-board", false).await;
    p.until(cx, "ROSTER-002 'Open the board' opens it", move |p, cx| clicked && p.board_open(cx)).await;
    p.wait(cx, 300).await;
    p.expect(cx, "BOARD-011 the pinned strip: total, tiles that fit, '+N more'", |p, cx| {
        let ws = p.ws.read(cx);
        let total = ws.board.last.as_ref().map_or(0, |m| m.pin_total);
        total >= 11 && ws.board.pins_drawn > 0 && ws.board.pins_drawn < total
    });
    p.check("BOARD-011 '+N more' tile drawn", p.hit_of(cx, "pins-more").is_some(), "");
    p.expect(cx, "BOARD-012 an offline pin for a host not connected (dimmed, 'Offline')", |p, cx| {
        p.bmodel(cx).is_some_and(|m| m.offline_pins.iter().any(|o| o.id == OFFLINE_PIN && o.host_label == "agent-vm1"))
    });
    p.expect(cx, "BOARD-005 a pinned session's card shows the pin icon", |p, cx| {
        p.bmodel(cx).is_some_and(|m| m.columns[0].cards.iter().any(|c| c.pinned))
    });
    p.shot(cx, "p2-m4-pins.png").await;
    let clicked = p.click_hit(cx, "pins-toggle", false).await;
    p.until(cx, "BOARD-011 'Show all pinned' wraps them all", move |p, cx| {
        clicked
            && p.ws.read(cx).board.pins_expanded
            && p.ws.read(cx).board.last.as_ref().is_some_and(|m| p.ws.read(cx).board.pins_drawn == m.pins.len() + m.offline_pins.len())
    })
    .await;
    let clicked = p.click_hit(cx, &format!("pin-{OFFLINE_PIN}"), true).await;
    p.until(cx, "BOARD-012 right-click on an offline pin offers Unpin", move |p, cx| clicked && p.menu_labels_now(cx) == ["Unpin"]).await;
    let chose = p.choose_menu(cx, "unpin");
    p.until(cx, "BOARD-012 Unpin removes the offline pin", move |p, cx| chose && !p.ws.read(cx).roster.prefs.is_pinned(OFFLINE_PIN)).await;
    let clicked = p.click_hit(cx, "pins-toggle", false).await;
    p.until(cx, "BOARD-011 'Show less' collapses the strip", move |p, cx| clicked && !p.ws.read(cx).board.pins_expanded).await;
    // A right-click on a pin tile opens the session menu.
    let first_pin = cx.update(|cx| p.bmodel(cx).and_then(|m| m.pins.first().map(|x| x.id.clone())));
    if let Some(fp) = first_pin {
        let clicked = p.click_hit(cx, &format!("pin-{fp}"), true).await;
        p.until(cx, "BOARD-011 a pin tile has the session menu", move |p, cx| {
            clicked && p.menu_labels_now(cx).first().map(String::as_str) == Some("Unpin")
        })
        .await;
        p.ws_do(cx, |ws, _, cx| {
            ws.chrome.menu = None;
            cx.notify();
        });
    }
    p.expect(cx, "WIN-010 on the board the strip shows only Needs you (no Recent)", |p, cx| p.ws.read(cx).roster.recent_shown == 0);

    // NAV-012 / BOARD-010: "+ New" and the column's "+ New session on local".
    let clicked = p.click_hit(cx, "board-new", false).await;
    p.until(cx, "WIN-008 '+ New' opens the palette on New Session", move |p, cx| {
        clicked
            && p.ws.read(cx).chrome.palette.as_ref().is_some_and(|pal| pal.read(cx).probe_chrome().crumb.as_deref() == Some("New Session"))
    })
    .await;
    p.key(cx, "escape");
    p.until(cx, "NAV-012 Escape on New Session goes back to the commands", |p, cx| {
        p.palette_rows(cx) == ["New Session", "Go to Session", "Open Sessions Board"]
    })
    .await;
    p.key(cx, "escape");
    p.until(cx, "NAV-011 Escape on the commands closes the palette", |p, cx| p.ws.read(cx).chrome.palette.is_none()).await;
    let clicked = p.click_board(cx, "col-new-local", false).await;
    p.until(cx, "BOARD-010 the column's New session scopes the palette to its host", move |p, cx| {
        clicked
            && p.ws.read(cx).chrome.palette.as_ref().is_some_and(|pal| {
                let ch = pal.read(cx).probe_chrome();
                ch.crumb.as_deref() == Some("New Session on Local") && ch.placeholder == "Select a project on Local, or browse a folder"
            })
    })
    .await;
    p.key(cx, "backspace");
    p.until(cx, "NAV-012 Backspace on the empty query goes back (scope dropped)", |p, cx| {
        p.ws.read(cx).chrome.palette.as_ref().is_some_and(|pal| pal.read(cx).step() == studio_core::navigation::Step::Commands)
    })
    .await;
    p.key(cx, "escape");

    // NAV-011 from the composer: Mod+Shift+P, "board" + Enter; Go to Session.
    p.key(cx, "escape");
    p.until(cx, "board closed for the palette checks", |p, cx| !p.board_open(cx)).await;
    p.ws_do(cx, |ws, window, cx| ws.composer_focus(window, cx));
    p.key(cx, &p.mod_key("shift-p"));
    p.until(cx, "NAV-014 Mod+Shift+P in the composer opens the palette's commands", |p, cx| {
        p.palette_rows(cx) == ["New Session", "Go to Session", "Open Sessions Board"]
    })
    .await;
    p.shot(cx, "p2-m4-palette.png").await;
    p.type_text(cx, "board");
    p.until(cx, "NAV-011 'board' ranks Open Sessions Board first", |p, cx| {
        p.palette_rows(cx).first().map(String::as_str) == Some("Open Sessions Board")
    })
    .await;
    p.key(cx, "enter");
    p.until(cx, "NAV-011 Enter opens the board", |p, cx| p.board_open(cx) && p.ws.read(cx).chrome.palette.is_none()).await;
    p.key(cx, &p.mod_key("shift-p"));
    p.type_text(cx, "zzzz");
    p.until(cx, "NAV-011 'zzzz' → no rows ('No matches')", |p, cx| {
        p.ws.read(cx).chrome.palette.is_some() && p.palette_rows(cx).is_empty()
    })
    .await;
    p.clear(cx);
    p.type_text(cx, "go to");
    p.key(cx, "enter");
    p.until(cx, "NAV-011 'Go to Session' opens the switcher", |p, cx| p.switcher_ids(cx).is_some()).await;

    // NAV-013: most recently active first; Vietnamese query; Enter opens, board closes.
    p.expect(cx, "NAV-013 empty query: most recently active first", |p, cx| {
        let ids = p.switcher_ids(cx).unwrap_or_default();
        let ws = p.ws.read(cx);
        let act: Vec<f64> = ids
            .iter()
            .filter_map(|id| ws.sessions.iter().find(|m| &m.id == id))
            .map(|m| studio_core::session::session_activity(m).unwrap_or(0.))
            .collect();
        !act.is_empty() && act.windows(2).all(|w| w[0] >= w[1])
    });
    p.type_text(cx, "đăng nhập #1");
    p.until(cx, "NAV-013 a Vietnamese title query finds the sessions", |p, cx| {
        let ws = p.ws.read(cx);
        p.switcher_ids(cx).is_some_and(|ids| {
            ids.first().and_then(|id| ws.sessions.iter().find(|m| &m.id == id)).is_some_and(|m| m.name.starts_with(VIET))
        })
    })
    .await;
    p.shot(cx, "p2-m4-switcher.png").await;
    let target = cx.update(|cx| p.switcher_ids(cx).and_then(|v| v.first().cloned()));
    p.key(cx, "enter");
    p.until(cx, "NAV-009 picking a session in the switcher opens it and closes the board", move |p, cx| {
        !p.board_open(cx) && p.switcher_ids(cx).is_none() && p.ws.read(cx).selected == target
    })
    .await;
    p.key(cx, &p.mod_key("e"));
    p.until(cx, "NAV-014 Mod+E in the composer opens the switcher", |p, cx| p.switcher_ids(cx).is_some()).await;
    p.key(cx, &p.mod_key("e"));
    p.until(cx, "NAV-014 Mod+E again closes it", |p, cx| p.switcher_ids(cx).is_none()).await;
    p.key(cx, &if cfg!(target_os = "macos") { "cmd-alt-e".to_string() } else { "ctrl-alt-e".to_string() });
    p.wait(cx, 150).await;
    p.expect(cx, "NAV-014 Mod+Alt+E does nothing app-level", |p, cx| p.switcher_ids(cx).is_none() && !p.board_open(cx));

    // BOARD-001 step 3: a card click opens the chat and closes the board.
    p.key(cx, &p.mod_key("space"));
    p.until(cx, "board open", |p, cx| p.board_open(cx)).await;
    let clicked = p.click_hit(cx, "board-filter-all", false).await;
    p.until(cx, "BOARD-008 back to All", move |p, cx| clicked && p.ws.read(cx).board.filter == Filter::All).await;
    let pl2 = plain.clone();
    let clicked = p.click_board(cx, &format!("bcard-{plain}"), false).await;
    p.until(cx, "BOARD-001 clicking a card opens its chat and closes the board", move |p, cx| {
        clicked && !p.board_open(cx) && p.ws.read(cx).selected.as_deref() == Some(pl2.as_str())
    })
    .await;
}

impl P {
    /// The painted bounds of `key` without waiting.
    fn hit_rect_now(&self, cx: &App, key: &str) -> Option<Bounds<Pixels>> {
        self.ws.read(cx).roster.hits.borrow().get(key).copied()
    }
}
