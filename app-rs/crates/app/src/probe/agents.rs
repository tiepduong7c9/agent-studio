//! `AGENT_STUDIO_PROBE=agents` (P2-M2): the Electron data import (from the
//! demo's sandbox `electron-export.json`, a change to it, and the LevelDB
//! fallback), the gear menu and About, New agent from the Team "+" (real
//! clicks, typed name, folder, gh, account), Agent settings (save restarts,
//! not found), Delete agent (and "Remove from team"), the Characters dialog
//! and the Character submenu, the session menu per kind of session, a
//! not-running agent's menu, PERM-006 and MEDIA-003 on a real agent, and the
//! avatar motion pausing in the background (D12) with its CPU cost.

use super::P;
use crate::agents::AgentMode;
use crate::workspace::{Workspace, ELECTRON_CHARACTER, ELECTRON_MIA_LOOK, TEAM_AGENT, TEAM_IDLE_AGENT, TEAM_PLAIN_RUNNING};
use gpui::{point, px, App, AsyncApp, Bounds, Entity, Modifiers, MouseButton, MouseDownEvent, Pixels, PlatformInput};
use studio_core::agents::{gear_menu, session_menu, SessionMenuState};
use studio_core::electron_data::SourceKind;
use studio_core::roster::{roster_model, HeadView, Motion};
use studio_core::session::now_ms;

impl P {
    pub(super) fn named_sid(&self, cx: &App, name: &str) -> Option<String> {
        self.ws.read(cx).sessions.iter().find(|m| m.name == name).map(|m| m.id.clone())
    }

    pub(super) fn hit_rect(&self, cx: &mut AsyncApp, key: &str) -> Option<Bounds<Pixels>> {
        cx.update(|cx| self.ws.read(cx).roster.hits.borrow().get(key).copied())
    }

    pub(super) async fn click_hit(&mut self, cx: &mut AsyncApp, key: &str, right: bool) -> bool {
        self.wait(cx, 80).await;
        let vp = cx.update(|cx| self.w.update(cx, |_, window, _| window.viewport_size()).ok());
        // A roster row below the fold: scroll the roster with the wheel, as a person would.
        for _ in 0..20 {
            let Some(b) = self.hit_rect(cx, key) else { return false };
            let (Some(vp), Some(sash)) = (vp, self.hit_rect(cx, "roster-sash")) else { break };
            if b.bottom() < vp.height - px(8.) || b.left() < sash.left() {
                break;
            }
            self.wheel(cx, point(sash.right() + px(60.), vp.height / 2.), -120.).await;
            self.wait(cx, 60).await;
        }
        let Some(b) = self.hit_rect(cx, key) else { return false };
        let at = point(b.left() + b.size.width / 2., b.top() + b.size.height / 2.);
        if vp.is_some_and(|vp| at.y > vp.height || at.x > vp.width) {
            eprintln!("[probe] INFO {key} at {at:?} is outside the window {vp:?}");
            return false;
        }
        if right {
            self.mouse_move(cx, at, None);
            self.dispatch(
                cx,
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Right,
                    position: at,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                }),
            );
        } else {
            self.click_at(cx, at);
        }
        self.wait(cx, 150).await;
        true
    }

    pub(super) fn menu_labels_now(&self, cx: &App) -> Vec<String> {
        self.ws.read(cx).chrome.menu.as_ref().map(|m| m.menu.read(cx).labels()).unwrap_or_default()
    }

    pub(super) fn choose_menu(&self, cx: &mut AsyncApp, id: &str) -> bool {
        let m = cx.update(|cx| self.ws.read(cx).chrome.menu.as_ref().map(|m| m.menu.clone()));
        match m {
            Some(m) => cx.update(|cx| m.update(cx, |m, cx| m.choose(id, cx))),
            None => false,
        }
    }

    fn agent_dialog(&self, cx: &App) -> Option<Entity<crate::agents::AgentDialog>> {
        self.ws.read(cx).chrome.agent_dialog.as_ref().map(|(d, _)| d.clone())
    }

    fn delete_dialog(&self, cx: &App) -> Option<Entity<crate::agents::DeleteAgentDialog>> {
        self.ws.read(cx).chrome.delete_dialog.as_ref().map(|(d, _)| d.clone())
    }

    fn chars_dialog(&self, cx: &App) -> Option<Entity<crate::agents::CharactersDialog>> {
        self.ws.read(cx).chrome.characters.as_ref().map(|(d, _)| d.clone())
    }

    pub(super) fn open_menu_for(&self, cx: &mut AsyncApp, sid: &str) {
        let sid = sid.to_string();
        self.ws_do(cx, move |ws, window, cx| ws.open_session_menu(sid, point(px(400.), px(40.)), window, cx));
    }

    fn electron_dir(&self, cx: &App) -> std::path::PathBuf {
        self.ws.read(cx).import.electron.clone().unwrap_or_default()
    }
}

