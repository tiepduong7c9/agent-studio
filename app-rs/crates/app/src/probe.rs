//! `AGENT_STUDIO_PROBE=composer` (with `--sandbox --demo`, `screenshot`
//! feature): drives the real window with keystrokes — the same dispatch path
//! as a keyboard — and checks the composer's ACCEPTANCE.md steps against the
//! sandbox engine. Prints one PASS/FAIL line per check and quits; exit code 1
//! when anything failed.

/// The throw-away sshd harness (PLAN D28), shared by the `hosts` and `remote` probes.
#[path = "../../host/tests/support/sshd.rs"]
mod sshd;

mod accounts;
mod agents;
mod board;
mod hosts;
mod links;
mod load;
mod m5;
mod remote;
mod roster;
mod stress;
mod tasks;
mod theme;
mod transfer;

use crate::composer::Composer;
use crate::workspace::Workspace;
use gpui::{AnyWindowHandle, App, AsyncApp, Entity, Keystroke, Modifiers};
use std::time::Duration;
use studio_core::composer::Popup;
use studio_core::thread::ThreadItem;

struct P {
    w: AnyWindowHandle,
    ws: Entity<Workspace>,
    composer: Entity<Composer>,
    failed: usize,
    passed: usize,
}

impl P {
    fn key(&self, cx: &mut AsyncApp, spec: &str) {
        // parse wants a 'static str; the probe's handful of specs can leak.
        let spec: &'static str = Box::leak(spec.to_string().into_boxed_str());
        let Ok(ks) = Keystroke::parse(spec) else { panic!("bad keystroke {spec}") };
        cx.update(|cx| {
            let _ = self.w.update(cx, |_, window, cx| {
                window.dispatch_keystroke(ks, cx);
            });
        });
    }

    fn type_text(&self, cx: &mut AsyncApp, text: &str) {
        for ch in text.chars() {
            let ks = Keystroke { modifiers: Modifiers::default(), key: ch.to_string(), key_char: Some(ch.to_string()) };
            cx.update(|cx| {
                let _ = self.w.update(cx, |_, window, cx| {
                    window.dispatch_keystroke(ks, cx);
                });
            });
        }
    }

    async fn wait(&self, cx: &mut AsyncApp, ms: u64) {
        cx.background_executor().timer(Duration::from_millis(ms)).await;
        cx.update(|cx| {
            let _ = self.w.update(cx, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx)
            });
        });
    }

    /// Poll `f` for up to 5 s.
    async fn until(&mut self, cx: &mut AsyncApp, what: &str, f: impl Fn(&P, &mut App) -> bool) {
        for _ in 0..50 {
            if cx.update(|cx| f(self, cx)) {
                return self.check(what, true, "");
            }
            self.wait(cx, 100).await;
        }
        let detail = cx.update(|cx| self.describe(cx));
        self.check(what, false, &detail);
    }

    fn text(&self, cx: &App) -> String {
        self.composer.read(cx).text(cx)
    }

    fn describe(&self, cx: &App) -> String {
        let (popup, labels, atts, sel) = self.composer.read(cx).probe_state(cx);
        let (users, n) = self.ws.read(cx).probe_thread();
        let ws = self.ws.read(cx);
        let users: Vec<String> = users.into_iter().map(|u| u.chars().take(60).collect()).collect();
        format!(
            "text={:?} sel={sel:?} popup={popup:?} {labels:?} atts={atts} users={users:?} items={n} session={:?} board={} filter={:?} menu={:?}",
            self.text(cx),
            ws.selected,
            ws.board.open,
            ws.board.filter,
            ws.chrome.menu.as_ref().map(|m| m.tag.clone())
        )
    }

    fn check(&mut self, what: &str, ok: bool, detail: &str) {
        if ok {
            self.passed += 1;
            eprintln!("[probe] PASS {what}");
        } else {
            self.failed += 1;
            eprintln!("[probe] FAIL {what} — {detail}");
        }
    }

    fn expect(&mut self, cx: &mut AsyncApp, what: &str, f: impl Fn(&P, &App) -> bool) {
        let (ok, detail) = cx.update(|cx| (f(self, cx), self.describe(cx)));
        self.check(what, ok, &detail);
    }

    fn clear(&self, cx: &mut AsyncApp) {
        self.key(cx, if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" });
        self.key(cx, "backspace");
    }

    fn users(&self, cx: &App) -> Vec<String> {
        self.ws.read(cx).probe_thread().0
    }

    fn popup(&self, cx: &App) -> (Option<Popup>, Vec<String>) {
        let (p, l, _, _) = self.composer.read(cx).probe_state(cx);
        (p, l)
    }
}

