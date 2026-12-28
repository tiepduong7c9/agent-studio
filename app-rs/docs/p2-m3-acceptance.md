# P2-M3 — ACCEPTANCE.md results (agent tasks, task-update cards, controller, studio relay)

Checked on 2026-12-28, macOS arm64, `--sandbox --demo` (fake Claude adapter,
throwaway daemon). On top of the demo seed the `tasks` probe makes an agent
"Lan" with a task session and sends her front chat what the engine sends: an
"[Agent Studio] …" note and a task-update notice for two tasks (text +
`_meta.agentStudio.notices`, a long Vietnamese reply, 8 of 11 steps, one task
waiting for approval). Plan: [PLAN.md §3, P2-M3](../../docs/rewrite/PLAN.md).
No engine change, no new crate.

Layers, as before:

1. **Logic** (`studio_core`, no GPUI, no IO) against shared fixtures generated
   from the TypeScript (`npm run fixtures`):
   - `app_messages.rs` ← **`app-messages.json`** (5 → 23 cases): the port of
     `parseAppMessage` (notices from `_meta`, else the current and the legacy
     text formats; non-ASCII titles, replies and steps; a cut reply; an exited
     task; a header not at the start; bad / empty `_meta`), plus what
     `AppMessageCard.tsx` draws (`appMessageView`: chip, title tooltip, empty /
     "…" / "Reply cut here (1,234 more characters in the task)." notes,
     interrupted / error / waiting lines, "N steps", "N earlier steps", step
     icons) and its `useTaskSession` (`taskSession`: which session "Open task"
     opens) — the inline TSX transcribed in `tests/unit/task-cards.mjs`;
   - `studio.rs` + `engine_client::studio` ← new **`studio-tools.json`** (49
     cases): the real `createStudioTools` (`src/main/studio-tools.ts`) run
     against a fake world (`tests/unit/studio-tools.mjs`: sessions, host keys,
     snapshots, events after a prompt or a watch, failures) — every tool's text
     and the engine calls it makes: not controller / remote controller /
     unknown tool, list filters, read_session's turns and clipping (UTF-16
     counts), send_prompt refusals, sent, waited for (finished, approval,
     waiting, exited, stop then idle, still working after 1 s), wait_for_session,
     create_session (cwd rules, hosts, named, with a message, waited for),
     cancel_turn, failing engine calls → "Agent Studio couldn't do that: …".
     The fixture runner now awaits async subjects. The Rust test runs the same
     fake world (`engine_client/tests/studio_fixture.rs`).
   - `thread.rs` `rail_segments` (CHAT-018) and `reply_is_tall` (the fold
     estimate) unit-tested.
2. **Engine contract** (`engine_client/tests/studio_contract.rs`, real sandboxed
   daemon + fake adapter): `setController` (one at a time, the ids that changed,
   clear, unknown sid); `studioRequest` with no app attached (the engine's own
   "not connected"); the app side (`studio::serve`) answering `list_sessions`,
   `read_session`, `send_prompt` + wait (the target's history holds the
   labelled message, which is not an app message), refusals, `wait_for_session`
   (idle at once; a `slow` turn → "still working after 1s"), `cancel_turn`
   (idle; a running turn is stopped and reads "(turn interrupted)"),
   `create_session` (cwd rule, unknown host, named with a message and wait);
   moving the role takes effect at once; **two apps attached: six calls, six
   answers in total** (the claim makes sure only one app acts).
3. **Window probe** `AGENT_STUDIO_PROBE=tasks` (28 checks; real clicks on
   "N steps", "Show more" / "Show less" and "Open task"):

```bash
cargo build -p agent-studio-gpui --features screenshot
AGENT_STUDIO_PROBE=tasks ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe
AGENT_STUDIO_PROBE_SHOTS=/tmp/shots AGENT_STUDIO_PROBE=tasks ./target/debug/agent-studio-gpui --sandbox --demo   # + screenshots
```

![Task-update cards: the reply folded, Open task, a task waiting for approval](p2-m3-task-cards.png)

![The steps list open: 3 earlier steps, then the last 8 with their icons](p2-m3-task-steps.png)

