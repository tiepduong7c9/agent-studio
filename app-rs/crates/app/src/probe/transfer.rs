//! `AGENT_STUDIO_PROBE=transfer` (P2-M8): AGENT-008 Export from a not-running
//! agent's menu (real right-click, history toggle, the file streamed into the
//! sandbox, "Left out"), busy refusal, the Settings dialog's "Move to another
//! host" row, AGENT-009 Import from the Team "…" (a non-ASCII agent with a face
//! and two allowed folders, one gone: flagged, removed with a real click, a
//! typed new name, Import, the character re-created, Open its chat, the files
//! compared), a file that isn't an archive, and AGENT-010 Copy to host: refused
//! without another host (Phase 3), then the whole flow against the same
//! sandboxed daemon (probe-only `copy_to_self`) up to "Delete the original".
//! The native file dialogs can't be driven: the probe hands the dialogs a path.

use super::P;
use crate::transfer::{AgentTarget, ExportDialog, ImportDialog};
use crate::workspace::{TEAM_AGENT, TEAM_IDLE_AGENT};
use engine_client::api::AgentEdit;
use gpui::{px, App, AsyncApp, Entity};
use std::path::{Path, PathBuf};
use studio_core::characters::{AgentRef, Character};
use studio_core::roster::{roster_model, HeadView};
use studio_core::session::now_ms;
use studio_core::transfer::{self as logic, Phase};

const VN: &str = "Trợ lý – ⌘ 🚀";
const VN_NEW: &str = "Trợ lý mới – ⌘";
const ROLE_MD: &str = "# Trợ lý\n## Job\nDời đồ – ⌘ 🚀\n";

impl P {
    fn export_dialog(&self, cx: &App) -> Option<Entity<ExportDialog>> {
        self.ws.read(cx).chrome.export_dialog.as_ref().map(|(d, _)| d.clone())
    }

    fn import_dialog(&self, cx: &App) -> Option<Entity<ImportDialog>> {
        self.ws.read(cx).chrome.import_dialog.as_ref().map(|(d, _)| d.clone())
    }

    fn agent_named(&self, cx: &App, name: &str) -> Option<engine_client::api::AgentInfo> {
        self.ws.read(cx).roster.agents.iter().find(|a| a.name == name).cloned()
    }

    fn row_key(&self, cx: &App, agent_name: &str) -> Option<String> {
        let ws = self.ws.read(cx);
        roster_model(&ws.sessions, &ws.roster.attention, &ws.roster.chars, ws.selected.as_deref(), now_ms())
            .team
            .iter()
            .find(|g| matches!(&g.head, HeadView::Agent { name, .. } if name == agent_name))
            .map(|g| format!("agent-{}", g.character_id))
    }

    /// Poll for up to 90 s: an export / import walks a whole agent home (git
    /// commit, tar, gzip), which can take long on a loaded machine.
    async fn until_slow(&mut self, cx: &mut AsyncApp, what: &str, f: impl Fn(&P, &mut App) -> bool) {
        for _ in 0..900 {
            if cx.update(|cx| f(self, cx)) {
                return self.check(what, true, "");
            }
            self.wait(cx, 100).await;
        }
        let detail = cx.update(|cx| {
            let e = self.export_dialog(cx).and_then(|d| d.read(cx).error.clone());
            let i = self.import_dialog(cx).and_then(|d| d.read(cx).error.clone());
            format!("export error {e:?}, import error {i:?}")
        });
        self.check(what, false, &detail);
    }

    fn import_do(&self, cx: &mut AsyncApp, f: impl FnOnce(&mut ImportDialog, &mut gpui::Window, &mut gpui::Context<ImportDialog>)) {
        let Some(d) = cx.update(|cx| self.import_dialog(cx)) else { return };
        cx.update(|cx| {
            let _ = self.w.update(cx, |_, window, cx| d.update(cx, |d, cx| f(d, window, cx)));
        });
    }
}

fn read(home: &str, rel: &str) -> Option<String> {
    std::fs::read_to_string(Path::new(home).join(rel)).ok()
}

