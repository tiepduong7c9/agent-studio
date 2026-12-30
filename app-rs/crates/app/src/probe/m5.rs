//! `AGENT_STUDIO_PROBE=m5`: the M5 features in the real window against the
//! sandbox engine — pickers (MODEL-001…005), the link menu (CHAT-010,
//! WIN-014), bookmarks (CHAT-020), the session menu with rename / regenerate /
//! restart / delete (SESS-006…011, UI-005), toasts and dialogs (UI-002…005),
//! the New Session picker (SESS-001), the loading overlay after /resume
//! (CHAT-004), and reconnect after the daemon is killed (CHAT-003/005).

use super::P;
use crate::composer::ComposerEvent;
use crate::workspace::Workspace;
use gpui::{App, AsyncApp, Context, Window};
use studio_core::models::ModelPicker;
use studio_core::session::EngineStatus;
use studio_core::thread::ThreadItem;

impl P {
    pub(super) fn ws_do<R>(
        &self,
        cx: &mut AsyncApp,
        f: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
    ) -> Option<R> {
        cx.update(|cx| self.w.update(cx, |_, window, cx| self.ws.update(cx, |ws, cx| f(ws, window, cx))).ok())
    }

    pub(super) fn tv_do<R>(
        &self,
        cx: &mut AsyncApp,
        f: impl FnOnce(&mut crate::thread_view::ThreadView, &mut Window, &mut Context<crate::thread_view::ThreadView>) -> R,
    ) -> Option<R> {
        let tv = cx.update(|cx| self.ws.read(cx).probe_thread_view());
        cx.update(|cx| self.w.update(cx, |_, window, cx| tv.update(cx, |tv, cx| f(tv, window, cx))).ok())
    }

    fn picker_labels(&self, cx: &App) -> (Option<String>, Option<String>, Option<String>) {
        let tb = self.composer.read(cx).toolbar().clone();
        let model = match tb.model {
            Some(ModelPicker::Menu { label, .. }) | Some(ModelPicker::Pill { label }) => Some(label),
            None => None,
        };
        (tb.mode.map(|m| m.label), model, tb.effort.map(|e| e.label))
    }

    fn menu_rows(&self, cx: &App) -> Vec<String> {
        self.composer.read(cx).probe_menu(cx).map(|m| m.1).unwrap_or_default()
    }

    fn selected_name(&self, cx: &App) -> String {
        let ws = self.ws.read(cx);
        ws.selected.as_ref().and_then(|s| ws.sessions.iter().find(|m| &m.id == s)).map(|m| m.name.clone()).unwrap_or_default()
    }

    fn notices(&self, cx: &App) -> Vec<String> {
        self.items(cx)
            .into_iter()
            .filter_map(|i| match i {
                ThreadItem::Notice { text, .. } => Some(text),
                _ => None,
            })
            .collect()
    }
}