pub fn run(cx: &mut App) {
    // App Nap would throttle the probe's timers while its window is behind
    // other work (the P2-M7 / P2-M8 stalls: 0 % CPU, no progress).
    let awake = host::awake::keep_awake("Agent Studio window probe");
    cx.spawn(async move |cx| {
        let _awake = awake;
        // Wait for the demo session to be seeded and selected.
        cx.background_executor().timer(Duration::from_millis(9000)).await;
        let found = cx.update(|cx| {
            let w = cx.windows().first().copied()?;
            let ws = w
                .downcast::<gpui_component::Root>()
                .and_then(|root| root.update(cx, |r, _, _| r.view().clone()).ok())
                .and_then(|v| v.downcast::<Workspace>().ok())?;
            let composer = ws.read(cx).probe_composer();
            Some((w, ws, composer))
        });
        let Some((w, ws, composer)) = found else {
            eprintln!("[probe] FAIL no window");
            cx.update(|cx| cx.quit());
            return;
        };
        let mut p = P { w, ws, composer, failed: 0, passed: 0 };
        let which = std::env::var("AGENT_STUDIO_PROBE").unwrap_or_default();
        if which == "cards" {
            card_steps(&mut p, cx).await;
        } else if which == "media" {
            media_steps(&mut p, cx).await;
        } else if which == "stress" {
            stress::steps(&mut p, cx).await;
        } else if which == "load" {
            load::steps(&mut p, cx).await;
        } else if which == "roster" {
            roster::steps(&mut p, cx).await;
        } else if which == "agents" {
            agents::steps(&mut p, cx).await;
        } else if which == "board" {
            board::steps(&mut p, cx).await;
        } else if which == "tasks" {
            tasks::steps(&mut p, cx).await;
        } else if which == "accounts" {
            accounts::steps(&mut p, cx).await;
        } else if which == "theme" {
            theme::steps(&mut p, cx).await;
        } else if which == "links" {
            links::steps(&mut p, cx).await;
        } else if which == "hosts" {
            hosts::steps(&mut p, cx).await;
        } else if which == "remote" {
            remote::steps(&mut p, cx).await;
        } else if which == "transfer" {
            transfer::steps(&mut p, cx).await;
        } else if which == "m5" {
            m5::steps(&mut p, cx).await;
        } else {
            steps(&mut p, cx).await;
        }
        // The window stayed behind the person's work (quiet.rs): say whether
        // the app ever became the active one.
        let active = cx.update(|_| host::quiet::app_is_active());
        eprintln!("[probe] INFO app active at the end: {active}");
        eprintln!("[probe] {} passed, {} failed", p.passed, p.failed);
        let failed = p.failed;
        cx.update(|cx| p.ws.update(cx, |ws, _| ws.probe_shutdown()));
        cx.update(|cx| cx.quit());
        if failed > 0 {
            std::process::exit(1);
        }
    })
    .detach();
}

