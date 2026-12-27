# Phase 1 summary — core chat (M1–M5)

Phase 1 of [PLAN.md](../../docs/rewrite/PLAN.md) ("core chat daily-usable,
local engine") is code-complete as of 2026-12-27 (M1–M5 on
`feat/app-rs-m1` … `feat/app-rs-m5`, each built on the previous one, no PR yet).
Everything was checked on macOS arm64 against the sandbox daemon with the fake
Claude adapter; **Linux and a real Claude session have not been run** (PLAN's
Phase 1 exit also asks for a 2-hour real session — not done).

Legend: ✅ done · ◐ partial (the missing part and its phase in the note) ·
⏳ deferred (target phase). Details per milestone: [m1](m1-acceptance.md),
[m2](m2-acceptance.md), [m3](m3-acceptance.md), [m4](m4-acceptance.md),
[m5](m5-acceptance.md).

**Totals (78 Phase 1 IDs): 67 ✅ · 10 ◐ · 1 ⏳.**

## Per-ID status

| ID | Status | Milestone | Note |
|---|---|---|---|
| WIN-005 Session pill | ◐ | M5 | Dot, host › project › title, status, chevron, tooltip, right-click menu, inline rename. Avatar / controller / unread / capture badges and click → switcher: **P2**. Sits above the thread until the frameless title bar (**P0**). |
| WIN-006 Session actions | ◐ | M5 | "…" menu. Links / tag / pin / roster / maximize buttons: **P2/P4**. |
| WIN-013 External links | ✅ | M1 | System browser; nothing navigates the window. |
| WIN-014 Link context menu | ✅ | M5 | App-drawn menu (Electron: native). |
| UI-001 Error banner | ✅ | M5 | |
| UI-002 Toasts | ✅ | M5 | |
| UI-003 Context menu | ✅ | M5 | `ui::menu`. |
| UI-004 Prompt dialog | ✅ | M5 | Widget done; first caller Save As (**P4**). |
| UI-005 Confirm / error dialogs | ✅ | M5 | |
| SESS-001 New Session picker | ✅ | M5 | Local; remote hosts + board scope with **P2/P3** (logic in the fixture). |
| SESS-002 Browse folder | ◐ | M5 | Local native dialog; remote folder picker **P3**. |
| SESS-004 Open a session's chat | ✅ | M1 | From the sessions list; board/roster/notifications are P2 IDs of their own. |
| SESS-007 Rename inline | ✅ | M5 | |
| SESS-008 Regenerate title | ✅ | M5 | + toast when nothing comes back (difference). |
| SESS-009 Restart | ✅ | M5 | |
| SESS-011 Delete | ✅ | M5 | |
| SESS-012 Live session list | ◐ | M1/M5 | Local host, pushes, re-list after reconnect; multi-host union **P3**. |
| CHAT-001 Attach + stream | ✅ | spike/M1 | Subscribe-before-snapshot, seq dedupe. |
| CHAT-002 Thread model | ✅ | M1 | Incremental `ThreadModel`; `build-thread.json`. |
| CHAT-003 Resync | ✅ | M5 | Socket drop + daemon SIGKILL contract tests. |
| CHAT-004 Loading overlay | ✅ | M5 | Also after `/resume`. |
| CHAT-005 Connection-lost banner | ✅ | M5 | Electron's backoff. |
| CHAT-006 Empty thread | ✅ | M1 | |
| CHAT-007 User bubbles | ✅ | M1/M4 | Text + image thumbnails. |
| CHAT-008 GFM markdown | ✅ | M1/M3 | Own renderer (selection survives virtualisation). |
| CHAT-009 Code blocks + Copy | ✅ | M3 | Highlighted (D7). |
| CHAT-010 Web links | ✅ | M1/M5 | Click + right-click menu. |
| CHAT-011 File paths | ◐ | M1 | Linkified and resolved; **opening** waits for editor tabs (**P4**; logs meanwhile). |
| CHAT-012 Gitignored / new files | ✅ | M1 | Local disk check; SSH with **P3**. |
| CHAT-013 Thinking | ✅ | M3 | |
| CHAT-014 Working indicator | ✅ | M3 | |
| CHAT-015 Interrupted | ✅ | M1 | |
| CHAT-016 Error rows | ✅ | M1 | |
| CHAT-017 Model/effort notices | ✅ | M1/M5 | Seen live in M5 (model switch). |
| CHAT-018 Timeline | ◐ | M3/M5 | Dots, pulse, bookmark glyph; the connecting rail line is missing (cosmetic, any phase). |
| CHAT-019 Auto-scroll + jump | ✅ | M1 | |
| CHAT-020 Bookmarks | ✅ | M5 | Persisted in the Electron store's JSON shape. |
| CHAT-021 Copy / Mention popover | ✅ | M1/M2 | Copy is plain text (GPUI has no rich clipboard flavour). |
| CHAT-022 App system messages | ✅ | M3 | Incl. the agreed history fix. |
| MEDIA-001 Inline images | ✅ | M4 | SSH projects with **P3**. |
| MEDIA-002 Placeholders | ✅ | M4 | |
| MEDIA-003 Agent folders | ◐ | M4 | Logic + `listAgents` wired; not run against a real agent (**P2** brings agents). |
| MEDIA-004 Tool images | ✅ | M4 | |
| MEDIA-005 Lightbox | ✅ | M4 | |
| MEDIA-006 Open file / Reveal | ◐ | M4 | Reveal ✅; Open file → editor (**P4**). |
| TOOL-001…TOOL-006 | ✅ | M3 | Header, status, expand, inline LCS diffs, output, plan card. |
| PERM-001 Permission card | ✅ | M3 | |
| PERM-002 Answered | ✅ | M3 | |
| PERM-003 Plan approval | ◐ | M3 | Plan as markdown + Copy; "Open in tab" needs editor tabs (**P4**). |
| PERM-004 Waiting hint | ✅ | M2 | |
| PERM-005 Question forms | ✅ | M3/M4 | |
| COMP-001…COMP-007 | ✅ | M2 | Multi-line, send/stop, Esc, pasted images, drafts, history, @skill. |
| COMP-008 Clears "follow up" | ⏳ | — | The unread/follow-up flag is view-prefs state (**P2**). |
| COMP-009 Context meter | ✅ | M2 | |
| CMD-001…CMD-007 | ✅ | M2 | Incl. `/resume` picker and agent commands. |
| MODEL-001…MODEL-005 | ✅ | M5 | |
| BROW-003 External browser | ◐ | M5 | Open-in-new-window logic (`host::opener`); the browser picker UI is part of the links popover (**P2**). |