/// This process's CPU time so far (`ps -o cputime`, 10 ms resolution).
fn cpu_seconds() -> f64 {
    let out = std::process::Command::new("ps").args(["-o", "cputime=", "-p", &std::process::id().to_string()]).output();
    let s = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    // [[dd-]hh:]mm:ss.cc
    s.rsplit(':').enumerate().map(|(i, p)| p.parse::<f64>().unwrap_or(0.) * 60f64.powi(i as i32)).sum()
}

fn mia_id(cx: &App, ws: &Entity<Workspace>) -> Option<String> {
    ws.read(cx).roster.agents.iter().find(|a| a.name == TEAM_AGENT).map(|a| a.id.clone())
}

pub async fn steps(p: &mut P, cx: &mut AsyncApp) {
    // The demo seeds the team (agents, tasks, the export) before it opens its
    // first session: allow up to a minute in a debug build.
    for _ in 0..450 {
        if cx.update(|cx| p.ws.read(cx).probe_thread().1 >= 8) {
            break;
        }
        p.wait(cx, 100).await;
    }
    p.until_long(cx, "M1 demo session open", |p, cx| p.ws.read(cx).probe_thread().1 >= 8).await;
    p.ws_do(cx, |ws, _, cx| ws.roster_on_focus(true, cx));
    // Tall enough that the roster's Team header (and its "+") is on screen.
    cx.update(|cx| {
        let _ = p.w.update(cx, |_, window, _| window.resize(gpui::size(px(1100.), px(1400.))));
    });
    p.until_long(cx, "team seeded and listed (Mia, Bo)", |p, cx| {
        let ws = p.ws.read(cx);
        ws.roster.agents.iter().any(|a| a.name == TEAM_AGENT) && ws.roster.agents.iter().any(|a| a.name == TEAM_IDLE_AGENT)
    })
    .await;

    // ── CHAR-007 / PREF-005: the Electron data import ───────────────────────
    p.until_long(cx, "CHAR-007 the sandbox electron-export.json was imported", |p, cx| {
        p.ws.read(cx).import.state.source == Some(SourceKind::Export)
    })
    .await;
    p.expect(cx, "CHAR-007 Mia's Electron character (her face, linked to her agent) replaces the interim face", |p, cx| {
        let ws = p.ws.read(cx);
        let Some(id) = mia_id(cx, &p.ws) else { return false };
        let front = ws.roster.agents.iter().find(|a| a.id == id).and_then(|a| a.front_sid.clone()).unwrap_or_default();
        let c = ws.roster.chars.session_character(&front);
        c.id == "electron-mia"
            && c.look == ELECTRON_MIA_LOOK
            && c.agent.as_ref().is_some_and(|a| a.id == id)
            && !ws.roster.chars.characters.iter().any(|c| c.id.starts_with("agent:") && c.name == TEAM_AGENT)
    });
    p.expect(cx, "CHAR-007 a plain session's Electron character shows (Scout)", |p, cx| {
        let sid = p.named_sid(cx, TEAM_PLAIN_RUNNING).unwrap_or_default();
        p.ws.read(cx).roster.chars.session_character(&sid).name == ELECTRON_CHARACTER
    });
    p.expect(cx, "PREF-005 pins kept, tags ignored (D21); files in the Rust data dir", |p, cx| {
        let ws = p.ws.read(cx);
        let data = ws.import.data_dir.clone().unwrap_or_default();
        ws.roster.prefs.other.contains_key("pinnedSessions")
            && !ws.roster.prefs.other.contains_key("sessionTag")
            && !data.join("agent-studio.tags.json").exists()
            && data.join("electron-import.json").is_file()
            && ws.probe_characters_file().contains("electron-scout")
    });
    p.expect(cx, "CHAR-007 where the data came from is said (Characters dialog / About)", |p, cx| {
        studio_core::electron_data::source_line(&p.ws.read(cx).import.state, crate::workspace::now_ms_u64())
            .is_some_and(|s| s.contains("Agent Studio (Electron) 0.6.6") && s.contains("electron-export.json"))
    });
    p.expect(cx, "D10 the Electron folder is the sandbox's, never the real profile", |p, cx| {
        p.electron_dir(cx).starts_with("/tmp")
            || p.electron_dir(cx).starts_with("/private/tmp")
            || p.electron_dir(cx).to_string_lossy().contains("ase-rs-")
    });

    // A change to the source is picked up (here the poll is short-cut).
    let export = cx.update(|cx| p.electron_dir(cx).join("electron-export.json"));
    let text = std::fs::read_to_string(&export).unwrap_or_default();
    let _ = std::fs::write(&export, text.replace("Watches CI", "Watches CI and releases"));
    p.ws_do(cx, |ws, _, cx| ws.electron_check(false, cx));
    p.expect(cx, "CHAR-007 a changed export is re-imported (Scout's role)", |p, cx| {
        p.ws.read(cx).roster.store.get("electron-scout").is_some_and(|c| c.role == "Watches CI and releases")
    });
    p.expect(cx, "CHAR-007 a re-import toast says what changed", |p, cx| {
        p.ws.read(cx).chrome.toasts.iter().any(|t| t.text.starts_with("Imported from Agent Studio (Electron): 1 character"))
    });
    let before = cx.update(|cx| p.ws.read(cx).import.state.imported_at);
    p.ws_do(cx, |ws, _, cx| ws.electron_check(false, cx));
    p.expect(cx, "CHAR-007 an unchanged source isn't imported again", move |p, cx| p.ws.read(cx).import.state.imported_at == before);

    // ── NAV-004 gear menu, UI-006 About ─────────────────────────────────────
    let clicked = p.click_hit(cx, "gear", false).await;
    p.check("NAV-004 click the gear (real click)", clicked, "not painted");
    p.expect(
        cx,
        "NAV-004 New Agent…, —, Skills, Characters, Ticket Patterns, Remote Hosts, (Connect host…, P3-M1), —, (re-import, —), About (no Tags, D21)",
        |p, cx| {
            let got = p.menu_labels_now(cx);
            let mut want: Vec<String> =
                gear_menu().iter().map(|e| if e.is_separator() { "—".into() } else { e.text().to_string() }).collect();
            let hosts = want.iter().position(|l| l == "Remote Hosts").map_or(want.len(), |i| i + 1);
            want.insert(hosts, "Connect host…".into());
            want.insert(want.len() - 1, "Re-import from Agent Studio (Electron)".into());
            want.insert(want.len() - 1, "—".into());
            let strip = |l: &str| l.trim_end_matches(" (disabled)").to_string();
            got.iter().map(|l| strip(l)).collect::<Vec<_>>() == want
        },
    );
    p.check("UI-006 About from the gear menu", p.choose_menu(cx, "About"), "");
    p.wait(cx, 100).await;
    p.expect(
        cx,
        "UI-006 About: Agent Studio, version, description, Vecteezy credit",
        |p, cx| matches!(&p.ws.read(cx).chrome.dialog, Some(crate::chrome::Dialog::About { source: Some(s) }) if s.contains("Electron")),
    );
    p.ws_do(cx, |ws, w, cx| ws.dialog_cancel(w, cx));

    // ── ROSTER-005 "+" → AGENT-001 New agent ────────────────────────────────
    let allowed = cx.update(|cx| p.ws.read(cx).import.data_dir.clone().unwrap_or_default().join("allowed – tiếng Việt"));
    let _ = std::fs::create_dir_all(&allowed);
    let allowed_s = allowed.to_string_lossy().into_owned();
    // An account to pick (ACCT-001): made on the engine like ACCT-002 will.
    let client = cx.update(|cx| p.ws.read(cx).client.clone());
    let acct = client.create_account("Work").ok();
    let clicked = p.click_hit(cx, "team-add", false).await;
    p.check("ROSTER-005 click the Team \"+\" (real click)", clicked, "not painted");
    p.until(cx, "AGENT-001 the New agent dialog opens", |p, cx| p.agent_dialog(cx).is_some_and(|d| d.read(cx).mode == AgentMode::New))
        .await;
    let Some(d) = cx.update(|cx| p.agent_dialog(cx)) else { return p.check("dialog dialog present", false, "") };
    p.expect(cx, "AGENT-001 empty name → Create disabled", |_, cx| !d.read(cx).can_submit(cx));
    p.wait(cx, 100).await;
    p.type_text(cx, "Ticket Assistant");
    p.expect(cx, "AGENT-001 the name is typed into the focused field", |_, cx| d.read(cx).name.read(cx).value() == "Ticket Assistant");
    let look0 = cx.update(|cx| d.read(cx).look);
    p.ws_do(cx, |_, _, cx| d.update(cx, |d, cx| d.shuffle(cx)));
    p.expect(cx, "AGENT-001 Shuffle changes the face, never the owl", move |p, cx| {
        let l = p.agent_dialog(cx).map(|d| d.read(cx).look).unwrap_or("owl");
        l != look0 && l != studio_core::characters::GENERIC_LOOK
    });
    let a2 = allowed_s.clone();
    let d2 = d.clone();
    p.ws_do(cx, move |_, _, cx| {
        d2.update(cx, |d, cx| {
            d.add_folder(&format!("{a2}/"), cx);
            d.add_folder(&a2, cx);
            d.set_gh(true, cx);
        })
    });
    p.expect(cx, "AGENT-002 folder listed once (trailing slash dropped)", |_, cx| d.read(cx).folders == vec![allowed_s.clone()]);
    p.until(cx, "ACCT-001 accounts listed", |_, cx| !d.read(cx).accounts.is_empty()).await;
    p.expect(cx, "ACCT-001 options: own login, the account (not signed in), Add account…", |_, cx| {
        let labels: Vec<String> = d.read(cx).picker().options.into_iter().map(|o| o.label).collect();
        labels == ["Your own Claude login", "Work — not signed in", "Add account…"]
    });
    if let Some(a) = acct.clone() {
        let d3 = d.clone();
        p.ws_do(cx, move |_, w, cx| d3.update(cx, |d, cx| d.choose_account(&a.id, w, cx)));
    }
    p.expect(cx, "ACCT-001 a not-signed-in account: the warning and Sign in", |_, cx| {
        d.read(cx)
            .picker()
            .status
            .is_some_and(|s| s.warn && s.text == "Not signed in: the agent can't work until it is." && s.button == "Sign in")
    });
    let look = cx.update(|cx| d.read(cx).look);
    p.key(cx, "enter");
    p.until_long(cx, "AGENT-001 Enter creates it and opens its front chat", |p, cx| {
        let ws = p.ws.read(cx);
        ws.chrome.agent_dialog.is_none()
            && ws
                .selected
                .as_ref()
                .and_then(|s| ws.sessions.iter().find(|m| &m.id == s))
                .is_some_and(|m| m.name == "Ticket Assistant" && m.agent_id.is_some())
    })
    .await;
    let ta_front = cx.update(|cx| p.ws.read(cx).selected.clone()).unwrap_or_default();
    let ta_id =
        cx.update(|cx| p.ws.read(cx).sessions.iter().find(|m| m.id == ta_front).and_then(|m| m.agent_id.clone())).unwrap_or_default();
    p.expect(cx, "AGENT-001 its character (name, face) is linked to the agent and assigned to the front chat", |p, cx| {
        let c = p.ws.read(cx).roster.store.session_character(&ta_front);
        c.name == "Ticket Assistant" && c.look == look && c.agent.as_ref().is_some_and(|a| a.id == ta_id)
    });
    p.until(cx, "AGENT-001 the agent has the folder, gh and account; it's in Team", |p, cx| {
        let ws = p.ws.read(cx);
        ws.roster.agents.iter().any(|a| {
            a.id == ta_id
                && a.allowed_folders == vec![allowed_s.clone()]
                && a.allow_gh
                && a.account_id == acct.as_ref().map(|x| x.id.clone())
        })
    })
    .await;
    // PERM-006 on a real agent session.
    p.until_long(cx, "PERM-006 the agent's front chat runs in Auto mode", |p, cx| {
        let c = p.ws.read(cx).client.clone();
        c.snapshot(&ta_front).ok().flatten().and_then(|s| s.mode_state).and_then(|m| m.get("currentModeId").cloned()) == Some("auto".into())
    })
    .await;

    // ── SESS-006 the session menu per kind of session ──────────────────────
    let labels = |p: &P, cx: &App, sid: &str| -> (Vec<String>, Vec<String>) {
        let ws = p.ws.read(cx);
        let m = ws.sessions.iter().find(|m| m.id == sid).cloned().unwrap_or_default();
        let want = session_menu(&m, &SessionMenuState::default())
            .iter()
            .map(|e| if e.is_separator() { "—".to_string() } else { e.text().to_string() })
            .collect();
        let got = p
            .menu_labels_now(cx)
            .into_iter()
            .filter(|l| !l.starts_with("  "))
            .map(|l| l.trim_start_matches("› ").trim_end_matches(" (disabled)").to_string())
            .collect();
        (got, want)
    };
    p.open_menu_for(cx, &ta_front);
    p.expect(
        cx,
        "SESS-006 agent front chat: Pin, Mark as unread, Character ▸, Agent settings…, Export agent…, Copy agent to host…, Delete agent…, —, Rename, Regenerate, Restart, —, Delete",
        |p, cx| {
            let (got, want) = labels(p, cx, &ta_front);
            got == want
                && got[..7]
                    == ["Pin", "Mark as unread", "Character", "Agent settings…", "Export agent…", "Copy agent to host…", "Delete agent…"]
        },
    );
    p.ws_do(cx, |ws, _, cx| {
        ws.chrome.menu = None;
        cx.notify();
    });
    let task = cx.update(|cx| p.ws.read(cx).sessions.iter().find(|m| m.agent_task.is_some()).map(|m| m.id.clone())).unwrap_or_default();
    p.open_menu_for(cx, &task);
    p.expect(cx, "SESS-006 agent task: Agent settings… but no Delete agent…", |p, cx| {
        let (got, want) = labels(p, cx, &task);
        got == want && got.contains(&"Agent settings…".to_string()) && !got.contains(&"Delete agent…".to_string())
    });
    p.ws_do(cx, |ws, _, _| ws.chrome.menu = None);
    let plain = cx.update(|cx| p.named_sid(cx, "fix-login-bug")).unwrap_or_default();
    p.open_menu_for(cx, &plain);
    p.expect(cx, "SESS-006 plain session: no agent items", |p, cx| {
        let (got, want) = labels(p, cx, &plain);
        got == want && !got.iter().any(|l| l.contains("agent"))
    });

    // ── CHAR-003 Character ▸ New character… → CHAR-004 dialog ───────────────
    p.check("CHAR-003 Character ▸ New character…", p.choose_menu(cx, "char-new"), "");
    p.wait(cx, 150).await;
    let cd = cx.update(|cx| p.chars_dialog(cx));
    p.check("CHAR-004 the Characters dialog opens", cd.is_some(), "");
    let Some(cd) = cd else { return };
    let new_id = cx.update(|cx| cd.read(cx).selected.clone());
    p.expect(cx, "CHAR-003 on a new nameless character, already assigned to the session", |p, cx| {
        let ws = p.ws.read(cx);
        let c = ws.roster.store.get(&new_id).cloned().unwrap_or_default();
        c.name.is_empty() && ws.roster.store.assignments.get(&plain) == Some(&new_id) && c.look != studio_core::characters::GENERIC_LOOK
    });
    p.wait(cx, 100).await;
    p.type_text(cx, "Rhea");
    p.expect(cx, "CHAR-004 typed name applies immediately (store + roster)", |p, cx| {
        let ws = p.ws.read(cx);
        ws.roster.store.get(&new_id).is_some_and(|c| c.name == "Rhea") && ws.roster.chars.session_character(&plain).name == "Rhea"
    });
    p.ws_do(cx, |_, window, cx| {
        cd.update(cx, |d, cx| {
            d.role.update(cx, |s, cx| s.focus(window, cx));
            d.set_look("koala", cx);
        })
    });
    p.wait(cx, 50).await;
    p.type_text(cx, "Release");
    p.wait(cx, 50).await;
    p.expect(cx, "CHAR-004 role and face apply; 'Assigned to 1 session.'", |p, cx| {
        let v = cd.read(cx).view();
        p.ws.read(cx).roster.store.get(&new_id).is_some_and(|c| c.role == "Release" && c.look == "koala")
            && v.assigned.as_deref() == Some("Assigned to 1 session.")
    });
    p.ws_do(cx, |_, window, cx| cd.update(cx, |d, cx| d.duplicate(window, cx)));
    p.expect(cx, "CHAR-004 Duplicate → 'Rhea 2' selected", |_, cx| cd.read(cx).current().name == "Rhea 2");
    p.ws_do(cx, |_, _, cx| cd.update(cx, |d, cx| d.randomize(cx)));
    p.expect(cx, "CHAR-005 Randomize never picks the owl", |_, cx| cd.read(cx).current().look != "owl");
    let nid = new_id.clone();
    let cd2 = cd.clone();
    p.ws_do(cx, move |_, window, cx| cd2.update(cx, |d, cx| d.select(nid, window, cx)));
    p.ws_do(cx, |_, window, cx| cd.update(cx, |d, cx| d.delete(window, cx)));
    p.expect(cx, "CHAR-004 Delete: its session shows the owl again", |p, cx| {
        let ws = p.ws.read(cx);
        ws.roster.store.get(&new_id).is_none() && ws.roster.chars.session_character(&plain).is_generic()
    });
    p.ws_do(cx, |_, _, cx| cd.update(cx, |_, cx| cx.emit(crate::agents::CharactersEvent::Close)));
    p.expect(cx, "CHAR-004 Done closes it", |p, cx| p.chars_dialog(cx).is_none());
    // Character ▸ <name> and Generic.
    p.open_menu_for(cx, &plain);
    p.check("CHAR-003 Character ▸ Scout", p.choose_menu(cx, "char:electron-scout"), "");
    p.expect(cx, "CHAR-003 assigned (persisted)", |p, cx| {
        let ws = p.ws.read(cx);
        ws.roster.chars.session_character(&plain).name == ELECTRON_CHARACTER && ws.probe_characters_file().contains(&plain)
    });
    p.open_menu_for(cx, &plain);
    p.expect(cx, "CHAR-003 the submenu lists faces with Scout checked", |p, cx| {
        p.menu_labels_now(cx).iter().any(|l| l.trim() == format!("{ELECTRON_CHARACTER} · Watches CI and releases ✓"))
    });
    p.check("CHAR-003 Character ▸ Generic", p.choose_menu(cx, "char-generic"), "");
    p.expect(cx, "CHAR-003 Generic reverts to the owl", |p, cx| p.ws.read(cx).roster.chars.session_character(&plain).is_generic());

    // ── AGENT-004 Agent settings ────────────────────────────────────────────
    p.open_menu_for(cx, &ta_front);
    p.check("AGENT-004 session menu → Agent settings…", p.choose_menu(cx, "agent-settings"), "");
    p.until(cx, "AGENT-004 settings loaded", |p, cx| p.agent_dialog(cx).is_some_and(|d| d.read(cx).agent.is_some())).await;
    let Some(d) = cx.update(|cx| p.agent_dialog(cx)) else { return p.check("settings dialog present", false, "") };
    p.expect(cx, "AGENT-004 '<name>: settings', host and home; Save disabled", |_, cx| {
        let t = d.read(cx).texts();
        t.title == "Ticket Assistant: settings"
            && t.detail.is_some_and(|x| x.starts_with("Lives on local · home "))
            && !d.read(cx).can_submit(cx)
    });
    p.ws_do(cx, |_, _, cx| d.update(cx, |d, cx| d.set_gh(false, cx)));
    p.expect(cx, "AGENT-004 a change enables Save and shows 'Saving restarts its idle sessions…'", |_, cx| {
        d.read(cx).can_submit(cx) && d.read(cx).texts().restart_note.is_some()
    });
    p.ws_do(cx, |_, _, cx| d.update(cx, |d, cx| d.submit(cx)));
    p.until_long(cx, "AGENT-004 Save closes the dialog", |p, cx| p.agent_dialog(cx).is_none()).await;
    p.until(cx, "AGENT-003 gh unticked is saved on the engine", |p, cx| {
        p.ws.read(cx).roster.agents.iter().any(|a| a.id == ta_id && !a.allow_gh)
    })
    .await;
    p.ws_do(cx, |ws, w, cx| ws.open_agent_settings("nope-000000".into(), w, cx));
    p.until(cx, "AGENT-004 unknown agent: 'This agent was not found. Is its host connected?'", |p, cx| {
        p.agent_dialog(cx).is_some_and(|d| d.read(cx).error.as_deref() == Some(studio_core::agents::NOT_FOUND))
    })
    .await;
    p.ws_do(cx, |ws, _, cx| {
        ws.chrome.agent_dialog = None;
        cx.notify();
    });

    // ── MEDIA-003 on a real agent: an image from its allowed folder ─────────
    let png = allowed.join("chart.png");
    let _ = std::fs::write(&png, crate::workspace::demo_png(120, 80));
    let tf = ta_front.clone();
    p.ws_do(cx, move |ws, w, cx| ws.probe_select(tf, w, cx));
    p.until(cx, "MEDIA-003 the agent's allowed folder is an image root", |p, cx| {
        let tv = p.ws.read(cx).probe_thread_view();
        tv.read(cx).probe_media_roots().1.iter().any(|r| r == &allowed.to_string_lossy())
    })
    .await;
    let png_s = png.to_string_lossy().into_owned();
    let ps = png_s.clone();
    p.ws_do(cx, move |ws, _, cx| ws.probe_prompt(&format!("![chart](<{ps}>)"), cx));
    p.until_long(cx, "MEDIA-003 the reply's image from the allowed folder decodes", |p, cx| {
        let tv = p.ws.read(cx).probe_thread_view();
        let store = tv.read(cx).image_store();
        let s = store.read(cx);
        tv.read(cx).image_refs().iter().any(|(_, r)| r.raw == png_s && matches!(s.peek(r.key), Some(crate::images::Slot::Ready(_))))
    })
    .await;

    // ── ROSTER-007 a not-running agent's menu ───────────────────────────────
    p.ws_do(cx, |ws, _, cx| {
        ws.chrome.menu = None;
        cx.notify();
    });
    let bo_key = cx.update(|cx| {
        let ws = p.ws.read(cx);
        roster_model(&ws.sessions, &ws.roster.attention, &ws.roster.chars, ws.selected.as_deref(), now_ms())
            .team
            .iter()
            .find(|g| matches!(&g.head, HeadView::Agent { name, .. } if name == TEAM_IDLE_AGENT))
            .map(|g| format!("agent-{}", g.character_id))
    });
    match bo_key {
        Some(k) => {
            let ok = p.click_hit(cx, &k, true).await;
            p.check("ROSTER-007 right-click Bo's not-running row (real)", ok, "");
            let got = cx.update(|cx| p.menu_labels_now(cx));
            p.check(
                "ROSTER-007 its menu: Agent settings…, Export…, Copy to host… (disabled until Phase 3), —, Delete agent…",
                got == ["Agent settings…", "Export…", "Copy to host… (disabled)", "—", "Delete agent…"],
                &format!("{got:?}"),
            );
            p.ws_do(cx, |ws, _, _| ws.chrome.menu = None);
        }
        None => p.check("ROSTER-007 Bo's row", false, "not listed"),
    }

    // ── AGENT-005 Delete agent ──────────────────────────────────────────────
    let id = ta_id.clone();
    p.ws_do(cx, move |ws, w, cx| ws.open_agent_settings(id, w, cx));
    p.until(cx, "AGENT-005 settings open (danger zone)", |p, cx| p.agent_dialog(cx).is_some_and(|d| d.read(cx).agent.is_some())).await;
    let id = ta_id.clone();
    p.ws_do(cx, move |ws, w, cx| ws.ask_delete_agent(id, w, cx));
    p.until(cx, "AGENT-005 confirmation loaded", |p, cx| p.delete_dialog(cx).is_some_and(|d| d.read(cx).agent.is_some())).await;
    let Some(dd) = cx.update(|cx| p.delete_dialog(cx)) else { return p.check("delete dialog present", false, "") };
    p.expect(cx, "AGENT-005 names the agent, the .trash path, branches kept", |_, cx| {
        let t = dd.read(cx).texts();
        t.title == "Delete agent “Ticket Assistant”?"
            && t.lines[1].contains("/.trash, not erased.")
            && t.lines[2].starts_with("Branches are kept")
    });
    p.ws_do(cx, |_, _, cx| dd.update(cx, |d, cx| d.confirm(cx)));
    p.until_long(cx, "AGENT-005 its sessions disappear and its chat closes", |p, cx| {
        let ws = p.ws.read(cx);
        !ws.sessions.iter().any(|m| m.agent_id.as_deref() == Some(ta_id.as_str())) && ws.selected.as_deref() != Some(ta_front.as_str())
    })
    .await;
    p.expect(cx, "AGENT-005 it leaves Team (character removed) and the settings dialog closes", |p, cx| {
        let ws = p.ws.read(cx);
        !ws.roster.store.characters.iter().any(|c| c.agent.as_ref().is_some_and(|a| a.id == ta_id))
            && ws.chrome.agent_dialog.is_none()
            && ws.chrome.delete_dialog.is_none()
    });
    // Gone from its host: "Remove from team".
    let gone = ta_id.clone();
    p.ws_do(cx, move |ws, _, cx| {
        ws.roster.store.add_character(studio_core::characters::Character {
            id: "ghost-char".into(),
            name: "Ghost".into(),
            look: "bat".into(),
            agent: Some(studio_core::characters::AgentRef { id: gone, host: None }),
            ..Default::default()
        });
        ws.roster_store_changed(cx);
    });
    let id = ta_id.clone();
    p.ws_do(cx, move |ws, w, cx| ws.ask_delete_agent(id, w, cx));
    p.until(cx, "AGENT-005 'It no longer exists on local. Remove it from the Team list?'", |p, cx| {
        p.delete_dialog(cx).is_some_and(|d| {
            let t = d.read(cx).texts();
            t.missing.as_deref() == Some("It no longer exists on local. Remove it from the Team list?") && t.confirm == "Remove from team"
        })
    })
    .await;
    let Some(dd) = cx.update(|cx| p.delete_dialog(cx)) else { return p.check("delete dialog present", false, "") };
    p.ws_do(cx, |_, _, cx| dd.update(cx, |d, cx| d.confirm(cx)));
    p.expect(cx, "AGENT-005 'Remove from team' drops its character", |p, cx| p.ws.read(cx).roster.store.get("ghost-char").is_none());

    // ── D12 motion paused in the background, and what it costs ──────────────
    p.ws_do(cx, |ws, _, cx| ws.roster_on_focus(true, cx));
    p.wait(cx, 300).await;
    let a0 = cx.update(|cx| p.ws.read(cx).roster.anim_frames);
    let c0 = cpu_seconds();
    p.wait(cx, 3000).await;
    let (a1, c1) = (cx.update(|cx| p.ws.read(cx).roster.anim_frames), cpu_seconds());
    let diag = cx.update(|cx| {
        let r = &p.ws.read(cx).roster;
        format!("focused={} reduced={} moving={}", r.focused, r.reduced_motion, r.moving())
    });
    p.check(&format!("D12 focused: avatars move ({} frames in 3 s)", a1 - a0), a1 - a0 >= 20, &diag);
    p.ws_do(cx, |ws, _, cx| ws.roster_on_focus(false, cx));
    p.wait(cx, 300).await;
    let b0 = cx.update(|cx| p.ws.read(cx).roster.anim_frames);
    let d0 = cpu_seconds();
    p.wait(cx, 3000).await;
    let (b1, d1) = (cx.update(|cx| p.ws.read(cx).roster.anim_frames), cpu_seconds());
    let still = p.ws_do(cx, |ws, _, _| ws.roster.frame_for("probe-bg", Some(Motion::Busy))).unwrap_or(studio_core::motion::STILL);
    p.check(
        &format!("D12 unfocused: no ticking, still faces ({} frames in 3 s)", b1 - b0),
        b1 - b0 <= 1 && still == studio_core::motion::STILL,
        "",
    );
    // The P2-M1 behaviour for comparison (kept moving in the background).
    p.ws_do(cx, |ws, _, cx| {
        ws.roster.animate_unfocused = true;
        cx.notify();
    });
    p.wait(cx, 300).await;
    let e0 = cpu_seconds();
    p.wait(cx, 3000).await;
    let e1 = cpu_seconds();
    p.ws_do(cx, |ws, _, cx| {
        ws.roster.animate_unfocused = false;
        cx.notify();
    });
    let pct = |a: f64, b: f64| (b - a) / 3.0 * 100.0;
    eprintln!(
        "[probe] INFO CPU (one core, {} build): focused + animating {:.1} %, background before D12 {:.1} %, background now {:.1} %",
        if cfg!(debug_assertions) { "debug" } else { "release" },
        pct(c0, c1),
        pct(e0, e1),
        pct(d0, d1)
    );
    p.ws_do(cx, |ws, _, cx| ws.roster_on_focus(true, cx));
    p.wait(cx, 300).await;
    let f0 = cx.update(|cx| p.ws.read(cx).roster.anim_frames);
    p.wait(cx, 1000).await;
    let f1 = cx.update(|cx| p.ws.read(cx).roster.anim_frames);
    p.check(&format!("D12 focus again: motion resumes ({} frames/s)", f1 - f0), f1 - f0 >= 5, "");

    // ── CHAR-007 LevelDB fallback (an Electron build without the export) ────
    let dir = cx.update(|cx| p.electron_dir(cx));
    let _ = std::fs::remove_file(dir.join("electron-export.json"));
    let ldb = dir.join("Local Storage/leveldb");
    let _ = std::fs::create_dir_all(&ldb);
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../host/tests/fixtures/electron-leveldb");
    for e in std::fs::read_dir(&fixture).into_iter().flatten().flatten() {
        let _ = std::fs::copy(e.path(), ldb.join(e.file_name()));
    }
    let snap = |d: &std::path::Path| {
        let mut v: Vec<_> =
            std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| (e.file_name(), std::fs::read(e.path()).ok())).collect();
        v.sort();
        v
    };
    let before = snap(&ldb);
    p.ws_do(cx, |ws, _, cx| ws.electron_check(false, cx));
    p.expect(cx, "CHAR-007 without the export the LevelDB is read (source says so)", |p, cx| {
        let ws = p.ws.read(cx);
        ws.import.state.source == Some(SourceKind::LevelDb) && ws.roster.store.get("c2").is_some_and(|c| c.name == "Bo")
    });
    p.expect(cx, "D10 Electron's LevelDB folder is left exactly as it was (no LOCK, no new files)", move |_, _| snap(&ldb) == before);
    let _ = point::<Pixels>;
}
