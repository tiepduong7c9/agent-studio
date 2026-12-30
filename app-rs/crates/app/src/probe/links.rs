//! `AGENT_STUDIO_PROBE=links` (P2-M7): session links, ticket patterns,
//! capture badges and git info on a git repo made in the sandbox (Vietnamese
//! folder name, an `origin` on GitHub, a linked worktree on a branch with
//! "–" and an emoji). The links button and its count (LINK-001), the dialog
//! with the repo first and its sources (LINK-002, LINK-005, GIT-012), the
//! row's target menu — Open in app, Open in new window, the browsers, Copy
//! link (LINK-003, BROW-003) — the pill's badges, 2 then "+N" (WIN-005,
//! TAG-006), the Ticket Patterns dialog from the gear: the locked built-in,
//! Add, the hints, kind, edits applied at once and re-classifying the thread
//! (TAG-005), the board card's clickable badges and worktree chip (BOARD-005,
//! GIT-011), the switcher finding a ticket, captures persisted and pruned
//! with their session (SESS-013), and no Tag items anywhere (D21). Real
//! clicks and keys where a person would use them; nothing is opened in the
//! sandbox (each open is recorded). AGENT_STUDIO_PROBE_SHOTS=<dir> saves
//! screenshots.

use super::P;
use gpui::{App, AsyncApp};
use std::path::{Path, PathBuf};
use std::process::Command;
use studio_core::board::Capture;
use studio_core::links::{CaptureStore, LinkSource};

const REPO: &str = "dự-án-links";
const WORKTREE: &str = "wt-sửa-lỗi";
const BRANCH: &str = "feat/sửa-lỗi–🚀";
const A: &str = "Links – Việt ⌘ 🚀";
const B: &str = "Worktree task – nhánh";
const ORIGIN: &str = "git@github.com:tiepduong7c9/agent-studio.git";
const REPO_URL: &str = "https://github.com/tiepduong7c9/agent-studio";
const PR: &str = "https://github.com/tiepduong7c9/agent-studio/pull/";
const JIRA: &str = "https://acme.atlassian.net/browse/AB-7";
const WIKI: &str = "https://vi.wikipedia.org/wiki/Việt_Nam";

fn git(dir: &Path, args: &[&str]) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=Probe", "-c", "user.email=probe@example.invalid", "-c", "commit.gpgsign=false"])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// The repo, its first commit, `origin`, and a linked worktree on BRANCH.
fn make_repo(root: &Path) -> Option<(PathBuf, PathBuf)> {
    let repo = root.join(REPO);
    let wt = root.join(WORKTREE);
    std::fs::create_dir_all(&repo).ok()?;
    std::fs::write(repo.join("README.md"), "# dự án – ⌘\n").ok()?;
    let ok = git(&repo, &["init", "-q", "-b", "main"])
        && git(&repo, &["add", "."])
        && git(&repo, &["commit", "-q", "-m", "init"])
        && git(&repo, &["remote", "add", "origin", ORIGIN])
        && git(&repo, &["worktree", "add", "-q", "-b", BRANCH, wt.to_str()?]);
    ok.then_some((repo, wt))
}

impl P {
    fn opened(&self, cx: &App) -> Vec<(String, String)> {
        self.ws.read(cx).links.opened.clone()
    }

    fn links_dialog_rows(&self, cx: &App) -> Option<Vec<(String, LinkSource)>> {
        let d = self.ws.read(cx).links.dialog.as_ref()?.0.clone();
        Some(d.read(cx).view.rows.iter().map(|r| (r.url.clone(), r.source)).collect())
    }

    fn caps_of(&self, cx: &App, sid: &str) -> Vec<Capture> {
        self.ws.read(cx).links.store.captures_by_sid.get(sid).cloned().unwrap_or_default()
    }

    fn patterns_dialog(&self, cx: &App) -> Option<gpui::Entity<crate::links::PatternsDialog>> {
        self.ws.read(cx).links.patterns.as_ref().map(|(d, _)| d.clone())
    }

    fn captures_file(&self, cx: &App) -> CaptureStore {
        let dir = self.ws.read(cx).import.data_dir.clone().unwrap_or_default();
        std::fs::read_to_string(dir.join(crate::links::CAPTURES_FILE)).map(|t| CaptureStore::from_json(&t)).unwrap_or_default()
    }
}