async fn steps(p: &mut P, cx: &mut AsyncApp) {
    let mac = cfg!(target_os = "macos");
    let m = |k: &str| if mac { format!("cmd-{k}") } else { format!("ctrl-{k}") };
    // The demo opens "M1 thread demo" (8 items) once all demo sessions are seeded.
    p.until_long(cx, "M1 demo session open", |p, cx| p.ws.read(cx).probe_thread().1 >= 8).await;
    p.wait(cx, 100).await;
    let base = cx.update(|cx| p.users(cx).len());

    // COMP-001: Shift+Enter newline, Enter sends, composer empties; blank isn't sent.
    p.type_text(cx, "line a");
    p.key(cx, "shift-enter");
    p.type_text(cx, "line b");
    p.expect(cx, "COMP-001 Shift+Enter inserts a newline", |p, cx| p.text(cx) == "line a\nline b");
    p.key(cx, "enter");
    p.until(cx, "COMP-001 Enter sends the multi-line prompt", |p, cx| p.users(cx).last().map(String::as_str) == Some("line a\nline b"))
        .await;
    p.expect(cx, "COMP-001 composer empties after send", |p, cx| p.text(cx).is_empty());
    p.until(cx, "turn finished", |p, cx| p.ws.read(cx).probe_status().as_deref() == Some("idle")).await;
    p.type_text(cx, "two");
    p.key(cx, "enter");
    p.until(cx, "second prompt sent", |p, cx| p.users(cx).last().map(String::as_str) == Some("two")).await;
    p.until(cx, "turn finished", |p, cx| p.ws.read(cx).probe_status().as_deref() == Some("idle")).await;
    p.type_text(cx, "   ");
    p.key(cx, "enter");
    p.wait(cx, 400).await;
    p.expect(cx, "COMP-001 blank is not sent", move |p, cx| p.users(cx).len() == base + 2);
    p.clear(cx);

    // COMP-006: history.
    p.key(cx, "up");
    p.expect(cx, "COMP-006 Up recalls the last prompt", |p, cx| p.text(cx) == "two");
    p.key(cx, "up");
    p.expect(cx, "COMP-006 Up again: older", |p, cx| p.text(cx) == "line a\nline b");
    p.key(cx, "down");
    p.key(cx, "down");
    p.expect(cx, "COMP-006 Down twice: back to the empty draft", |p, cx| p.text(cx).is_empty());
    p.type_text(cx, "partial");
    p.key(cx, "up");
    p.key(cx, "down");
    p.expect(cx, "COMP-006 partial draft restored", |p, cx| p.text(cx) == "partial");
    p.clear(cx);
    p.type_text(cx, "l1");
    p.key(cx, "shift-enter");
    p.type_text(cx, "l2");
    p.key(cx, "up");
    p.expect(cx, "COMP-006 Up on line 2 moves the caret, no recall", |p, cx| {
        p.text(cx) == "l1\nl2" && p.composer.read(cx).probe_state(cx).3.start <= 2
    });
    p.clear(cx);

    // Undo / redo / word motion (gpui-component).
    p.type_text(cx, "hello world");
    p.key(cx, if mac { "alt-backspace" } else { "ctrl-backspace" });
    p.expect(cx, "word delete (alt/ctrl-backspace)", |p, cx| p.text(cx) == "hello ");
    p.key(cx, &m("z"));
    p.expect(cx, "undo restores the word", |p, cx| p.text(cx) == "hello world");
    p.key(cx, if mac { "cmd-shift-z" } else { "ctrl-shift-z" });
    p.expect(cx, "redo", |p, cx| p.text(cx) == "hello ");
    p.key(cx, if mac { "alt-left" } else { "ctrl-left" });
    p.expect(cx, "word motion (alt/ctrl-left) to the word start", |p, cx| p.composer.read(cx).probe_state(cx).3 == (0..0));
    p.clear(cx);

    // CMD-001…003: slash suggestions.
    p.type_text(cx, "/");
    p.expect(cx, "CMD-001 '/' lists built-ins and the agent's commands", |p, cx| {
        let (popup, l) = p.popup(cx);
        popup == Some(Popup::Command) && ["/new", "/clear", "/resume", "/compact", "/review"].iter().all(|c| l.iter().any(|x| x == c))
    });
    p.type_text(cx, "co");
    p.expect(cx, "CMD-001 '/co' filters", |p, cx| p.popup(cx).1 == ["/compact"]);
    p.key(cx, "tab");
    p.expect(cx, "CMD-003 Tab completes '/compact '", |p, cx| p.text(cx) == "/compact " && p.popup(cx).0.is_none());
    p.clear(cx);
    p.type_text(cx, "/rev");
    p.key(cx, "enter");
    p.expect(cx, "CMD-003 Enter on a command with input fills '/review '", |p, cx| p.text(cx) == "/review ");
    p.clear(cx);
    p.type_text(cx, "/n");
    p.key(cx, "escape");
    p.expect(cx, "CMD-001 Esc closes the list, text stays", |p, cx| p.popup(cx).0.is_none() && p.text(cx) == "/n");
    p.clear(cx);
    p.type_text(cx, "/");
    p.key(cx, "up");
    p.key(cx, "enter");
    p.expect(cx, "CMD-001 Up wraps to the last row (Enter applies it: '/review ')", |p, cx| p.text(cx) == "/review ");
    p.clear(cx);

    // CMD-002: the recorded command ranks first with a clock.
    p.type_text(cx, "/compact");
    p.key(cx, "escape");
    p.key(cx, "enter");
    p.until(cx, "CMD-007 '/compact' goes to the agent", |p, cx| p.users(cx).last().map(String::as_str) == Some("/compact")).await;
    p.until(cx, "turn finished", |p, cx| p.ws.read(cx).probe_status().as_deref() == Some("idle")).await;
    p.type_text(cx, "/");
    p.expect(cx, "CMD-002 recent command first", |p, cx| p.popup(cx).1.first().map(String::as_str) == Some("/compact"));
    p.clear(cx);

    // COMP-007: @skill.
    p.type_text(cx, "use @");
    p.until(cx, "COMP-007 '@' lists the skills, project first", |p, cx| {
        let (popup, l) = p.popup(cx);
        popup == Some(Popup::Mention) && l.first().map(String::as_str) == Some("@deploy") && l.len() == 3
    })
    .await;
    p.type_text(cx, "rel");
    p.key(cx, "tab");
    p.expect(cx, "COMP-007 Tab inserts '@release-notes '", |p, cx| p.text(cx) == "use @release-notes " && p.popup(cx).0.is_none());
    p.type_text(cx, "@");
    p.key(cx, "escape");
    p.expect(cx, "COMP-007 Esc closes, text stays", |p, cx| p.popup(cx).0.is_none() && p.text(cx) == "use @release-notes @");
    p.clear(cx);

    // COMP-005: per-session drafts.
    p.type_text(cx, "draft A");
    let (first, sessions) = cx.update(|cx| p.ws.read(cx).probe_sessions());
    if let (Some(first), Some(other)) = (first.clone(), sessions.iter().find(|s| Some(*s) != first.as_ref()).cloned()) {
        let ws = p.ws.clone();
        let o = other.clone();
        cx.update(|cx| {
            let _ = p.w.update(cx, |_, window, cx| ws.update(cx, |ws, cx| ws.probe_select(o, window, cx)));
        });
        p.wait(cx, 300).await;
        p.expect(cx, "COMP-005 other session starts empty", |p, cx| p.text(cx).is_empty());
        p.type_text(cx, "draft B");
        let ws = p.ws.clone();
        let f = first.clone();
        cx.update(|cx| {
            let _ = p.w.update(cx, |_, window, cx| ws.update(cx, |ws, cx| ws.probe_select(f, window, cx)));
        });
        p.wait(cx, 300).await;
        p.expect(cx, "COMP-005 back: 'draft A'", |p, cx| p.text(cx) == "draft A");
        let ws = p.ws.clone();
        cx.update(|cx| {
            let _ = p.w.update(cx, |_, window, cx| ws.update(cx, |ws, cx| ws.probe_select(other, window, cx)));
        });
        p.wait(cx, 300).await;
        p.expect(cx, "COMP-005 and 'draft B' there", |p, cx| p.text(cx) == "draft B");
        p.clear(cx);
        let ws = p.ws.clone();
        cx.update(|cx| {
            let _ = p.w.update(cx, |_, window, cx| ws.update(cx, |ws, cx| ws.probe_select(first, window, cx)));
        });
        p.wait(cx, 1500).await;
    } else {
        p.check("COMP-005 needs two sessions", false, "");
    }
    p.clear(cx);

    // COMP-003: Esc stops a running turn.
    p.type_text(cx, "slow");
    p.key(cx, "enter");
    p.until(cx, "running", |p, cx| p.ws.read(cx).probe_status().as_deref() == Some("working")).await;
    p.key(cx, "escape");
    p.until(cx, "COMP-003 Esc cancels the turn", |p, cx| p.ws.read(cx).probe_status().as_deref() == Some("idle")).await;

    // CHAT-021 Mention: quote + blank line, caret at the end; again → separated.
    p.clear(cx);
    let ws = p.ws.clone();
    cx.update(|cx| ws.update(cx, |ws, cx| ws.probe_mention(cx)));
    p.wait(cx, 200).await;
    p.expect(cx, "CHAT-021 Mention quotes the selection into the empty composer", |p, cx| {
        let t = p.text(cx);
        t == "> multi-line composer (M2)\n\n" && p.composer.read(cx).probe_state(cx).3 == (t.len()..t.len())
    });
    p.type_text(cx, "why?");
    let ws = p.ws.clone();
    cx.update(|cx| ws.update(cx, |ws, cx| ws.probe_mention(cx)));
    p.wait(cx, 200).await;
    p.expect(cx, "CHAT-021 a second Mention is separated by a blank line", |p, cx| {
        p.text(cx) == "> multi-line composer (M2)\n\nwhy?\n\n> multi-line composer (M2)\n\n"
    });
    p.key(cx, &m("z"));
    p.expect(cx, "CHAT-021 Mention can be undone", |p, cx| p.text(cx) == "> multi-line composer (M2)\n\nwhy?");
    p.clear(cx);

    // COMP-004: a pasted image is sent alone, first as an image block.
    let composer = p.composer.clone();
    cx.update(|cx| {
        composer.update(cx, |c, cx| c.demo_attach(gpui::Image::from_bytes(gpui::ImageFormat::Png, vec![0x89, b'P', b'N', b'G']), cx))
    });
    p.expect(cx, "COMP-004 attachment staged", |p, cx| p.composer.read(cx).probe_state(cx).2 == 1);
    p.key(cx, "enter");
    p.until(cx, "COMP-004 image-only prompt sent, thumbnails clear", |p, cx| {
        p.ws.read(cx).probe_extra().0 == 1 && p.composer.read(cx).probe_state(cx).2 == 0
    })
    .await;
    p.until(cx, "turn finished", |p, cx| p.ws.read(cx).probe_status().as_deref() == Some("idle")).await;

    // CMD-005: /resume picker.
    p.type_text(cx, "/resume ");
    p.until(cx, "CMD-005 '/resume ' opens the picker with conversations", |p, cx| {
        let (popup, l) = p.popup(cx);
        popup == Some(Popup::Resume) && !l.is_empty() && l[0] != "(loading)"
    })
    .await;
    p.key(cx, "escape");
    p.expect(cx, "CMD-005 Esc closes the picker and clears the draft", |p, cx| p.popup(cx).0.is_none() && p.text(cx).is_empty());

    // CMD-004: /new resets the thread.
    p.type_text(cx, "/new");
    p.key(cx, "escape");
    p.key(cx, "enter");
    let before = cx.update(|cx| p.ws.read(cx).probe_extra().1);
    p.until(cx, "CMD-004 '/new' clears the thread", |p, cx| p.ws.read(cx).probe_thread().1 == 0).await;
    p.expect(cx, "CMD-004 composer empty", |p, cx| p.text(cx).is_empty());

    // CMD-006: /resume <unique id prefix> resumes that conversation directly.
    if let Some(old) = before {
        p.type_text(cx, &format!("/resume {}", &old[..8]));
        // The picker opens while typing; wait for its list so the prefix resolves.
        p.until(cx, "picker loaded", |p, cx| p.popup(cx).1.first().is_some_and(|l| l != "(loading)")).await;
        p.key(cx, "enter");
        let o = old.clone();
        p.until(cx, "CMD-006 '/resume <prefix>' switches back to that conversation", move |p, cx| {
            p.ws.read(cx).probe_extra().1.as_deref() == Some(o.as_str()) && p.ws.read(cx).probe_thread().1 > 0
        })
        .await;
        p.expect(cx, "CMD-006 composer empty", |p, cx| p.text(cx).is_empty());
    }
}