pub async fn steps(p: &mut P, cx: &mut AsyncApp) {
    for _ in 0..450 {
        if cx.update(|cx| p.ws.read(cx).probe_thread().1 >= 8) {
            break;
        }
        p.wait(cx, 100).await;
    }
    p.until_long(cx, "M1 demo session open", |p, cx| p.ws.read(cx).probe_thread().1 >= 8).await;
    p.ws_do(cx, |ws, _, cx| ws.roster_on_focus(true, cx));
    cx.update(|cx| {
        let _ = p.w.update(cx, |_, window, _| window.resize(gpui::size(px(1100.), px(1400.))));
    });
    p.until_long(cx, "team seeded and listed (Mia, Bo)", |p, cx| {
        p.agent_named(cx, TEAM_AGENT).is_some() && p.agent_named(cx, TEAM_IDLE_AGENT).is_some()
    })
    .await;
    let root = cx.update(|cx| p.ws.read(cx).probe_sandbox_root()).unwrap_or_else(std::env::temp_dir);
    let out = root.join("Tải xuống – ⌘");
    std::fs::create_dir_all(&out).ok();
    let client = cx.update(|cx| p.ws.read(cx).client.clone());

    // ── ROSTER-007 / AGENT-008: Export… from Bo's not-running row ───────────
    let bo_key = cx.update(|cx| p.row_key(cx, TEAM_IDLE_AGENT)).unwrap_or_default();
    let ok = p.click_hit(cx, &bo_key, true).await;
    p.check("ROSTER-007 right-click Bo's row (real)", ok, &bo_key);
    let got = cx.update(|cx| p.menu_labels_now(cx));
    p.check(
        "ROSTER-007 menu: Agent settings…, Export…, Copy to host… (disabled until Phase 3), —, Delete agent…",
        got == ["Agent settings…", "Export…", "Copy to host… (disabled)", "—", "Delete agent…"],
        &format!("{got:?}"),
    );
    let copied = p.choose_menu(cx, "agent-copy");
    p.check("AGENT-010 Copy to host… is disabled until Phase 3 (no other host)", !copied, "");
    p.check("AGENT-010 nothing opened", cx.update(|cx| p.import_dialog(cx).is_none()), "");
    let ok = p.choose_menu(cx, "agent-export");
    p.check("AGENT-008 Export… chosen", ok, "");
    p.until(cx, "AGENT-008 the export dialog found Bo", |p, cx| p.export_dialog(cx).is_some_and(|d| d.read(cx).agent.is_some())).await;
    p.expect(cx, "AGENT-008 title, what moves, history ticked", |p, cx| {
        let d = p.export_dialog(cx).unwrap();
        let d = d.read(cx);
        d.texts().title == format!("Export “{TEAM_IDLE_AGENT}”") && d.history && d.can_export()
    });
    p.click_hit(cx, "transfer-history", false).await;
    p.expect(cx, "AGENT-008 Include history unticks (real click)", |p, cx| p.export_dialog(cx).is_some_and(|d| !d.read(cx).history));
    p.click_hit(cx, "transfer-history", false).await;
    p.expect(cx, "AGENT-008 … and ticks again", |p, cx| p.export_dialog(cx).is_some_and(|d| d.read(cx).history));
    p.shot(cx, "p2-m8-export.png").await;
    let bo_file = out.join(logic::export_file_name(TEAM_IDLE_AGENT));
    if let Some(d) = cx.update(|cx| p.export_dialog(cx)) {
        let f = bo_file.clone();
        cx.update(|cx| d.update(cx, |d, cx| d.export_to(f, cx)));
    }
    p.until_slow(cx, "AGENT-008 saved", |p, cx| p.export_dialog(cx).is_some_and(|d| d.read(cx).done.is_some())).await;
    p.expect(cx, "AGENT-008 the file is a gzip of the reported size, no .part left", |p, cx| {
        let d = p.export_dialog(cx).unwrap();
        let size = d.read(cx).done.as_ref().map_or(0, |x| x.1);
        let bytes = std::fs::read(&bo_file).unwrap_or_default();
        bytes.len() as u64 == size
            && bytes.starts_with(&[0x1f, 0x8b])
            && !out.join(format!("{}.part", logic::export_file_name(TEAM_IDLE_AGENT))).exists()
    });
    p.expect(cx, "AGENT-008 'Saved to <path> (<size>)'", |p, cx| {
        let t = p.export_dialog(cx).unwrap().read(cx).texts();
        t.detail.starts_with("Saved to ") && t.detail.contains("Tải xuống – ⌘") && t.detail.contains(" KB)")
    });
    if cx.update(|cx| p.export_dialog(cx).is_some_and(|d| d.read(cx).done.as_ref().is_some_and(|x| !x.2.is_empty()))) {
        p.click_hit(cx, "transfer-skipped", false).await;
        p.expect(cx, "AGENT-008 'Left out (N)' opens (real click)", |p, cx| p.export_dialog(cx).is_some_and(|d| d.read(cx).show_skipped));
        p.shot(cx, "p2-m8-export-saved.png").await;
    }
    p.click_hit(cx, "transfer-done", false).await;
    p.expect(cx, "AGENT-008 Done closes it", |p, cx| p.export_dialog(cx).is_none());

    // ── AGENT-008 refused while busy ────────────────────────────────────────
    let mia = cx.update(|cx| p.agent_named(cx, TEAM_AGENT)).unwrap();
    let front = mia.front_sid.clone().unwrap_or_default();
    {
        let (c, f) = (client.clone(), front.clone());
        cx.background_executor().spawn(async move { c.prompt_text(&f, "slow") }).await.ok();
    }
    p.until_long(cx, "Mia's chat working", |p, cx| {
        p.ws.read(cx).sessions.iter().any(|s| s.id == front && s.claude_status.as_deref() == Some("working"))
    })
    .await;
    let t = AgentTarget { id: mia.id.clone(), host: None };
    p.ws_do(cx, move |ws, w, cx| ws.open_export(t, w, cx));
    p.until(cx, "AGENT-008 Mia's export dialog", |p, cx| p.export_dialog(cx).is_some_and(|d| d.read(cx).agent.is_some())).await;
    // Mia's seeded task runs too, so it may read "its chat and tasks are running".
    p.expect(cx, "AGENT-008 busy: 'Mia is busy (its chat … running)…', Export… disabled", |p, cx| {
        p.export_dialog(cx).is_some_and(|d| {
            let d = d.read(cx);
            d.busy_now().is_some_and(|b| b.starts_with("Mia is busy (its chat") && b.ends_with("Wait until it is idle, then try again."))
                && !d.can_export()
        })
    });
    p.shot(cx, "p2-m8-export-busy.png").await;
    let t = AgentTarget { id: mia.id.clone(), host: None };
    p.ws_do(cx, move |ws, w, cx| ws.open_copy(t, w, cx));
    p.until(cx, "AGENT-010 Copy refused while busy", |p, cx| {
        p.import_dialog(cx).is_some_and(|d| d.read(cx).error.as_deref().is_some_and(|e| e.starts_with("Mia is busy")))
    })
    .await;
    p.ws_do(cx, |ws, _, cx| {
        ws.chrome.import_dialog = None;
        ws.chrome.export_dialog = None;
        cx.notify();
    });
    {
        let (c, f) = (client.clone(), front.clone());
        cx.background_executor().spawn(async move { c.cancel(&f) }).await.ok();
    }

    // ── "Move to another host" in Agent settings ────────────────────────────
    let bo = cx.update(|cx| p.agent_named(cx, TEAM_IDLE_AGENT)).unwrap();
    let id = bo.id.clone();
    p.ws_do(cx, move |ws, w, cx| ws.open_agent_settings(id, w, cx));
    p.until(cx, "settings loaded", |p, cx| p.ws.read(cx).chrome.agent_dialog.as_ref().is_some_and(|(d, _)| d.read(cx).agent.is_some()))
        .await;
    p.click_hit(cx, "agent-export", false).await;
    p.until(cx, "AGENT-008 Settings → Export… opens the export dialog (real click)", |p, cx| {
        p.export_dialog(cx).is_some() && p.ws.read(cx).chrome.agent_dialog.is_none()
    })
    .await;
    p.key(cx, "escape");
    p.until(cx, "AGENT-008 Escape closes it", |p, cx| p.export_dialog(cx).is_none()).await;

    // ── AGENT-009 Import: a non-ASCII agent with a face and two folders ─────
    let keep = root.join("dự-án – ⌘");
    let gone = root.join("sẽ-xoá");
    std::fs::create_dir_all(&keep).ok();
    std::fs::create_dir_all(&gone).ok();
    let made = {
        let c = client.clone();
        let edit =
            AgentEdit { folders: vec![keep.to_string_lossy().into(), gone.to_string_lossy().into()], allow_gh: true, account_id: None };
        cx.background_executor().spawn(async move { c.create_agent_with(VN, "Dời đồ giữa các máy", &edit) }).await
    };
    let Ok(made) = made else {
        p.check("AGENT-009 a non-ASCII agent made", false, &format!("{:?}", made.err().map(|e| e.message)));
        return;
    };
    let src = made.agent;
    for _ in 0..100 {
        if Path::new(&src.home).join(".git/HEAD").exists() {
            break;
        }
        p.wait(cx, 50).await;
    }
    std::fs::write(Path::new(&src.home).join("ROLE.md"), ROLE_MD).ok();
    std::fs::write(Path::new(&src.home).join("state/ghi chú.txt"), "trạng thái 🚀\n").ok();
    let sid = made.session.id.clone();
    let src_id = src.id.clone();
    p.ws_do(cx, move |ws, _, cx| {
        let c = Character {
            id: "probe-vn".into(),
            name: VN.into(),
            role: "Phát hành".into(),
            look: "panda".into(),
            agent: Some(AgentRef { id: src_id, host: None }),
            ..Default::default()
        };
        ws.roster.store.add_character(c);
        ws.roster.store.assign(&sid, Some("probe-vn"));
        ws.roster_store_changed(cx);
        ws.refresh_agents(cx);
    });
    let vn_file = out.join(logic::export_file_name(VN));
    let t = AgentTarget { id: src.id.clone(), host: None };
    p.ws_do(cx, move |ws, w, cx| ws.open_export(t, w, cx));
    p.until(cx, "AGENT-008 the export dialog found the Vietnamese agent", |p, cx| {
        p.export_dialog(cx).is_some_and(|d| d.read(cx).agent.is_some())
    })
    .await;
    if let Some(d) = cx.update(|cx| p.export_dialog(cx)) {
        let f = vn_file.clone();
        cx.update(|cx| d.update(cx, |d, cx| d.export_to(f, cx)));
    }
    p.until_slow(cx, "AGENT-008 the Vietnamese agent saved", |p, cx| p.export_dialog(cx).is_some_and(|d| d.read(cx).done.is_some())).await;
    p.ws_do(cx, |ws, _, cx| {
        ws.chrome.export_dialog = None;
        cx.notify();
    });
    std::fs::remove_dir_all(&gone).ok();

    // The Team "…" menu (real click) and the gear's item.
    let ok = p.click_hit(cx, "team-more", false).await;
    p.check("AGENT-009 Team '…' (real click)", ok, "");
    let got = cx.update(|cx| p.menu_labels_now(cx));
    p.check("AGENT-009 Team menu: New agent…, Import agent…", got == ["New agent…", "Import agent…"], &format!("{got:?}"));
    p.ws_do(cx, |ws, _, _| ws.chrome.menu = None);
    p.expect(cx, "AGENT-009 the gear has Import Agent…", |_, _| {
        studio_core::agents::gear_menu().iter().any(|e| e.text() == "Import Agent…")
    });
    let f = vn_file.clone();
    p.ws_do(cx, move |ws, w, cx| ws.open_import(Some(f), w, cx));
    p.until_slow(cx, "AGENT-009 staged and previewed", |p, cx| p.import_dialog(cx).is_some_and(|d| d.read(cx).phase == Phase::Form)).await;
    p.wait(cx, 200).await;
    p.expect(cx, "AGENT-009 name '<name> (2)', the folder rows (gone one flagged), gh from the archive", |p, cx| {
        let d = p.import_dialog(cx).unwrap();
        let d = d.read(cx);
        let rows = d.rows_now(cx);
        d.name_now(cx) == format!("{VN} (2)")
            && rows.len() == 2
            && !logic::row_flagged(&rows[0])
            && logic::row_flagged(&rows[1])
            && d.allow_gh
            && d.stage.as_ref().is_some_and(|s| s.preview.name_taken)
    });
    p.expect(cx, "AGENT-009 Import disabled: 'A folder doesn’t exist on the target host…'", |p, cx| {
        let d = p.import_dialog(cx).unwrap();
        let d = d.read(cx);
        !d.can_import(cx) && d.blockers(cx) == ["A folder doesn’t exist on the target host: change its path or remove it."]
    });
    p.shot(cx, "p2-m8-import-form.png").await;
    p.import_do(cx, |d, w, cx| d.set_row_target(1, "/Users/tiếp/khác – ⌘", w, cx));
    p.expect(cx, "AGENT-009 an edited target is no longer flagged", |p, cx| {
        let d = p.import_dialog(cx).unwrap();
        let d = d.read(cx);
        d.rows_now(cx).get(1).is_some_and(|r| !logic::row_flagged(r)) && d.blockers(cx).is_empty()
    });
    let g = gone.to_string_lossy().to_string();
    p.import_do(cx, move |d, w, cx| d.set_row_target(1, &g, w, cx));
    p.expect(cx, "AGENT-009 … and flagged again when set back", |p, cx| {
        let d = p.import_dialog(cx).unwrap();
        d.read(cx).rows_now(cx).get(1).is_some_and(logic::row_flagged)
    });
    p.click_hit(cx, "transfer-row-toggle-1", false).await;
    p.expect(cx, "AGENT-009 removing the gone folder (real click) enables Import", |p, cx| {
        let d = p.import_dialog(cx).unwrap();
        let d = d.read(cx);
        d.rows_now(cx).get(1).is_some_and(|r| r.removed) && d.can_import(cx)
    });
    p.import_do(cx, |d, w, cx| d.focus_name(w, cx));
    p.clear(cx);
    p.type_text(cx, VN_NEW);
    p.expect(cx, "AGENT-009 a typed name (Vietnamese, ⌘)", |p, cx| {
        p.import_dialog(cx).is_some_and(|d| d.read(cx).name_now(cx) == VN_NEW)
    });
    p.click_hit(cx, "transfer-import", false).await;
    p.until_slow(cx, "AGENT-009 Imported", |p, cx| p.import_dialog(cx).is_some_and(|d| d.read(cx).phase == Phase::Done)).await;
    p.until(cx, "AGENT-009 the new agent is on the team with the archive's face", |p, cx| {
        let ws = p.ws.read(cx);
        let Some(a) = ws.roster.agents.iter().find(|a| a.name == VN_NEW) else { return false };
        ws.roster
            .store
            .characters
            .iter()
            .any(|c| c.agent.as_ref().is_some_and(|r| r.id == a.id) && c.look == "panda" && c.role == "Phát hành")
    })
    .await;
    let new = cx.update(|cx| p.agent_named(cx, VN_NEW)).unwrap_or_default();
    p.check(
        "AGENT-009 new id, one folder, ROLE.md / state copied, the original untouched",
        new.id != src.id
            && new.allowed_folders == [keep.to_string_lossy().to_string()]
            && read(&new.home, "ROLE.md").as_deref() == Some(ROLE_MD)
            && read(&new.home, "state/ghi chú.txt").is_some()
            && cx.update(|cx| p.agent_named(cx, VN)).is_some(),
        &format!("{new:?}"),
    );
    p.shot(cx, "p2-m8-imported.png").await;
    p.click_hit(cx, "transfer-open", false).await;
    p.until_long(cx, "AGENT-009 Open its chat starts its front chat (real click)", |p, cx| {
        let ws = p.ws.read(cx);
        ws.chrome.import_dialog.is_none()
            && ws
                .selected
                .as_ref()
                .is_some_and(|s| ws.sessions.iter().any(|m| &m.id == s && m.agent_id.as_deref() == Some(new.id.as_str())))
    })
    .await;

    // ── AGENT-009 a file that isn't an agent archive ────────────────────────
    let junk = out.join("ảnh – ⌘.agent-studio-agent");
    std::fs::write(&junk, "not an archive 🚀").ok();
    let f = junk.clone();
    p.ws_do(cx, move |ws, w, cx| ws.open_import(Some(f), w, cx));
    p.until_long(cx, "AGENT-009 'Not an Agent Studio agent file…'", |p, cx| {
        p.import_dialog(cx).is_some_and(|d| d.read(cx).error.as_deref().is_some_and(|e| e.contains("Not an Agent Studio agent file")))
    })
    .await;
    p.expect(cx, "AGENT-009 nothing to import", |p, cx| p.import_dialog(cx).is_some_and(|d| !d.read(cx).can_import(cx)));
    p.shot(cx, "p2-m8-import-error.png").await;
    p.key(cx, "escape");
    p.until(cx, "AGENT-009 Escape closes it", |p, cx| p.import_dialog(cx).is_none()).await;

    // ── AGENT-010 Copy to host ──────────────────────────────────────────────
    let t = AgentTarget { id: bo.id.clone(), host: None };
    p.ws_do(cx, move |ws, w, cx| ws.open_copy(t, w, cx));
    p.until(cx, "AGENT-010 'There is no other host…' (Phase 3)", |p, cx| {
        p.import_dialog(cx).is_some_and(|d| d.read(cx).error.as_deref() == Some(logic::NO_OTHER_HOST))
    })
    .await;
    p.ws_do(cx, |ws, _, cx| {
        ws.chrome.import_dialog = None;
        ws.chrome.copy_to_self = true;
        cx.notify();
    });
    let id = bo.id.clone();
    p.ws_do(cx, move |ws, w, cx| ws.open_agent_row_menu(id, gpui::point(px(200.), px(300.)), w, cx));
    p.wait(cx, 100).await;
    let got = cx.update(|cx| p.menu_labels_now(cx));
    p.check("AGENT-010 with a target the item is enabled", got.iter().any(|l| l == "Copy to host…"), &format!("{got:?}"));
    let ok = p.choose_menu(cx, "agent-copy");
    p.check("AGENT-010 with a target, Copy to host… is enabled (probe: this computer)", ok, "");
    p.until_slow(cx, "AGENT-010 exported, staged, previewed", |p, cx| p.import_dialog(cx).is_some_and(|d| d.read(cx).phase == Phase::Form))
        .await;
    let temp: Option<PathBuf> = cx.update(|cx| p.import_dialog(cx).and_then(|d| d.read(cx).source_file()));
    p.expect(cx, "AGENT-010 'Copy “Bo Builder” to another host', 'Copy to', a temp file", |p, cx| {
        p.import_dialog(cx).is_some_and(|d| {
            let c = d.read(cx).chrome();
            c.title == format!("Copy “{TEAM_IDLE_AGENT}” to another host")
                && c.host_label == "Copy to"
                && c.button == "Copy"
                && temp.as_ref().is_some_and(|t| t.exists())
        })
    });
    p.shot(cx, "p2-m8-copy.png").await;
    p.click_hit(cx, "transfer-import", false).await;
    p.until_slow(cx, "AGENT-010 Copied", |p, cx| p.import_dialog(cx).is_some_and(|d| d.read(cx).phase == Phase::Done)).await;
    p.expect(cx, "AGENT-010 'Copied', Delete the original unticked", |p, cx| {
        p.import_dialog(cx).is_some_and(|d| d.read(cx).chrome().done_title == "Copied" && !d.read(cx).delete_original)
    });
    p.click_hit(cx, "transfer-delete-original", false).await;
    p.expect(cx, "AGENT-010 Delete the original ticks (real click)", |p, cx| {
        p.import_dialog(cx).is_some_and(|d| d.read(cx).delete_original)
    });
    p.click_hit(cx, "transfer-done", false).await;
    p.until(cx, "AGENT-010 Done → the usual delete confirmation for the original", |p, cx| {
        let ws = p.ws.read(cx);
        ws.chrome.import_dialog.is_none() && ws.chrome.delete_dialog.as_ref().is_some_and(|(d, _)| d.read(cx).id == bo.id)
    })
    .await;
    p.until(cx, "AGENT-010 the temp file is deleted when the dialog closes", |_, _| temp.as_ref().is_some_and(|t| !t.exists())).await;
    p.ws_do(cx, |ws, _, cx| {
        ws.chrome.delete_dialog = None;
        ws.chrome.copy_to_self = false;
        cx.notify();
    });
    p.expect(cx, "AGENT-010 the original is still there (delete cancelled)", |p, cx| p.agent_named(cx, TEAM_IDLE_AGENT).is_some());
}
