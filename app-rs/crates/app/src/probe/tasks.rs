//! `AGENT_STUDIO_PROBE=tasks` (P2-M3): on top of the demo seed it makes an
//! agent "Lan" with a task session and sends her front chat an app note and a
//! task-update notice (text + `_meta.agentStudio.notices`, as the engine
//! does), then checks the cards (CHAT-022/023: system line, two cards, chips,
//! fold, steps — real clicks), "Open task" (AGENT-007, NAV-017: real click),
//! the task's adopted character, the controller role from the session menu
//! (SESS-010: badge, label, moving it), the studio relay answered by this app
//! (STUDIO-001…008: a test call stands in for the controller's MCP server)
//! and the timeline rail (CHAT-018). AGENT_STUDIO_PROBE_SHOTS=<dir> saves
//! screenshots on the way.

use super::P;
use engine_client::Client;
use gpui::{App, AsyncApp};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use studio_core::studio::NOT_CONTROLLER;
use studio_core::thread::ThreadItem;

const AGENT: &str = "Lan";
const TASK_ID: &str = "viet-7a";
const TASK_TITLE: &str = "Sửa lỗi “Đăng nhập” – ⌘K 🚀";
const OTHER_TASK: &str = "pub-1x2y";
const NOTE: &str = "Phiên này sẽ được khởi động lại sau lượt này – ⌘R";
const TARGET: &str = "refactor-parser";

/// The notice block the engine's task-notice.ts would send for a finished
/// task (long Vietnamese reply, 8 of 11 steps) and one waiting for approval.
fn notices_block() -> Value {
    let mut reply = String::from("## Kết quả\n\nĐã sửa xong lỗi đăng nhập. Tất cả kiểm thử đều qua ✅\n");
    for i in 1..=18 {
        reply.push_str(&format!("\n- Dòng {i}: kiểm tra phiên – ổn định ⌘"));
    }
    let steps: Vec<Value> = (4..=11)
        .map(|i| {
            let status = match i {
                10 => "failed",
                11 => "in_progress",
                _ => "completed",
            };
            json!({ "title": format!("Bước {i}: đọc src/login.ts – 🚀"), "status": status })
        })
        .collect();
    let step_lines: Vec<String> = steps
        .iter()
        .map(|s| {
            let st = s["status"].as_str().unwrap_or("");
            format!("- {}{}", s["title"].as_str().unwrap_or(""), if st == "completed" { String::new() } else { format!(" ({st})") })
        })
        .collect();
    let wait = "Waiting for the user to approve: Bash npm publish – 🚀";
    let text = format!(
        "[Agent Studio] Task {TASK_ID} (\"{TASK_TITLE}\") finished its turn.\n\nReply:\n{reply}\n\nRecent steps (last 8 of 11):\n{}\n\n---\n\nTask {OTHER_TASK} (\"Phát hành\") is waiting for the user.\n\nReply: (no text in its latest turn)\n\n{wait}",
        step_lines.join("\n")
    );
    json!({
        "type": "text",
        "text": text,
        "_meta": { "agentStudio": { "notices": [
            { "kind": "task", "taskId": TASK_ID, "title": TASK_TITLE, "status": "done", "reply": reply, "replyCut": 0, "waitingOn": [], "steps": steps, "stepCount": 11 },
            { "kind": "task", "taskId": OTHER_TASK, "title": "Phát hành", "status": "waiting", "reply": "", "replyCut": 0, "waitingOn": [wait], "steps": [], "stepCount": 0 }
        ] } }
    })
}