Not in the ID list but done along the way: PLAN D7 (chat highlighting), D8
(curl for https images until P3), the M3 form fix (cleared field sent as `""`).

## Known gaps (beyond the ◐/⏳ rows)

- **Linux untested** (all milestones); IME untested; no real Claude session run.
- No frameless title bar, app menu, prefs store or Electron prefs import (all
  **Phase 0**, which was folded into later work and is still open): bookmarks
  and recent commands live in `<app data>/agent-studio-rs/` in their Electron
  JSON shapes, ready for the import.
- No roster/board/needs-you/agents/accounts (**P2**), no SSH (**P3**), no
  files/editors/terminal (**P4**), no HTML/Mermaid/PDF (**P5**).
- Mermaid fences show highlighted source; ```html fences show source + "Open in
  browser" (as planned until P5).
- Single host only: the `Hub` is one connection with reconnect; the multi-host
  union is P3 work (the per-host `Connector` is the seam).
- The studio MCP relay (`onStudioRequest`, STUDIO-*) is not answered by the Rust
  app (**P2**): a controller session's agent-studio tools only work while the
  Electron app is also running.

## Perf and size (release, MacBook Apple Silicon)

| | |
|---|---|
| binary | **30.94 MB** (M1 13.2 → M2 27.5 gpui-component → M3 28.7 syntect → M4 30.0 images → M5 30.94, +0.95 MB, no new crate) |
| idle RSS, demo (9 sessions, a markdown thread open) | ~88.5 MB, 0 % CPU (spike: ~41 MB with 3 plain sessions, before gpui-component/syntect/images) |
| 5 000-item thread build | model 4.6 ms + rows/markdown 3.8 ms |
| streaming into a 5 000-item thread, per chunk | p50 0.36 ms, p95 0.60 ms (M4: 0.20 / 0.37; single run, not investigated — far under budget) |
| frame CPU while streaming | p50 1.5 ms, p95 3.5 ms, max 10.4 ms (60 fps budget 16.7 ms) |
| reconnect after a daemon kill (sandbox) | first attempt after the 0.5–0.9 s backoff, then `connect-info` starts a new daemon and connects (not timed precisely; well inside the probe's 15 s window) |
| tests | `cargo test --workspace` (incl. 13 engine contract tests on real daemons), `npm test` (457 unit + 59 engine), window probes composer 47 / cards 32 / media 15 / m5 55 |

## What's needed before the user can try it daily

The Rust app is usable for local chat today when run from a checkout, but three
things stand between that and "try it daily":

### 1. Run against the installed engine without retiring it (PLAN §2.8)

How the engine identity works (from `engine/src/constants.ts`,
`ensure-daemon.ts`): the daemon socket is
`~/.agent-studio/agent-studio-<hash(state dir)>-<hash(ENGINE_ID)>-daemon.sock`,
`ENGINE_ID = VERSION+BUILD_ID` (content hash of the engine build). `connect-info`
first tries **its own build's socket**; only if nothing answers there does it
retire every other daemon of the state dir and start its own. So two clients
share a daemon exactly when they run the **same engine build**.

The packaged Electron app ships its engine outside the asar
(`extraResources`): `Agent Studio.app/Contents/Resources/engine/{dist,
node_modules, package.json}` on macOS (`resources/engine` in the AppImage), and
it runs `cli.js` with its own binary as Node (`ELECTRON_RUN_AS_NODE=1`).
Therefore the Rust app can share the user's daemon **with no new code**:

```bash
AGENT_STUDIO_ENGINE_DIR="/Applications/Agent Studio.app/Contents/Resources/engine" \
AGENT_STUDIO_NODE="/Applications/Agent Studio.app/Contents/MacOS/Agent Studio" \
  ./target/release/agent-studio-gpui