pub async fn steps(p: &mut P, cx: &mut AsyncApp) {
    p.until_long(cx, "M1 demo session open", |p, cx| p.ws.read(cx).probe_thread().1 >= 8).await;
    p.wait(cx, 300).await;

    // ── MODEL-001…005: pickers ──────────────────────────────────────────────
    p.until(cx, "MODEL-005 toolbar shows real pickers (no placeholders)", |p, cx| !p.composer.read(cx).toolbar().placeholders).await;
    p.expect(cx, "MODEL-001/002/004 labels Default / Fake Sonnet / Low", |p, cx| {
        p.picker_labels(cx) == (Some("Default".into()), Some("Fake Sonnet".into()), Some("Low".into()))
    });
    let composer = p.composer.clone();
    let open = |p: &P, cx: &mut AsyncApp, which: &str| {
        let which = which.to_string();
        let composer = composer.clone();
        cx.update(|cx| p.w.update(cx, |_, window, cx| composer.update(cx, |c, cx| c.probe_open_picker(&which, window, cx))).ok());
    };
    open(p, cx, "mode");
    p.wait(cx, 100).await;
    p.expect(cx, "MODEL-001 mode menu: heading, modes with descriptions, check on the current", |p, cx| {
        let r = p.menu_rows(cx);
        r.first().map(String::as_str) == Some("# Permission mode")
            && r.contains(&"Default ✓".to_string())
            && r.contains(&"Plan".to_string())
    });
    p.key(cx, "escape");
    p.wait(cx, 100).await;
    p.expect(cx, "UI-003 Escape closes the menu", |p, cx| p.composer.read(cx).probe_menu(cx).is_none());
    open(p, cx, "mode");
    p.wait(cx, 100).await;
    let chose = cx.update(|cx| p.composer.update(cx, |c, cx| c.probe_choose("plan", cx)));
    p.check("MODEL-001 choose Plan", chose, "");
    p.expect(cx, "MODEL-001 label updates optimistically", |p, cx| p.picker_labels(cx).0.as_deref() == Some("Plan"));
    p.expect(cx, "UI-003 choosing a row closes the menu", |p, cx| p.composer.read(cx).probe_menu(cx).is_none());
    p.until(cx, "MODEL-001 engine confirms (acp_mode)", |p, cx| {
        p.ws.read(cx).thread.pickers.mode_state.as_ref().is_some_and(|m| m.current_mode_id == "plan")
            && p.picker_labels(cx).0.as_deref() == Some("Plan")
    })
    .await;

    open(p, cx, "model");
    p.wait(cx, 100).await;
    p.expect(cx, "MODEL-002 model menu: lineup first, pinned id under More models (closed)", |p, cx| {
        let (_, r, sub) = p.composer.read(cx).probe_menu(cx).unwrap_or_default();
        r == ["# Model", "Fake Sonnet ✓", "Fake Opus", "› More models", "  Opus 4.1"] && !sub
    });
    let chose = cx.update(|cx| p.composer.update(cx, |c, cx| c.probe_choose("claude-opus-4-1", cx)));
    p.check("MODEL-002 choose Opus 4.1 (in the flyout)", chose, "");
    p.until(cx, "MODEL-002 label after the engine confirms; MODEL-004 effort picker hidden", |p, cx| {
        let (_, m, e) = p.picker_labels(cx);
        m.as_deref() == Some("Opus 4.1") && e.is_none()
    })
    .await;
    p.until(cx, "CHAT-017 \"Switched to Opus 4.1\" notice", |p, cx| p.notices(cx).iter().any(|n| n == "Switched to Opus 4.1")).await;
    open(p, cx, "model");
    p.wait(cx, 100).await;
    p.expect(cx, "MODEL-002 More models starts open when the current model is in it", |p, cx| {
        p.composer.read(cx).probe_menu(cx).is_some_and(|m| m.2 && m.1.contains(&"  Opus 4.1 ✓".to_string()))
    });
    cx.update(|cx| p.composer.update(cx, |c, cx| c.probe_choose("fake-sonnet", cx)));
    p.until(cx, "MODEL-004 effort levels come back with the model", |p, cx| p.picker_labels(cx).2.is_some()).await;
    open(p, cx, "effort");
    p.wait(cx, 100).await;
    p.expect(cx, "MODEL-004 effort menu", |p, cx| p.menu_rows(cx) == ["# Thinking effort", "Low ✓", "High"]);
    cx.update(|cx| p.composer.update(cx, |c, cx| c.probe_choose("high", cx)));
    p.until(cx, "MODEL-004 effort set to High", |p, cx| p.picker_labels(cx).2.as_deref() == Some("High")).await;

    // ── CHAT-010 / WIN-014: link menu ───────────────────────────────────────
    let url = p.tv_do(cx, |tv, window, cx| tv.probe_right_click_link(window, cx)).flatten();
    p.check("CHAT-010 right-click on a web link opens the link menu", url.is_some(), "no web link found");
    let url = url.unwrap_or_default();
    p.wait(cx, 100).await;
    let tv = cx.update(|cx| p.ws.read(cx).probe_thread_view());
    let rows = cx.update(|cx| tv.read(cx).probe_link_menu(cx));
    p.check(
        "WIN-014 rows: Open in System Browser / Open in New Window / Copy Link",
        rows.as_ref().is_some_and(|(u, r)| u == &url && r == &["Open in System Browser", "Open in New Window", "Copy Link"]),
        &format!("{rows:?}"),
    );
    let chose = p.tv_do(cx, |tv, _, cx| tv.probe_link_choose("copy", cx)).unwrap_or(false);
    p.wait(cx, 100).await;
    let clip = cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()));
    p.check(
        "CHAT-010 Copy Link puts the URL on the clipboard and closes the menu",
        chose && clip.as_deref() == Some(url.as_str()),
        &format!("{clip:?}"),
    );
    p.expect(cx, "link menu closed", |p, cx| p.ws.read(cx).probe_thread_view().read(cx).probe_link_menu(cx).is_none());

    // ── CHAT-020: bookmarks ─────────────────────────────────────────────────
    p.tv_do(cx, |tv, _, cx| tv.probe_scroll_up(260., cx));
    p.wait(cx, 200).await;
    let offer = p.tv_do(cx, |tv, _, _| tv.probe_bookmarks().0).flatten();
    p.check("CHAT-020 scrolled up: \"Bookmark this spot\" offered for the item at the top", offer.is_some(), "");
    if let Some(spot) = offer.clone() {
        p.tv_do(cx, |tv, _, cx| tv.add_bookmark(spot.clone(), cx));
        p.wait(cx, 200).await;
        p.expect(cx, "CHAT-020 bookmark added (gutter glyph, count pill) and persisted", |p, cx| {
            let (_, vis, _) = p.ws.read(cx).probe_thread_view().read(cx).probe_bookmarks();
            vis == [spot.item_id.clone()] && p.ws.read(cx).probe_bookmarks_file().contains(&spot.item_id)
        });
        // Jump: scroll to the end, then "previous bookmark" goes back to it.
        p.tv_do(cx, |tv, _, cx| tv.stick_to_bottom(cx));
        p.wait(cx, 300).await;
        p.tv_do(cx, |tv, _, cx| tv.jump_to_previous(cx));
        p.wait(cx, 300).await;
        let top = p.tv_do(cx, |tv, _, _| tv.reading_spot()).flatten();
        p.check(
            "CHAT-020 the count pill jumps back to the bookmark",
            top.as_ref().is_some_and(|t| t.item_id == spot.item_id),
            &format!("{top:?} vs {spot:?}"),
        );
        p.tv_do(cx, |tv, _, cx| tv.probe_open_marks(cx));
        p.wait(cx, 100).await;
        p.expect(cx, "CHAT-020 the list opens", |p, cx| p.ws.read(cx).probe_thread_view().read(cx).probe_bookmarks().2);
        p.ws_do(cx, |ws, _, cx| ws.probe_composer_event(ComposerEvent::Cancel, cx));
        let id = spot.item_id.clone();
        p.tv_do(cx, move |_, _, cx| cx.emit(crate::thread_view::ThreadEvent::RemoveBookmark(id)));
        p.wait(cx, 200).await;
        p.expect(cx, "CHAT-020 remove (×): gone from the thread and the file", |p, cx| {
            p.ws.read(cx).probe_thread_view().read(cx).probe_bookmarks().1.is_empty()
                && !p.ws.read(cx).probe_bookmarks_file().contains(&spot.item_id)
        });
    }
    p.tv_do(cx, |tv, _, cx| tv.stick_to_bottom(cx));

    // ── SESS-006/007: session menu + inline rename ──────────────────────────
    let sid = cx.update(|cx| p.ws.read(cx).selected.clone()).unwrap_or_default();
    let s2 = sid.clone();
    p.ws_do(cx, move |ws, window, cx| ws.open_session_menu(s2, gpui::point(gpui::px(400.), gpui::px(40.)), window, cx));
    p.wait(cx, 100).await;
    p.expect(cx, "SESS-006 session menu rows (P2-M4 Pin / unread + Phase 1 items + P2-M2 Character ▸ + P2-M3 controller)", |p, cx| {
        let rows: Vec<String> = p.ws.read(cx).chrome.menu.as_ref().map(|m| m.menu.read(cx).labels()).unwrap_or_default();
        rows.into_iter().filter(|l| !l.starts_with("  ")).collect::<Vec<_>>()
            == [
                "Pin",
                "Mark as unread",
                "› Character",
                "—",
                "Rename",
                "Regenerate title",
                "Restart session",
                "Make Controller Session",
                "—",
                "Delete Session",
            ]
    });
    let chose = p
        .ws_do(cx, |ws, _, cx| ws.chrome.menu.as_ref().map(|m| m.menu.clone()).map(|m| m.update(cx, |m, cx| m.choose("rename", cx))))
        .flatten();
    p.wait(cx, 150).await;
    p.check(
        "SESS-007 Rename turns the pill title into an input",
        chose == Some(true) && cx.update(|cx| p.ws.read(cx).chrome.renaming.is_some()),
        "",
    );
    p.type_text(cx, "Renamed by probe");
    p.key(cx, "enter");
    p.until(cx, "SESS-007 Enter commits the rename (engine list follows)", |p, cx| p.selected_name(cx) == "Renamed by probe").await;
    let s3 = sid.clone();
    p.ws_do(cx, move |ws, window, cx| ws.start_rename(s3, window, cx));
    p.wait(cx, 100).await;
    p.type_text(cx, "Not this");
    p.key(cx, "escape");
    p.wait(cx, 400).await;
    p.expect(cx, "SESS-007 Escape cancels", |p, cx| p.selected_name(cx) == "Renamed by probe" && p.ws.read(cx).chrome.renaming.is_none());

    // SESS-008: regenerate title — busy status, then a toast (no credentials in the sandbox).
    let s4 = sid.clone();
    p.ws_do(cx, move |ws, window, cx| ws.session_menu_action(s4, "regenerate", window, cx));
    p.expect(cx, "SESS-008 pill reads \"generating title…\" while it runs", |p, cx| {
        p.ws.read(cx).chrome.busy.get(&sid) == Some(&"generating title")
    });
    p.until(cx, "SESS-008 done; UI-002 a warn toast explains the missing title", |p, cx| {
        let ws = p.ws.read(cx);
        ws.chrome.busy.is_empty() && ws.chrome.toasts.iter().any(|t| t.text == "Couldn't generate a title" && t.details.is_some())
    })
    .await;

    // SESS-009: restart → re-attach without duplicates.
    let s5 = sid.clone();
    p.ws_do(cx, move |ws, window, cx| ws.session_menu_action(s5, "restart", window, cx));
    p.expect(cx, "SESS-009 pill reads \"restarting…\"", |p, cx| p.ws.read(cx).chrome.busy.values().any(|b| *b == "restarting"));
    p.until_long(cx, "SESS-009 restarted and resynced", |p, cx| {
        let ws = p.ws.read(cx);
        ws.chrome.busy.is_empty() && ws.thread.has_snapshot && !ws.overlay.is_shown()
    })
    .await;
    p.wait(cx, 800).await;
    p.expect(cx, "SESS-009 the reloaded thread equals a fresh attach (nothing doubled or lost)", same_as_fresh);

    // ── UI-002/004/005 ──────────────────────────────────────────────────────
    p.ws_do(cx, |ws, _, cx| ws.probe_toast("Probe toast", Some("line 1\nline 2"), cx));
    p.expect(cx, "UI-002 info toast with Details", |p, cx| p.ws.read(cx).chrome.toasts.iter().any(|t| t.text == "Probe toast"));
    p.ws_do(cx, |ws, window, cx| ws.open_prompt("Save As", "notes.md", "Save", window, cx));
    p.wait(cx, 150).await;
    p.type_text(cx, "draft");
    p.key(cx, "enter");
    p.wait(cx, 150).await;
    p.expect(cx, "UI-004 prompt: name before the extension preselected, Enter submits the trimmed value", |p, cx| {
        p.ws.read(cx).chrome.last_prompt.as_deref() == Some("draft.md") && p.ws.read(cx).chrome.dialog.is_none()
    });
    p.ws_do(cx, |ws, window, cx| ws.open_prompt("Save As", "x.txt", "Save", window, cx));
    p.wait(cx, 150).await;
    p.key(cx, "escape");
    p.wait(cx, 150).await;
    p.expect(cx, "UI-004 Escape cancels", |p, cx| {
        p.ws.read(cx).chrome.dialog.is_none() && p.ws.read(cx).chrome.last_prompt.as_deref() == Some("draft.md")
    });
    p.ws_do(cx, |ws, _, cx| ws.probe_error_dialog("Couldn't do it", cx));
    p.wait(cx, 100).await;
    p.ws_do(cx, |ws, window, cx| ws.dialog_cancel(window, cx));
    p.expect(cx, "UI-005 error dialog shows and closes", |p, cx| p.ws.read(cx).chrome.dialog.is_none());

    // ── SESS-001: New Session picker → create → SESS-011 delete with confirm ─
    p.ws_do(cx, |ws, window, cx| ws.open_palette_targets(None, window, cx));
    p.until(cx, "SESS-001 picker lists the project, live-session folders and Browse folder…", |p, cx| {
        let Some(pal) = p.ws.read(cx).chrome.palette.clone() else { return false };
        let rows = pal.read(cx).probe_rows(cx);
        rows.iter().any(|r| r.0 == "proj" && r.2 == "Local") && rows.last().is_some_and(|r| r.0 == "Browse folder…")
    })
    .await;
    let n_before = cx.update(|cx| p.ws.read(cx).sessions.len());
    let pal = cx.update(|cx| p.ws.read(cx).chrome.palette.clone()).expect("palette");
    cx.update(|cx| p.w.update(cx, |_, window, cx| pal.update(cx, |pal, cx| pal.probe_type("prj", window, cx))).ok());
    p.wait(cx, 100).await;
    p.expect(cx, "SESS-001 fuzzy: \"prj\" ranks the proj folder first", |_, cx| {
        pal.read(cx).probe_rows(cx).first().is_some_and(|r| r.0 == "proj")
    });
    cx.update(|cx| p.w.update(cx, |_, window, cx| pal.update(cx, |pal, cx| pal.probe_choose(0, window, cx)))).ok();
    p.until(cx, "SESS-001 a new session in the folder is created and opened", move |p, cx| {
        let ws = p.ws.read(cx);
        ws.sessions.len() == n_before + 1
            && ws.chrome.palette.is_none()
            && ws.selected.as_ref().is_some_and(|s| s != &sid)
            && ws.thread.has_snapshot
    })
    .await;
    let new_sid = cx.update(|cx| p.ws.read(cx).selected.clone()).unwrap_or_default();
    let ns = new_sid.clone();
    p.ws_do(cx, move |ws, window, cx| ws.session_menu_action(ns, "delete", window, cx));
    p.wait(cx, 100).await;
    p.expect(cx, "SESS-011 confirm: \"Delete this session?\" with a danger Delete", |p, cx| {
        matches!(&p.ws.read(cx).chrome.dialog, Some(crate::chrome::Dialog::Confirm { message, danger: true, confirm, .. }) if message == "Delete this session?" && confirm == "Delete")
    });
    p.ws_do(cx, |ws, window, cx| ws.dialog_confirm(window, cx));
    p.until(cx, "SESS-011 the session ends and its chat closes", move |p, cx| {
        let ws = p.ws.read(cx);
        !ws.sessions.iter().any(|m| m.id == new_sid) && ws.selected.is_none()
    })
    .await;

    // ── CHAT-004 after /resume ──────────────────────────────────────────────
    let named = cx.update(|cx| {
        p.w.update(cx, |_, window, cx| p.ws.update(cx, |ws, cx| ws.probe_select_name("M3 code & tables", window, cx))).unwrap_or(false)
    });
    p.check("open M3 code & tables", named, "");
    p.until(cx, "M3 session attached", |p, cx| p.users(cx).len() == 2).await;
    let (_, old_conv, _) = cx.update(|cx| p.ws.read(cx).probe_extra());
    p.ws_do(cx, |ws, _, cx| ws.probe_composer_event(ComposerEvent::NewConversation, cx));
    p.until(cx, "/new: empty thread, new conversation id", |p, cx| p.users(cx).is_empty()).await;
    p.wait(cx, 400).await;
    let old = old_conv.unwrap_or_default();
    p.ws_do(cx, move |ws, _, cx| ws.probe_composer_event(ComposerEvent::Resume(old), cx));
    p.until(cx, "CHAT-004 /resume covers the thread with the loading overlay", |p, cx| p.ws.read(cx).overlay.is_shown()).await;
    p.until(cx, "CHAT-004 the overlay lifts once the replay settled; history is back", |p, cx| {
        !p.ws.read(cx).overlay.is_shown() && p.users(cx).len() == 2
    })
    .await;

    // ── CHAT-003/005: kill the daemon, reconnect, resync ────────────────────
    let users_before = cx.update(|cx| p.users(cx));
    let killed = p.ws_do(cx, |ws, _, _| ws.probe_kill_daemon()).unwrap_or(false);
    p.check("daemon killed (SIGKILL)", killed, "");
    p.until(cx, "CHAT-005 banner: \"Connection lost — reconnecting…\"", |p, cx| {
        p.ws.read(cx).engine_status == EngineStatus::Reconnecting
            && studio_core::session::connection_banner(p.ws.read(cx).engine_status) == Some("Connection lost — reconnecting…")
    })
    .await;
    p.until_long(cx, "CHAT-003 reconnected (connect-info restarted the daemon); banner gone", |p, cx| {
        p.ws.read(cx).engine_status == EngineStatus::Connected
    })
    .await;
    p.until_long(cx, "CHAT-003 thread re-seated from the new daemon: same prompts, no duplicates", move |p, cx| {
        let ws = p.ws.read(cx);
        ws.thread.has_snapshot && !ws.overlay.is_shown() && p.users(cx) == users_before
    })
    .await;
    p.wait(cx, 600).await;
    p.expect(cx, "CHAT-003 the re-seated thread equals a fresh attach", same_as_fresh);
    p.probe_prompt_after_reconnect(cx).await;
}

impl P {
    async fn probe_prompt_after_reconnect(&mut self, cx: &mut AsyncApp) {
        self.ws_do(cx, |ws, _, cx| ws.probe_prompt("after reconnect", cx));
        self.until_long(cx, "CHAT-003 live events flow on the new connection", |p, cx| {
            p.items(cx).iter().any(|i| matches!(i, ThreadItem::Assistant { text, .. } if text == "Echo: after reconnect"))
        })
        .await;
    }
}

/// The window's thread equals what a fresh attach (snapshot) builds.
fn same_as_fresh(p: &P, cx: &App) -> bool {
    let ws = p.ws.read(cx);
    let Some(sid) = ws.selected.clone() else { return false };
    let Ok(Some(snap)) = ws.client.snapshot(&sid) else { return false };
    let mut t = engine_client::SessionThread::new();
    t.apply_snapshot(snap);
    let ok = t.thread_items() == ws.thread.thread_items();
    if !ok {
        eprintln!(
            "[probe] fresh {:?}\n[probe] window {:?}",
            t.thread_items().iter().map(|i| i.id()).collect::<Vec<_>>(),
            ws.thread.thread_items().iter().map(|i| i.id()).collect::<Vec<_>>()
        );
    }
    ok
}