![The controller: badge on the pill, the strip card and the roster row; the session menu's Remove Controller Role](p2-m3-controller-menu.png)

![CHAT-018: the timeline rail joins thinking, plan, tools and the reply, and breaks at user bubbles](p2-m3-rail.png)

## Per ID

Legend: ✅ passes its ACCEPTANCE.md test · ◐ partial (what's missing, which milestone).

| ID | Result | How checked / notes |
|---|---|---|
| AGENT-007 Agent task sessions | ✅ | Nesting under the agent, needs-you only while waiting and the character adoption came with P2-M1 (fixtures `roster.json`, `needs-you.json`, `characters.json`); now "Open task" on the card opens the task's chat (real click), and the probe checks the new task wears the agent's character. The board's "Exited" text comes with the board (P2-M4). |
| CHAT-023 Task-update cards | ✅ (difference 1) | One card per notice: title (tooltip "Task <id>"), status chip, "Open task" only when the task's session is known for the same agent, the reply as markdown folded behind "Show more" / "Show less", "…" and "Reply cut here (…)" notes, interrupted / error / waiting lines, "N steps" with "N earlier steps" and check / × / ⊘ / spinner icons; data from `_meta`, else the text (current and legacy). Fixture + probe. The reply is selectable and copyable like a reply. |
| NAV-017 "Open session" routes | ◐ | "Open task" ✅ (real click → the task's chat). The notification click is NOTIF-003 (P2-M6); a link in an HTML preview to a project file needs the preview window and editor tabs (Phase 4/5, D1). |
| SESS-010 Controller session role | ✅ (difference 2) | Session menu "Make Controller Session" / "Remove Controller Role" (local sessions only; busy-disabled), moving the role clears the old one, live sessions whose role changed restart ("restarting…"); network badge with the tooltip on the title pill, the strip cards and the roster rows. Board cards and pins get it with the board (P2-M4). Contract + probe. |
| STUDIO-001 Controller-only relay | ✅ (local host) | The app subscribes `onStudioRequest`, claims each call (first app wins: with Electron also running, only one answers — contract test with two apps), re-checks the caller is the local controller, answers. Not controller → the instructions; unknown tool; failures → "Agent Studio couldn't do that: …"; no app → the engine's own message. Re-subscribed on reconnect. SSH hosts join in Phase 3. |
| STUDIO-002 list_sessions | ✅ | Lines, lanes, the controller marked, `status` / `host` filters, "connected hosts: local", "No matching sessions…". Fixture + contract + probe. |
| STUDIO-003 read_session | ✅ | "--- turn X of Y ---", User / Assistant / "• tool (status)", errors, "(turn interrupted)", pending approvals / questions, 4000-character middle clip, 1–20 turns. |
| STUDIO-004 send_prompt | ✅ | Labelled message, refusals (own session, empty, mid-turn, waiting on the user, a second delivery in flight), delivery confirmed by the session's own user event within 60 s, `wait` with timeout. |
| STUDIO-005 wait_for_session | ✅ | finished / waiting for the user / session ended / still working after N s; refuses itself. |
| STUDIO-006 create_session | ✅ (local host) | Absolute cwd rule (`/`, `~`, drive letter), host check, name, first message (sent / waited for). |
| STUDIO-007 cancel_turn | ✅ | Stops a running turn, "isn't running a turn" when idle, refuses itself. |
| STUDIO-008 Messages from other sessions | ✅ | The delivered message is an ordinary user bubble starting "[Message from session …" (probe, real target chat); not parsed as an app message (contract). |
| CHAT-018 Timeline (rail) | ✅ | The connecting rail (Phase 1 partial): each timeline row joins the next one when that is on the timeline too; user bubbles (incl. app messages), notices and interrupted rows break it; nothing below the last row. Unit test + probe. |

Also **CHAT-022** (Phase 1): its system line ("ⓘ Agent Studio <text>", on the
left in a thin border; Electron's border is dashed, GPUI draws it solid) was not drawn by the Rust app until now — app notes showed as
user bubbles (only the prompt-history half was done). Now drawn; fixture +
probe.

## Differences from Electron (need a yes/no)

1. **Reply fold is estimated, not measured.** Electron folds a reply whose
   rendered height exceeds 260 px. The Rust app can't measure before layout,
   so it estimates from the text (wrapped lines at the card's width, 20 px a
   line, 10 px a blank line). Borderline replies (≈ 12–14 lines) may fold one
   way where Electron folds the other. *Recommend: accept.*
2. **Controller badge also on roster rows.** Electron shows it on board
   cards, pins, the title pill, strip cards and its old session list — its
   newer roster has none. The roster replaced that list in the Rust app, so
   the badge sits there too (PLAN said "pill/rows"). *Recommend: accept.*
3. **Relay log line.** Each answered call writes `[studio] <tool> from <sid>:
   ok|error` to the app log (Electron logs nothing). *Recommend: accept.*
4. **Two edge fixes in the relay port.** A failing session watch no longer
   leaves that session marked "being delivered to" for the rest of the run
   (Electron's `deliver` leaks it), and a clip never splits an emoji (JS can
   cut a surrogate pair). *Recommend: accept.*

## Also fixed

- The P2-M2 LevelDB test fixture's `000003.log` was never committed (the root
  `.gitignore` has `*.log`), so `host` tests failed on a fresh checkout; it is
  committed now with a `.gitignore` exception.

## Numbers

| | |
|---|---|
| release binary | 34.76 MB (P2-M2: 34.48 MB; +0.28 MB, no new crate) |
| probes | composer 47, cards 32, media 15, m5 55, stress 19, load 23 (release, two runs: replay app 40 ms of 250, settled 6 ms after the last byte of 300, UI behind ≤ 9 ms of 250), roster 43, agents 68, **tasks 28** — all pass |
| tests | `cargo test --workspace`, clippy -D warnings with and without `screenshot`, `cargo fmt --check`, `npm test` (unit 629 + engine 59), `tsc -p tsconfig.web.json`, `electron-vite build` |