fn settle(c: &Client, sid: &str) {
    std::thread::sleep(Duration::from_millis(300));
    let end = Instant::now() + Duration::from_secs(15);
    while Instant::now() < end {
        if c.snapshot(sid).ok().flatten().is_some_and(|s| s.acp_session_id.is_some() && s.claude_status.as_deref() != Some("working")) {
            return;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
}

/// Lan, her task session, and the app's messages in her front chat: (front, task).
fn seed(c: &Client) -> Option<(String, String)> {
    let lan = c.create_agent(AGENT, "Kiểm thử – QA ⌘").ok()?;
    let front = lan.session.id.clone();
    settle(c, &front);
    let task = c.create_agent_session(&lan.agent.home, &format!("{AGENT} · {TASK_TITLE}"), &lan.agent.id, Some(TASK_ID)).ok()?;
    settle(c, &task.id);
    c.prompt_text(&task.id, "Sửa lỗi đăng nhập").ok()?;
    settle(c, &task.id);
    c.prompt_text(&front, &format!("[Agent Studio] {NOTE}")).ok()?;
    settle(c, &front);
    c.prompt(&front, json!([notices_block()])).ok()?;
    settle(c, &front);
    Some((front, task.id))
}

impl P {
    fn app_rows(&self, cx: &App) -> Vec<crate::thread_view::ProbeAppRow> {
        self.ws.read(cx).probe_thread_view().read(cx).probe_app_rows()
    }

    fn task_row(&self, cx: &App) -> Option<crate::thread_view::ProbeAppRow> {
        self.app_rows(cx).into_iter().find(|r| r.task_ids.first().map(String::as_str) == Some(TASK_ID))
    }

    fn controller_of(&self, cx: &App, sid: &str) -> bool {
        self.ws.read(cx).is_controller(sid)
    }

    async fn reveal_task_row(&mut self, cx: &mut AsyncApp) {
        if let Some(ix) = cx.update(|cx| self.task_row(cx).map(|r| r.ix)) {
            self.tv_do(cx, move |tv, _, cx| tv.probe_reveal(ix, cx));
            self.wait(cx, 250).await;
            self.wait(cx, 100).await;
        }
    }

    /// A studio tool call as the controller's MCP server makes it.
    async fn studio(&self, cx: &mut AsyncApp, caller: &str, tool: &str, args: Value) -> Option<engine_client::studio::StudioResult> {
        let c = cx.update(|cx| self.ws.read(cx).client.clone());
        let (caller, tool) = (caller.to_string(), tool.to_string());
        cx.background_executor().spawn(async move { c.studio_request(&caller, &tool, args, Duration::from_secs(90)).ok() }).await
    }

    /// AGENT_STUDIO_PROBE_SHOTS=<dir>: save the window as <dir>/<name>.
    pub(super) async fn shot(&self, cx: &mut AsyncApp, name: &str) {
        let Some(dir) = std::env::var_os("AGENT_STUDIO_PROBE_SHOTS") else { return };
        self.wait(cx, 300).await;
        let path = std::path::Path::new(&dir).join(name);
        cx.update(|cx| {
            let r = self.w.update(cx, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
                window.render_to_image()
            });
            match r {
                Ok(Ok(img)) => match img.save(&path) {
                    Ok(()) => eprintln!("[probe] INFO screenshot {}", path.display()),
                    Err(e) => eprintln!("[probe] INFO screenshot failed: {e}"),
                },
                _ => eprintln!("[probe] INFO screenshot failed"),
            }
        });
    }
}

pub async fn steps(p: &mut P, cx: &mut AsyncApp) {
    p.until_long(cx, "demo seeded (M1 demo session open)", |p, cx| p.ws.read(cx).probe_thread().1 >= 8).await;
    let c = cx.update(|cx| p.ws.read(cx).client.clone());
    let seeded = cx.background_executor().spawn(async move { seed(&c) }).await;
    let Some((front, task)) = seeded else {
        p.check("seed Lan, her task and the notices", false, "engine calls failed");
        return;
    };
    p.until(cx, "Lan's sessions listed", |p, cx| p.named_sid(cx, AGENT).is_some() && p.ws.read(cx).sessions.iter().any(|m| m.id == task))
        .await;
    let f = front.clone();
    p.ws_do(cx, move |ws, window, cx| ws.select(f, window, cx));

    // CHAT-022: the app's note is a quiet system line, not a bubble.
    p.until(cx, "CHAT-022 '[Agent Studio] …' is a system line", |p, cx| p.app_rows(cx).iter().any(|r| r.system.as_deref() == Some(NOTE)))
        .await;
    p.expect(cx, "CHAT-022 app messages aren't in prompt history", |p, cx| {
        let items = p.ws.read(cx).probe_items();
        studio_core::composer::prompt_history(&items).iter().all(|h| !h.starts_with("[Agent Studio]"))
    });

    // CHAT-023: one card per notice.
    p.until(cx, "CHAT-023 the notice is two task cards (_meta)", |p, cx| {
        p.task_row(cx).is_some_and(|r| r.task_ids == [TASK_ID, OTHER_TASK])
    })
    .await;
    p.expect(cx, "CHAT-023 chips: Finished its turn / Needs you", |p, cx| {
        p.task_row(cx).is_some_and(|r| r.chips == ["Finished its turn", "Needs you"])
    });
    let t2 = task.clone();
    p.until(cx, "AGENT-007 'Open task' only where the task's session is known", move |p, cx| {
        p.task_row(cx).is_some_and(|r| r.open == [Some(t2.clone()), None])
    })
    .await;
    p.expect(cx, "CHAT-023 the long reply is folded; the empty one isn't", |p, cx| {
        p.task_row(cx).is_some_and(|r| r.tall == [true, false] && r.expanded == [false, false])
    });
    p.expect(cx, "CHAT-023 the card row is not a user bubble on the rail", |p, cx| {
        let ix = p.task_row(cx).map(|r| r.ix).unwrap_or(0);
        p.ws.read(cx).probe_thread_view().read(cx).probe_rails().get(ix) == Some(&(false, false))
    });
    p.reveal_task_row(cx).await;
    p.shot(cx, "p2-m3-task-cards.png").await;

    // Show more / Show less and the steps list: real clicks.
    let clicked = p.click_hit(cx, &format!("task-steps-{TASK_ID}"), false).await;
    p.until(cx, "CHAT-023 'N steps' opens the list with '3 earlier steps'", move |p, cx| {
        clicked && p.task_row(cx).is_some_and(|r| r.steps_open[0] && r.earlier[0].as_deref() == Some("3 earlier steps"))
    })
    .await;
    p.reveal_task_row(cx).await;
    p.shot(cx, "p2-m3-task-steps.png").await;
    let clicked = p.click_hit(cx, &format!("task-more-{TASK_ID}"), false).await;
    p.until(cx, "CHAT-023 'Show more' unfolds the reply", move |p, cx| clicked && p.task_row(cx).is_some_and(|r| r.expanded[0])).await;
    p.reveal_task_row(cx).await;
    let clicked = p.click_hit(cx, &format!("task-more-{TASK_ID}"), false).await;
    p.until(cx, "CHAT-023 'Show less' folds it again", move |p, cx| clicked && p.task_row(cx).is_some_and(|r| !r.expanded[0])).await;

    // AGENT-007: the task wears the agent's character.
    let (f2, t3) = (front.clone(), task.clone());
    p.expect(cx, "AGENT-007 the task session has the agent's character", move |p, cx| {
        let chars = &p.ws.read(cx).roster.chars;
        let (a, b) = (chars.session_character(&f2), chars.session_character(&t3));
        !a.named().is_empty() && a.name == b.name && a.animal() == b.animal()
    });

    // NAV-017: "Open task" opens the task's chat (real click).
    p.reveal_task_row(cx).await;
    let clicked = p.click_hit(cx, &format!("task-open-{TASK_ID}"), false).await;
    let t4 = task.clone();
    p.until(cx, "NAV-017 'Open task' opens the task's chat", move |p, cx| {
        clicked && p.ws.read(cx).selected.as_deref() == Some(t4.as_str())
    })
    .await;

    // SESS-010: the controller role from the session menu.
    let Some(target) = cx.update(|cx| p.named_sid(cx, TARGET)) else {
        p.check("the demo's plain session", false, TARGET);
        return;
    };
    p.open_menu_for(cx, &target);
    p.expect(cx, "SESS-010 the menu offers 'Make Controller Session'", |p, cx| {
        p.menu_labels_now(cx).iter().any(|l| l == "Make Controller Session")
    });
    let chose = p.choose_menu(cx, "controller");
    let t5 = target.clone();
    p.until(cx, "SESS-010 Make Controller Session → it is the controller", move |p, cx| {
        chose && p.controller_of(cx, &t5) && !p.ws.read(cx).chrome.busy.contains_key(&t5)
    })
    .await;
    let t6 = target.clone();
    p.ws_do(cx, move |ws, window, cx| ws.select(t6, window, cx));
    p.wait(cx, 300).await;
    p.shot(cx, "p2-m3-controller.png").await;
    p.open_menu_for(cx, &target);
    p.expect(cx, "SESS-010 its menu now reads 'Remove Controller Role'", |p, cx| {
        p.menu_labels_now(cx).iter().any(|l| l == "Remove Controller Role")
    });
    p.shot(cx, "p2-m3-controller-menu.png").await;
    p.ws_do(cx, |ws, _, cx| {
        ws.chrome.menu = None;
        cx.notify();
    });
    p.open_menu_for(cx, &front);
    let chose = p.choose_menu(cx, "controller");
    let (f3, t7) = (front.clone(), target.clone());
    p.until(cx, "SESS-010 making another session controller moves the role", move |p, cx| {
        chose && p.controller_of(cx, &f3) && !p.controller_of(cx, &t7) && !p.ws.read(cx).chrome.busy.contains_key(&f3)
    })
    .await;

    // STUDIO-001…008: the relay answered by this app.
    let r = p.studio(cx, &front, "list_sessions", json!({})).await;
    let f4 = front.clone();
    p.check(
        "STUDIO-002 list_sessions from the controller (answered by this app)",
        r.as_ref().is_some_and(|r| !r.is_error && r.text.contains(&format!("\"{AGENT}\" (this session, the controller) — id: {front}"))),
        &format!("{r:?}"),
    );
    // The relay logs right after it answers: poll.
    p.until(cx, "STUDIO-001 the app claimed and answered it", move |p, cx| {
        p.ws.read(cx).relay_log.lock().unwrap().iter().any(|(t, c, e)| t == "list_sessions" && *c == f4 && !e)
    })
    .await;
    let r = p.studio(cx, &target, "list_sessions", json!({})).await;
    p.check(
        "STUDIO-001 a session that isn't the controller is refused",
        r.as_ref().is_some_and(|r| r.is_error && r.text == NOT_CONTROLLER),
        &format!("{r:?}"),
    );
    let r = p
        .studio(
            cx,
            &front,
            "send_prompt",
            json!({ "session_id": target, "message": "Xin chào – say hi 👋", "wait": true, "timeout_seconds": 60 }),
        )
        .await;
    p.check(
        "STUDIO-004 send_prompt with wait: delivered and finished",
        r.as_ref().is_some_and(|r| !r.is_error && r.text.starts_with(&format!("Session \"{TARGET}\" ({target}): finished its turn."))),
        &format!("{r:?}"),
    );
    let t8 = target.clone();
    p.ws_do(cx, move |ws, window, cx| ws.select(t8, window, cx));
    p.until(cx, "STUDIO-008 the target shows the message as an ordinary user bubble", |p, cx| {
        let items = p.ws.read(cx).probe_items();
        let last_user = items.iter().enumerate().rev().find_map(|(i, it)| match it {
            ThreadItem::User { text, .. } => Some((i, text.clone())),
            _ => None,
        });
        last_user.is_some_and(|(i, t)| {
            t.starts_with(&format!("[Message from session \"{AGENT}\""))
                && t.ends_with("Xin chào – say hi 👋")
                && !p.app_rows(cx).iter().any(|r| r.ix == i)
        })
    })
    .await;
    let r = p.studio(cx, &front, "read_session", json!({ "session_id": target, "turns": 1 })).await;
    p.check(
        "STUDIO-003 read_session shows the delivered turn",
        r.as_ref().is_some_and(|r| r.text.contains("User: [Message from session") && r.text.contains("Assistant: Echo: ")),
        &format!("{r:?}"),
    );
    let r = p.studio(cx, &front, "cancel_turn", json!({ "session_id": target })).await;
    p.check(
        "STUDIO-007 cancel_turn on an idle session",
        r.as_ref().is_some_and(|r| r.text == format!("Session \"{TARGET}\" isn't running a turn.")),
        &format!("{r:?}"),
    );

    // CHAT-018: the rail joins neighbouring timeline rows only.
    let Some(tools) = cx.update(|cx| p.named_sid(cx, "M3 tool cards")) else {
        p.check("the demo's tool-card session", false, "");
        return;
    };
    p.ws_do(cx, move |ws, window, cx| ws.select(tools, window, cx));
    p.until(cx, "M3 tool cards open", |p, cx| p.ws.read(cx).probe_items().len() >= 6).await;
    p.wait(cx, 200).await;
    p.expect(cx, "CHAT-018 rail: user rows off it, tool rows joined, segments meet", |p, cx| {
        let items = p.ws.read(cx).probe_items();
        let rails = p.ws.read(cx).probe_thread_view().read(cx).probe_rails();
        let users_off = items.iter().zip(&rails).all(|(it, r)| !matches!(it, ThreadItem::User { .. }) || *r == (false, false));
        let joined = rails.contains(&(true, true));
        let meet = rails.windows(2).all(|w| w[0].1 == w[1].0);
        users_off && joined && meet && rails.last().is_some_and(|r| !r.1)
    });
    p.shot(cx, "p2-m3-rail.png").await;

    // Clean up the role.
    p.open_menu_for(cx, &front);
    let chose = p.choose_menu(cx, "controller");
    let f5 = front.clone();
    p.until(cx, "SESS-010 Remove Controller Role → no controller", move |p, cx| {
        chose && !p.ws.read(cx).sessions.iter().any(|m| m.controller == Some(true)) && !p.ws.read(cx).chrome.busy.contains_key(&f5)
    })
    .await;
}