// ── AGENT_STUDIO_PROBE=cards (M3) ────────────────────────────────────────────

fn last_reply(items: &[ThreadItem]) -> String {
    items.iter().rev().find_map(|i| if let ThreadItem::Assistant { text, .. } = i { Some(text.clone()) } else { None }).unwrap_or_default()
}

fn open_form(items: &[ThreadItem]) -> Option<String> {
    items.iter().rev().find_map(|i| match i {
        ThreadItem::Elicitation { request_id, resolved: None, .. } => Some(request_id.clone()),
        _ => None,
    })
}

impl P {
    async fn open(&mut self, cx: &mut AsyncApp, name: &str) {
        for _ in 0..150 {
            let ok = cx.update(|cx| {
                let ws = self.ws.clone();
                self.w.update(cx, |_, window, cx| ws.update(cx, |ws, cx| ws.probe_select_name(name, window, cx))).unwrap_or(false)
            });
            if ok {
                self.wait(cx, 300).await;
                return self.check(&format!("open session {name:?}"), true, "");
            }
            self.wait(cx, 100).await;
        }
        self.check(&format!("open session {name:?}"), false, "not listed");
    }

    fn items(&self, cx: &App) -> Vec<ThreadItem> {
        self.ws.read(cx).probe_items()
    }