pub(super) async fn steps(p: &mut P, cx: &mut AsyncApp) {
    p.until_long(cx, "demo seeded (M1 thread demo listed)", |p, cx| p.named_sid(cx, "M1 thread demo").is_some()).await;
    let root = cx.update(|cx| p.ws.read(cx).import.data_dir.clone()).unwrap_or_default();
    p.expect(cx, "the sandbox: nothing is launched, every open is recorded", |p, cx| {
        p.ws.read(cx).links.sandboxed && root_ok(&p.ws.read(cx).import.data_dir)
    });
    let r2 = root.clone();
    let made = cx.background_executor().spawn(async move { make_repo(&r2) }).await;
    p.check("a git repo with origin and a linked worktree in the sandbox", made.is_some(), "git failed");
    let Some((repo, wt)) = made else { return };

    // Two sessions: A in the repo (links + PRs in its prompt), B in the worktree.
    let c = cx.update(|cx| p.ws.read(cx).client.clone());
    let (ra, rb) = (repo.to_string_lossy().into_owned(), wt.to_string_lossy().into_owned());
    let prompt = format!(
        "Xem PR {PR}104, {PR}105 và {PR}106 – ticket {JIRA}#comment-9 ⌘ 🚀, wiki {WIKI}. Repo: {REPO_URL}. Placeholder https://… bỏ qua."
    );
    let ids = cx
        .background_executor()
        .spawn(async move {
            let a = c.create_session(&ra, Some(A)).ok()?;
            let b = c.create_session(&rb, Some(B)).ok()?;
            for _ in 0..100 {
                if c.snapshot(&a.id).ok().flatten().is_some_and(|s| s.acp_session_id.is_some()) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            c.prompt_text(&a.id, &prompt).ok()?;
            Some((a.id, b.id))
        })
        .await;
    p.check("two sessions created (repo, worktree)", ids.is_some(), "create_session failed");
    let Some((a, b)) = ids else { return };
    let a2 = a.clone();
    p.until_long(cx, "both listed", move |p, cx| p.named_sid(cx, A).as_deref() == Some(a2.as_str()) && p.named_sid(cx, B).is_some()).await;
    let a3 = a.clone();
    p.ws_do(cx, move |ws, window, cx| ws.select(a3, window, cx));

    // ── TAG-006 / LINK-004: captured once the turn ends ──────────────────────
    let a4 = a.clone();
    p.until_long(cx, "TAG-006 the PRs are captured after the turn (#104, #105, #106)", move |p, cx| {
        p.caps_of(cx, &a4).iter().map(|c| c.label.clone()).collect::<Vec<_>>() == ["#104", "#105", "#106"]
    })
    .await;
    p.expect(cx, "GIT-012 the repo's origin URL is read", |p, cx| {
        p.ws.read(cx).links.remotes.values().any(|r| r.as_deref() == Some(ORIGIN))
    });
    p.expect(
        cx,
        "LINK-001 the button's tooltip counts the links (repo + 5; the chat copy of the repo and the placeholder left out)",
        |p, cx| p.ws.read(cx).links_view_now().title == "Session links (6)",
    );
    let clicked = p.click_hit(cx, "links-button", false).await;
    p.check("LINK-001 click the links button (real click)", clicked, "not painted");
    p.until(cx, "LINK-002 the dialog lists the repo first, then the links in first-seen order", |p, cx| {
        let want: Vec<(String, LinkSource)> = [
            (REPO_URL.to_string(), LinkSource::Repo),
            (format!("{PR}104"), LinkSource::User),
            (format!("{PR}105"), LinkSource::User),
            (format!("{PR}106"), LinkSource::User),
            (JIRA.to_string(), LinkSource::User),
            (WIKI.to_string(), LinkSource::User),
        ]
        .into();
        p.links_dialog_rows(cx) == Some(want)
    })
    .await;
    p.expect(cx, "LINK-002 rows: source badge (Repo / You), host without www, dimmed path", |p, cx| {
        let v = p.ws.read(cx).links_view_now();
        v.rows[0].label == "Repo"
            && v.rows[0].source_title == "This session's git repository"
            && v.rows[1].label == "You"
            && v.rows[1].host == "github.com"
            && v.rows[5].rest == "/wiki/Vi%E1%BB%87t_Nam"
    });
    p.shot(cx, "p2-m7-links-dialog.png").await;

    // LINK-003: the target menu (right-click a row).
    let clicked = p.click_hit(cx, "link-row-1", true).await;
    p.check("LINK-003 right-click a row (real)", clicked, "not painted");
    p.until(cx, "LINK-003 Open in app, Open in new window, —, the browsers (system default first), —, Copy link", |p, cx| {
        let l = p.menu_labels_now(cx);
        l.len() >= 6
            && l[..4] == ["Open in app", "Open in new window", "—", "Open in system default"]
            && l[l.len() - 2..] == ["—", "Copy link"]
    })
    .await;
    p.shot(cx, "p2-m7-link-menu.png").await;
    let chose = p.choose_menu(cx, "copy");
    p.until(cx, "LINK-003 Copy link copies the URL", move |p, cx| {
        chose
            && p.opened(cx).last() == Some(&("copy".to_string(), format!("{PR}104")))
            && cx.read_from_clipboard().and_then(|c| c.text()).as_deref() == Some(&format!("{PR}104"))
    })
    .await;
    let clicked = p.click_hit(cx, "link-more-5", false).await;
    p.until(cx, "LINK-003 the row's chevron opens the same menu", move |p, cx| {
        clicked && p.menu_labels_now(cx).first().map(String::as_str) == Some("Open in app")
    })
    .await;
    let chose = p.choose_menu(cx, "app");
    p.until(cx, "LINK-003 Open in app → the system browser until Phase 5; the dialog closes", move |p, cx| {
        chose && p.opened(cx).last() == Some(&("app".to_string(), WIKI.to_string())) && p.ws.read(cx).links.dialog.is_none()
    })
    .await;

    // Escape and a row click close it.
    let _ = p.click_hit(cx, "links-button", false).await;
    p.until(cx, "LINK-002 reopened", |p, cx| p.ws.read(cx).links.dialog.is_some()).await;
    p.key(cx, "escape");
    p.until(cx, "LINK-002 Escape closes it", |p, cx| p.ws.read(cx).links.dialog.is_none()).await;
    let _ = p.click_hit(cx, "links-button", false).await;
    let clicked = p.click_hit(cx, "link-row-4", false).await;
    p.until(cx, "LINK-002 a row click opens it in a new window and closes the dialog", move |p, cx| {
        clicked && p.opened(cx).last() == Some(&("window".to_string(), JIRA.to_string())) && p.ws.read(cx).links.dialog.is_none()
    })
    .await;

    // ── WIN-005 / TAG-006: the pill's badges ─────────────────────────────────
    p.expect(cx, "WIN-005 the pill shows 2 badges, then '+1' (its tooltip lists the rest)", |p, cx| {
        let ws = p.ws.read(cx);
        let h = ws.roster.hits.borrow();
        h.contains_key("pill-badge-0") && h.contains_key("pill-badge-1") && !h.contains_key("pill-badge-2")
    });
    let clicked = p.click_hit(cx, "pill-badge-0", false).await;
    p.until(cx, "TAG-006 a pill badge opens its PR in a new window (the switcher stays shut)", move |p, cx| {
        clicked && p.opened(cx).last() == Some(&("window".to_string(), format!("{PR}104"))) && p.ws.read(cx).chrome.switcher.is_none()
    })
    .await;
    p.shot(cx, "p2-m7-pill.png").await;

    // ── TAG-005: Ticket Patterns from the gear ───────────────────────────────
    let clicked = p.click_hit(cx, "gear", false).await;
    p.until(cx, "NAV-004 the gear has Ticket Patterns (enabled) and no Tags (D21)", move |p, cx| {
        let l = p.menu_labels_now(cx);
        clicked && l.iter().any(|x| x == "Ticket Patterns") && !l.iter().any(|x| x.starts_with("Tags"))
    })
    .await;
    let chose = p.choose_menu(cx, "Ticket Patterns");
    p.until(cx, "TAG-005 the dialog lists the built-in GitHub PR, locked", move |p, cx| {
        chose
            && p.patterns_dialog(cx).is_some_and(|d| {
                let d = d.read(cx);
                d.patterns.len() == 1 && d.patterns[0].name == "GitHub PR" && d.patterns[0].is_builtin()
            })
    })
    .await;
    let clicked = p.click_hit(cx, "pattern-add", false).await;
    p.until(cx, "TAG-005 Add pattern: name '', kind Ticket, regex '', label $1", move |p, cx| {
        clicked
            && p.ws.read(cx).links.store.patterns.get(1).is_some_and(|x| {
                x.name.is_empty() && x.kind == "ticket" && x.url_regex.is_empty() && x.label == "$1" && x.id.starts_with("user:")
            })
    })
    .await;
    p.type_text(cx, "Jira – Việt 🚀");
    p.until(cx, "TAG-005 the new row's name is focused and edits apply at once", |p, cx| {
        p.ws.read(cx).links.store.patterns.get(1).is_some_and(|x| x.name == "Jira – Việt 🚀")
    })
    .await;
    // The caret into the row's regex field, then typed like a person.
    let set_regex = |p: &P, cx: &mut AsyncApp, v: &'static str| {
        p.ws_do(cx, move |ws, window, cx| {
            let Some(d) = ws.links.patterns.as_ref().map(|(d, _)| d.clone()) else { return };
            let id = ws.links.store.patterns.get(1).map(|x| x.id.clone()).unwrap_or_default();
            let f = d.read(cx).fields.get(&id).map(|f| f.regex.clone());
            if let Some(f) = f {
                f.update(cx, |s, cx| s.focus(window, cx));
            }
        });
        p.clear(cx);
        p.type_text(cx, v);
    };
    set_regex(p, cx, r"atlassian\.net/browse/(");
    p.until(cx, "TAG-005 an invalid regex: 'Invalid regular expression.'", |p, cx| {
        let x = p.ws.read(cx).links.store.patterns.get(1).cloned();
        x.is_some_and(|x| studio_core::links::pattern_hint(&x.url_regex).is_some_and(|h| h.text == "Invalid regular expression."))
    })
    .await;
    set_regex(p, cx, r"atlassian\.net/browse/[A-Z]+-\d+");
    p.until(cx, "TAG-005 no group: 'Add a ( ) capture group for the id — $1 uses group 1.'", |p, cx| {
        let x = p.ws.read(cx).links.store.patterns.get(1).cloned();
        x.is_some_and(|x| studio_core::links::pattern_hint(&x.url_regex).is_some_and(|h| h.kind == "warn"))
    })
    .await;
    set_regex(p, cx, r"atlassian\.net/browse/([A-Z]+-\d+)");
    let a5 = a.clone();
    p.until(cx, "TAG-005/006 a valid pattern: no hint, and the open thread gains the AB-7 badge", move |p, cx| {
        let x = p.ws.read(cx).links.store.patterns.get(1).cloned();
        x.is_some_and(|x| studio_core::links::pattern_hint(&x.url_regex).is_none())
            && p.caps_of(cx, &a5).iter().any(|c| c.label == "AB-7" && c.kind == "ticket" && c.url == JIRA)
    })
    .await;
    p.shot(cx, "p2-m7-patterns.png").await;
    let clicked = p.click_hit(cx, "pattern-kind-1-pr", false).await;
    let a6 = a.clone();
    p.until(cx, "TAG-005 kind → PR (real click) re-styles the badge", move |p, cx| {
        clicked && p.caps_of(cx, &a6).iter().any(|c| c.label == "AB-7" && c.kind == "pr")
    })
    .await;
    p.expect(cx, "TAG-005 the built-in can't be edited or removed (no remove button)", |p, cx| {
        !p.ws.read(cx).roster.hits.borrow().contains_key("pattern-remove-0")
            && p.ws.read(cx).roster.hits.borrow().contains_key("pattern-remove-1")
    });
    let clicked = p.click_hit(cx, "pattern-done", false).await;
    p.until(cx, "TAG-005 Done closes it", move |p, cx| clicked && p.patterns_dialog(cx).is_none()).await;
    p.wait(cx, 400).await;
    let a7 = a.clone();
    p.expect(cx, "TAG-005/006 patterns and captures are saved (agent-studio.captures.json, Electron's shape)", move |p, cx| {
        let f = p.captures_file(cx);
        f.patterns.len() == 2 && f.patterns[1].name == "Jira – Việt 🚀" && f.captures_by_sid.get(&a7).is_some_and(|l| l.len() == 4)
    });

    // ── BOARD-005 / GIT-011: badges and the worktree chip on the board ───────
    p.key(cx, &p.mod_key("space"));
    p.until(cx, "board open", |p, cx| p.ws.read(cx).board.open).await;
    let wt_cwd = wt.to_string_lossy().into_owned();
    let w2 = wt_cwd.clone();
    p.until_long(cx, "GIT-011 the worktree folder is probed: linked, its repo, branch", move |p, cx| {
        let key = studio_core::git_info::git_info_key(&w2, None);
        p.ws.read(cx)
            .links
            .git
            .get(&key)
            .cloned()
            .flatten()
            .is_some_and(|i| i.linked && i.repo == REPO && i.branch.as_deref() == Some(BRANCH) && !i.head.is_empty())
    })
    .await;
    let r3 = repo.to_string_lossy().into_owned();
    p.expect(cx, "GIT-011 the chip: only the linked worktree, '(⑂ dự-án-links)' with its tooltip", move |p, cx| {
        let ws = p.ws.read(cx);
        let chip = ws.worktree_chip_for(&wt_cwd, None);
        ws.worktree_chip_for(&r3, None).is_none()
            && chip.is_some_and(|c| {
                c.repo == REPO && c.title.starts_with(&format!("Worktree of {REPO}\n")) && c.title.ends_with(&format!("On {BRANCH}"))
            })
    });
    let a8 = a.clone();
    p.type_text(cx, "AB-7");
    p.until(cx, "BOARD-009 the board search finds the new ticket", move |p, cx| {
        p.bmodel(cx).is_some_and(|m| m.columns[0].cards.iter().map(|c| c.id.clone()).collect::<Vec<_>>() == [a8.clone()])
    })
    .await;
    p.wait(cx, 300).await;
    p.shot(cx, "p2-m7-board-badges.png").await;
    let key = format!("bcard-badge-{a}-0");
    let clicked = p.click_hit(cx, &key, false).await;
    p.until(cx, "TAG-006 a card badge opens its URL; the board stays open (the card isn't opened)", move |p, cx| {
        clicked && p.opened(cx).last() == Some(&("window".to_string(), format!("{PR}104"))) && p.ws.read(cx).board.open
    })
    .await;
    p.key(cx, "escape");
    // The worktree card alone for the screenshot.
    p.type_text(cx, "nhánh");
    let b2 = b.clone();
    p.until(cx, "BOARD-005 the worktree card is drawn", move |p, cx| p.drawn(cx).contains(&b2)).await;
    p.shot(cx, "p2-m7-board-worktree.png").await;
    p.key(cx, "escape");
    p.key(cx, "escape");
    p.until(cx, "board closed", |p, cx| !p.ws.read(cx).board.open).await;

    // ── NAV-013: the switcher matches captures ───────────────────────────────
    p.key(cx, &p.mod_key("e"));
    p.until(cx, "switcher open", |p, cx| p.switcher_ids(cx).is_some()).await;
    p.type_text(cx, "ab-7");
    let a9 = a.clone();
    p.until(cx, "NAV-013 the switcher finds the session by its ticket", move |p, cx| {
        p.switcher_ids(cx).is_some_and(|ids| ids.first() == Some(&a9))
    })
    .await;
    p.key(cx, "escape");

    // ── D21: no Tag item in the session menu ─────────────────────────────────
    p.open_menu_for(cx, &a);
    p.until(cx, "D21 the session menu has no Tag ▸", |p, cx| {
        let l = p.menu_labels_now(cx);
        !l.is_empty() && !l.iter().any(|x| x.contains("Tag"))
    })
    .await;
    p.key(cx, "escape");

    // ── SESS-013: captures go with their session ─────────────────────────────
    let b3 = b.clone();
    p.ws_do(cx, move |ws, _, cx| {
        let cap = Capture {
            pattern_id: "builtin:github-pr".into(),
            kind: "pr".into(),
            id: "7".into(),
            label: "#7".into(),
            url: format!("{PR}7"),
        };
        ws.links.store.set_captures(&b3, vec![cap]);
        cx.notify();
    });
    let (c, b4) = (cx.update(|cx| p.ws.read(cx).client.clone()), b.clone());
    let killed = cx.background_executor().spawn(async move { c.kill(&b4).unwrap_or(false) }).await;
    let b5 = b.clone();
    p.until_long(cx, "SESS-013 a deleted session's captures are pruned (and saved)", move |p, cx| {
        killed && !p.ws.read(cx).links.store.captures_by_sid.contains_key(&b5) && !p.captures_file(cx).captures_by_sid.contains_key(&b5)
    })
    .await;
    let a10 = a.clone();
    p.expect(cx, "TAG-006 the other session's badges survive (a restart reads them from the file)", move |p, cx| {
        p.captures_file(cx).captures_by_sid.get(&a10).is_some_and(|l| l.iter().any(|c| c.label == "#104"))
    });
}

fn root_ok(dir: &Option<PathBuf>) -> bool {
    // Never the real data folder.
    dir.as_ref().is_some_and(|d| !d.to_string_lossy().contains("Application Support/agent-studio-rs"))
}