```

(`engine::connect_info` already sets `ELECTRON_RUN_AS_NODE=1` and
`AGENT_STUDIO_MCP=1`, the same as Electron.) Same `cli.js`, same ENGINE_ID → it
finds the running daemon and connects; nothing is retired. M5's reconnect also
goes through `connect-info`, which is what Electron does on its local reconnect.

What should be added before handing it over (small, Phase 0 "engine id guard"):
- **Default to the installed engine** when present (look for the Electron app's
  `Resources/engine`), instead of `<repo>/engine` — the current default is the
  dangerous one: a repo build with a different ENGINE_ID retires the user's
  daemon (sessions survive as suspended, but running turns are dropped).
- **Guard**: before `connect-info`, run `cli.js version`; if a daemon of this
  state dir is alive (`daemon.pid`) and its socket is not this build's, refuse
  and show "Another engine build is running" unless started with
  `--own-engine` (+ a confirm). This makes the safe path the only silent one.
- Keep using the Electron binary as Node until the bundled Node (D3) ships.

### 2. A packaged app

A `.app` ("Agent Studio (Rust)", own bundle id `co.uk.wolflogic.agentstudio.rs`)
via cargo-packager with the icons, signed with the existing self-signed
identity (D4). Until the bundled Node exists it can rely on the installed
Electron app for the engine and Node (point 1), so the bundle is just the
binary + assets (~31 MB). Without it the user would run it from a terminal.

### 3. Fill the gaps the user hits first

- The user's daily work is agents on agent-vm1 over SSH → **Phase 3** is the
  real daily-driver point (as planned). Before that the Rust app is only for
  local sessions.
- Without the roster / needs-you / agents (P2) it's one session at a time from
  a plain list; fine for trying chat, not for running a team.
- A real-session smoke test on macOS and Linux (2 h, PLAN's Phase 1 exit) and a
  look at IME.

**Recommendation:** do point 1 (installed-engine default + guard) and a minimal
point 2 (unsigned/self-signed `.app`) as one small task — about 2–3 days — so the
user can try local chat side by side with Electron safely; then start Phase 2.