    /// Give a text field the keyboard focus (typing then goes through the real dispatch).
    fn focus_input(&self, cx: &mut AsyncApp, st: &Entity<gpui_component::input::TextareaState>) {
        cx.update(|cx| {
            let _ = self.w.update(cx, |_, window, cx| st.update(cx, |s, cx| s.focus(window, cx)));
        });
    }

    /// Poll `f` for up to 15 s (the demo seeding runs while the probe starts).
    async fn until_long(&mut self, cx: &mut AsyncApp, what: &str, f: impl Fn(&P, &mut App) -> bool) {
        for _ in 0..150 {
            if cx.update(|cx| f(self, cx)) {
                return self.check(what, true, "");
            }
            self.wait(cx, 100).await;
        }
        let detail = cx.update(|cx| format!("items={:?}", self.items(cx).iter().map(|i| i.id().to_string()).collect::<Vec<_>>()));
        self.check(what, false, &detail);
    }
}

async fn card_steps(p: &mut P, cx: &mut AsyncApp) {
    let tv = cx.update(|cx| p.ws.read(cx).probe_thread_view());

    // PERM-005: pick options, type a note, Submit → the agent gets the answers.
    p.open(cx, "M3 question form").await;
    p.until_long(cx, "PERM-005 form is open", |p, cx| open_form(&p.items(cx)).is_some()).await;
    let rid = cx.update(|cx| open_form(&p.items(cx))).unwrap_or_default();
    p.wait(cx, 300).await; // drawn once: the text field exists
    cx.update(|cx| {
        tv.update(cx, |tv, cx| {
            tv.form_pick(&rid, "question_0", "tree-sitter", false, cx);
            tv.form_pick(&rid, "question_0", "syntect", false, cx);
            tv.form_pick(&rid, "question_1", "macOS", true, cx);
            tv.form_pick(&rid, "question_1", "Linux", true, cx);
            tv.form_pick(&rid, "question_1", "Linux", true, cx);
        })
    });
    let input = cx.update(|cx| tv.read(cx).form_input(&rid, "question_1_other"));
    p.check("PERM-005 text field exists", input.is_some(), "");
    if let Some(st) = &input {
        p.focus_input(cx, st);
        p.type_text(cx, "ship it");
    }
    cx.update(|cx| tv.update(cx, |tv, cx| tv.form_submit(&rid, cx)));
    p.until(cx, "PERM-005 card reads Answered", |p, cx| {
        p.items(cx).iter().any(|i| matches!(i, ThreadItem::Elicitation { request_id, resolved: Some(r), .. } if *request_id == rid && studio_core::cards::elicitation_resolved(r) == "Answered"))
    })
    .await;
    p.until(cx, "PERM-005 agent got the answers", |p, cx| {
        last_reply(&p.items(cx))
            == r#"Form answer: {"action":"accept","content":{"question_0":"syntect","question_1":["macOS"],"question_1_other":"ship it"}}"#
    })
    .await;
    // Skip on a second form.
    cx.update(|cx| p.ws.update(cx, |ws, cx| ws.probe_prompt("form", cx)));
    p.until_long(cx, "PERM-005 second form open", |p, cx| open_form(&p.items(cx)).is_some_and(|r| r != rid)).await;
    let rid2 = cx.update(|cx| open_form(&p.items(cx))).unwrap_or_default();
    cx.update(|cx| tv.update(cx, |tv, cx| tv.form_skip(&rid2, cx)));
    p.until(cx, "PERM-005 Skip declines and the turn goes on", |p, cx| last_reply(&p.items(cx)) == r#"Form answer: {"action":"decline"}"#)
        .await;
    // A text field typed in and cleared again is sent as "" (Electron's onChange
    // keeps the key); one never typed in stays absent.
    cx.update(|cx| p.ws.update(cx, |ws, cx| ws.probe_prompt("form", cx)));
    p.until_long(cx, "PERM-005 third form open", |p, cx| open_form(&p.items(cx)).is_some_and(|r| r != rid && r != rid2)).await;
    let rid3 = cx.update(|cx| open_form(&p.items(cx))).unwrap_or_default();
    p.wait(cx, 300).await;
    if let Some(st) = cx.update(|cx| tv.read(cx).form_input(&rid3, "question_1_other")) {
        p.focus_input(cx, &st);
        p.type_text(cx, "ab");
        p.key(cx, "backspace");
        p.key(cx, "backspace");
    }
    p.expect(cx, "PERM-005 cleared field is kept as \"\"", |_, cx| {
        tv.read(cx).form_answer(&rid3) == Some(serde_json::json!({ "action": "accept", "content": { "question_1_other": "" } }))
    });
    cx.update(|cx| tv.update(cx, |tv, cx| tv.form_submit(&rid3, cx)));
    p.until(cx, "PERM-005 agent got the empty text answer", |p, cx| {
        last_reply(&p.items(cx)) == r#"Form answer: {"action":"accept","content":{"question_1_other":""}}"#
    })
    .await;

    // PERM-001/002/003: the plan permission shows its markdown; answering resolves it.
    p.open(cx, "M3 plan approval").await;
    p.until_long(cx, "PERM-003 permission with a plan is open", |p, cx| {
        p.items(cx).iter().any(|i| matches!(i, ThreadItem::Permission { resolved: None, .. }))
    })
    .await;
    let (prid, pix) = cx
        .update(|cx| {
            p.items(cx).iter().enumerate().find_map(|(ix, i)| match i {
                ThreadItem::Permission { request_id, resolved: None, .. } => Some((request_id.clone(), ix)),
                _ => None,
            })
        })
        .unwrap_or_default();
    cx.update(|cx| tv.update(cx, |tv, cx| tv.select_row(pix, cx)));
    p.expect(cx, "PERM-003 plan markdown is selectable (title, heading, table cells)", |_, cx| {
        let t = tv.read(cx).selected_text();
        t.starts_with("Ready to code?\nPlan: syntax highlighting\n")
            && t.contains("Step\tRisk")
            && t.contains("streaming\tre-highlight cost")
    });
    cx.update(|cx| tv.update(cx, |tv, cx| tv.set_selection(None, cx)));
    cx.update(|cx| {
        tv.update(cx, |_, cx| {
            cx.emit(crate::thread_view::ThreadEvent::Answer { request_id: prid.clone(), option: Some("acceptEdits".into()) })
        })
    });
    p.until(cx, "PERM-002 card reads the option name", |p, cx| {
        p.items(cx).iter().any(|i| match i {
            ThreadItem::Permission { request_id, request, resolved: Some(r), .. } if *request_id == prid => {
                studio_core::cards::permission_resolved(request, r) == "Answered: Yes, and auto-accept edits"
            }
            _ => false,
        })
    })
    .await;
    p.until(cx, "PERM-001 the agent got the option", |p, cx| last_reply(&p.items(cx)) == "Plan answer: acceptEdits").await;

    // TOOL-001…006, CHAT-013/014 on the tool demo.
    p.open(cx, "M3 tool cards").await;
    p.until_long(cx, "TOOL-* tool demo finished", |p, cx| last_reply(&p.items(cx)).starts_with("Done:")).await;
    p.wait(cx, 300).await;
    p.expect(cx, "CHAT-014 no Working row when idle", |_, cx| !tv.read(cx).probe_state().0);
    p.expect(cx, "CHAT-013 a thought from history has no timing (\"Thinking\")", |p, cx| {
        p.items(cx).iter().any(|i| matches!(i, ThreadItem::Thought { started_at: None, ended_at: None, .. }))
    });
    // A live turn: arrival times give "Thought for Ns".
    let before = cx.update(|cx| p.items(cx).len());
    cx.update(|cx| p.ws.update(cx, |ws, cx| ws.probe_prompt("demo-tools", cx)));
    p.until_long(cx, "CHAT-013 live thought pulses while working", |_, cx| tv.read(cx).probe_state().1.is_some()).await;
    p.until_long(cx, "live demo-tools turn finished", move |p, cx| {
        let items = p.items(cx);
        items.len() > before && last_reply(&items[before..]).starts_with("Done:")
    })
    .await;
    p.expect(cx, "CHAT-013 live thought reads \"Thought for 1s\"", |p, cx| {
        p.items(cx).iter().rev().find_map(|i| match i {
            ThreadItem::Thought { started_at, ended_at, .. } => Some(studio_core::cards::thought_label(
                false,
                started_at.as_ref().and_then(|n| n.as_f64()),
                ended_at.as_ref().and_then(|n| n.as_f64()),
            )),
            _ => None,
        }) == Some("Thought for 1s".into())
    });
    // The reply lands before the idle status (the fake adapter reports idle ~20 ms
    // after its last chunk): wait for it rather than checking at once.
    p.until(cx, "CHAT-013 no live thought once idle", |_, cx| tv.read(cx).probe_state().1.is_none()).await;
    p.expect(cx, "TOOL-006 one plan card, entries replaced in place", |p, cx| {
        let items = p.items(cx);
        let plans: Vec<_> = items.iter().filter(|i| matches!(i, ThreadItem::Plan { .. })).collect();
        plans.len() == 1
            && matches!(plans[0], ThreadItem::Plan { entries, .. } if studio_core::cards::plan_entries(entries).iter().filter(|e| e.done).count() == 2)
    });
    let edit = cx.update(|cx| {
        p.items(cx).iter().enumerate().find_map(|(ix, i)| match i {
            ThreadItem::Tool { id, tool_kind: Some(k), .. } if k == "edit" => Some((id.clone(), ix)),
            _ => None,
        })
    });
    let Some((eid, eix)) = edit else { return p.check("TOOL-004 edit card exists", false, "") };
    cx.update(|cx| tv.update(cx, |tv, cx| tv.select_row(eix, cx)));
    p.expect(cx, "TOOL-001 collapsed card selects only its basename title", |_, cx| tv.read(cx).selected_text() == "Edit parser.rs");
    cx.update(|cx| tv.update(cx, |tv, cx| tv.toggle_tool(&eid, cx)));
    p.wait(cx, 200).await;
    cx.update(|cx| tv.update(cx, |tv, cx| tv.select_row(eix, cx)));
    p.expect(cx, "TOOL-004 expanded diff: path + every line, selectable", |_, cx| {
        let t = tv.read(cx).selected_text();
        t.starts_with("Edit parser.rs\n/tmp/demo/src/parser.rs\n/// Parses `key = value`; CRLF endings are ignored.\npub fn parse_line")
            && t.contains("    let line = line.trim_end_matches('\\r');")
    });
    cx.update(|cx| tv.update(cx, |tv, cx| tv.toggle_tool(&eid, cx)));
    let run = cx.update(|cx| {
        p.items(cx).iter().enumerate().find_map(|(ix, i)| match i {
            ThreadItem::Tool { id, status, tool_kind: Some(k), .. } if k == "execute" => Some((id.clone(), ix, status.clone())),
            _ => None,
        })
    });
    if let Some((rid, rix, status)) = run {
        p.check("TOOL-002 failed command is failed", status == "failed", &status);
        cx.update(|cx| tv.update(cx, |tv, cx| tv.toggle_tool(&rid, cx)));
        p.wait(cx, 200).await;
        cx.update(|cx| tv.update(cx, |tv, cx| tv.select_row(rix, cx)));
        p.expect(cx, "TOOL-005 output body is selectable", |_, cx| tv.read(cx).selected_text().ends_with("error: test failed"));
    }

    // CHAT-009: code blocks are highlighted (and served from the cache after).
    p.open(cx, "M3 code & tables").await;
    p.until_long(cx, "CHAT-009 code demo loaded", |p, cx| last_reply(&p.items(cx)).contains("```rust")).await;
    p.wait(cx, 300).await;
    let n = cx.update(|cx| tv.read(cx).probe_state().2);
    p.check("CHAT-009 code blocks highlighted", n >= 4, &format!("{n} computed"));
    p.wait(cx, 300).await;
    let n2 = cx.update(|cx| tv.read(cx).probe_state().2);
    p.check("CHAT-009 redraw uses the cache", n2 == n, &format!("{n} → {n2}"));
}

// ── AGENT_STUDIO_PROBE=media (M4) ────────────────────────────────────────────

async fn media_steps(p: &mut P, cx: &mut AsyncApp) {
    use crate::images::Slot;
    use studio_core::media::{image_view, ImageSrc};
    let tv = cx.update(|cx| p.ws.read(cx).probe_thread_view());
    let store = cx.update(|cx| tv.read(cx).image_store());
    p.open(cx, "M4 images").await;
    p.until_long(cx, "MEDIA demo reply arrived", |p, cx| last_reply(&p.items(cx)).contains("docs/missing.png")).await;
    // What each image shows now: (raw src, slot, placeholder text).
    let state = |cx: &App| -> Vec<(String, Option<Slot>, Option<String>)> {
        let s = store.read(cx);
        tv.read(cx)
            .image_refs()
            .into_iter()
            .map(|(_, r)| {
                let slot = s.peek(r.key);
                let load = slot.as_ref().map_or(studio_core::media::Load::Pending, |x| x.load());
                let v = image_view(
                    Some(&r.raw),
                    Some(&r.alt),
                    Some(&r.title),
                    &r.src,
                    s.loadable(&r.src) || !matches!(r.src, ImageSrc::File { .. }),
                    &load,
                );
                (r.raw.chars().take(40).collect(), slot, v.placeholder.map(|p| p.text))
            })
            .collect()
    };
    let ready = |s: &Option<Slot>| matches!(s, Some(Slot::Ready(_)));
    p.expect(cx, "MEDIA-001/004 COMP-004 the thread has 10 images (pasted, tool, 8 in markdown)", |_, cx| {
        tv.read(cx).image_refs().len() == 10
    });
    p.until(cx, "MEDIA-001 file PNG, SVG and data: images decode off-thread", |_, cx| {
        let st = state(cx);
        ["docs/shot.png", "docs/diagram.svg", "data:image/png;base64,"]
            .iter()
            .all(|src| st.iter().filter(|(r, _, _)| r.starts_with(src)).all(|(_, s, _)| ready(s)))
            && st.iter().filter(|(r, s, _)| r.starts_with("data:") && ready(s)).count() == 3
    })
    .await;
    p.until(cx, "MEDIA-004 tool screenshot and COMP-004 pasted image decode", |_, cx| {
        let refs = tv.read(cx).image_refs();
        let s = store.read(cx);
        refs.iter().filter(|(_, r)| matches!(r.src, ImageSrc::Data { .. })).all(|(_, r)| ready(&s.peek(r.key)))
    })
    .await;
    let cwd = cx.update(|cx| p.ws.read(cx).probe_cwd()).unwrap_or_default();
    let missing = format!("{cwd}/docs/missing.png");
    let want = [
        "Only https images can load: http://example.com/x.png".to_string(),
        "Outside the project folder: /etc/hosts.png".to_string(),
        "Home-relative paths are not supported: ~/x.png".to_string(),
        format!("Couldn't load the image (404 ENOENT: no such file or directory, stat '{missing}'): {missing}"),
    ];
    p.until(cx, "MEDIA-002 placeholders carry Electron's reasons", |_, cx| {
        let got: Vec<String> = state(cx).into_iter().filter_map(|(_, _, t)| t).filter(|t| !t.contains("https://")).collect();
        got == want
    })
    .await;
    // The web image: give the download up to 10 s to settle.
    for _ in 0..100 {
        let settled = cx.update(|cx| state(cx).into_iter().any(|(r, s, _)| r.starts_with("https://") && !matches!(s, Some(Slot::Loading))));
        if settled {
            break;
        }
        p.wait(cx, 100).await;
    }
    let https = cx.update(|cx| state(cx).into_iter().find(|(r, _, _)| r.starts_with("https://")));
    match https {
        Some((_, Some(Slot::Ready(_)), _)) => p.check("MEDIA-001 https image loaded (network)", true, ""),
        Some((_, s, t)) => eprintln!(
            "[probe] NOTE https image not loaded (offline?): {} {:?}",
            matches!(s, Some(Slot::Loading)).then_some("still loading").unwrap_or("failed"),
            t
        ),
        None => p.check("MEDIA-001 https image present", false, ""),
    }

    // MEDIA-005: the gallery, keys captured from the composer.
    p.type_text(cx, "draft");
    let opened = cx.update(|cx| p.w.update(cx, |_, window, cx| tv.update(cx, |tv, cx| tv.open_gallery_at(1, window, cx))).unwrap_or(false));
    p.wait(cx, 200).await;
    let count = cx.update(|cx| tv.read(cx).lightbox_state().map_or(0, |s| s.1));
    p.check(
        "MEDIA-005 lightbox opens at the 2nd image",
        opened && cx.update(|cx| tv.read(cx).lightbox_state().map(|s| s.0)) == Some(1),
        "",
    );
    // Pasted + tool + shot + svg + dot (+ https when it loaded); failed and blocked ones are not in it.
    p.check("MEDIA-005 gallery = images that can show, in chat order", (5..=6).contains(&count), &format!("{count}"));
    p.expect(cx, "MEDIA-005 caption of the tool image", |_, cx| {
        tv.read(cx).lightbox_state().is_some_and(|s| {
            s.2 == format!("{} — image 1", studio_core::cards::display_title(Some("fetch"), "Screenshot https://example.com"))
        })
    });
    p.key(cx, "right");
    p.key(cx, "right");
    p.wait(cx, 100).await;
    p.expect(cx, "MEDIA-005 → twice moves on two", |_, cx| tv.read(cx).lightbox_state().map(|s| s.0) == Some(3));
    for _ in 0..4 {
        p.key(cx, "left");
    }
    p.wait(cx, 100).await;
    p.expect(cx, "MEDIA-005 ← wraps around", |_, cx| tv.read(cx).lightbox_state().map(|s| s.0) == Some(count - 1));
    p.key(cx, "escape");
    p.wait(cx, 100).await;
    p.expect(cx, "MEDIA-005 Esc closes", |_, cx| tv.read(cx).lightbox_state().is_none());
    p.expect(cx, "MEDIA-005 the composer saw none of the keys", |p, cx| p.text(cx) == "draft");
    p.clear(cx);
    let used = cx.update(|cx| store.read(cx).used_bytes());
    p.check(
        "MEDIA cache holds the decoded images (bounded by the budget)",
        used > 0 && used < crate::images::CACHE_BUDGET,
        &format!("{used} bytes"),
    );
}
