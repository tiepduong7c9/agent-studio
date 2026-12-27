# M5 — ACCEPTANCE.md results

Checked on 2026-12-27, macOS arm64, `--sandbox --demo` (fake Claude adapter,
throwaway daemon). M5 closes Phase 1; the per-ID status of all 78 Phase 1 IDs
is in [`phase1-summary.md`](phase1-summary.md). Three layers, as before:

1. **Logic** — new `studio_core` modules against new shared fixtures generated
   from the TypeScript (inline logic transcribed in `tests/unit/*.mjs`, real
   stores driven directly):
   - `models.rs` ← `pickers.json` (15 cases: legacy-model rule, toolbar labels,
     placeholders, pill fallback, the store's `acp_mode`/`acp_model`/`acp_effort`
     handling and optimistic updates),
   - `bookmarks.rs` ← `bookmarks.json` (13: labels, which bookmarks still show,
     reading spot, "previous" stepping, the persisted store),
   - `new_session.rs` + `fuzzy.rs` ← `new-session.json` (10) and the existing
     `fuzzy.json` (6),
   - `session.rs` ← `title-bar.json` (21: pill status and lane, engine status →
     banner, reconnect backoff) and the existing `session-format.json` (11 of 15
     cases; schedule labels are Phase 2),
   - `overlay.rs` (CHAT-004 timing) — unit tests.
2. **Engine** — `engine_client::hub` (Electron's backoff, connectors, attach),
   `SessionThread::begin_resync` and picker state, new calls (`setMode`,
   `setModel`, `setEffort`, `rename`, `regenerateTitle`, `restart`,
   `listProjects`). New contract tests in `engine_client/tests/m5_contract.rs`
   against a real sandbox daemon:
   - socket dropped mid-reply (`stream 40`), reconnect, resync → every chunk
     exactly once, thread equals a fresh attach;
   - **daemon SIGKILLed mid-reply** (`stream 400`), `connect-info` starts a new
     daemon, the session resumes and replays → no duplicate prompts, thread
     equals a fresh attach;
   - engine can't start → 10 attempts, then give up ("Connection lost.");
   - pickers follow `setMode`/`setModel`/`setEffort` (legacy model hides effort);
   - rename / regenerate (null without credentials) / restart + re-attach without
     duplicates / `listProjects` / kill.
   The fake adapter gained `stream N` and a legacy model `claude-opus-4-1` with no
   effort levels (the TS contract test's model list was updated to match).
3. **Window** — `AGENT_STUDIO_PROBE=m5`: **55 checks, all pass** (pickers,
   menus, link menu + clipboard, bookmarks + persistence + jump, session menu,
   inline rename Enter/Escape, regenerate busy + toast, restart → thread equals a
   fresh attach, toasts, prompt / error dialogs, New Session picker + fuzzy +
   create, delete with confirm, overlay after `/resume`, **daemon killed →
   banner → reconnect → thread equals a fresh attach → a new prompt streams**).
   The composer (47), cards (32) and media (15) probes still pass.

```bash
cargo build -p agent-studio-gpui --features screenshot
AGENT_STUDIO_PROBE=m5 ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe
# screenshots: AGENT_STUDIO_SCREENSHOT_M5=banner|pickers|link-menu|session-menu|palette|bookmarks
AGENT_STUDIO_SCREENSHOT_M5=pickers AGENT_STUDIO_SCREENSHOT=docs/m5-pickers.png AGENT_STUDIO_SCREENSHOT_DELAY_MS=15000 \
  ./target/debug/agent-studio-gpui --sandbox --demo
```

![Reconnect banner after the daemon was killed](m5-banner.png)

![Model picker: current lineup, "More models" flyout with the pinned id; mode and effort chips](m5-pickers.png)

![Link right-click menu: Open in System Browser / Open in New Window / Copy Link](m5-link-menu.png)

![Session menu from the title-bar pill: Rename, Regenerate title, Restart session, Delete Session](m5-session-menu.png)

![New Session picker: the project folder and Browse folder…](m5-palette.png)

![A bookmark: gutter glyph, count pill and the list](m5-bookmarks.png)

Not checked: Linux, a real Claude session, a mouse hover over "More models"
(the probe opens it by state / starts it open), the native folder dialog
(SESS-002 step 1 — it can't be driven from a probe; Cancel creating nothing is
by construction), a real 12 s toast expiry, IME in the rename field.

| ID | Result | How checked / notes |
|---|---|---|
| CHAT-003 Resync after reconnect / restart | ✅ | On a drop the app reconnects (below), re-subscribes the open session, then re-fetches its snapshot; `begin_resync` buffers live events until it lands, the snapshot re-seats the thread and buffered events above its highest seq are applied (seqBase floor as in `store.ts`). Restart (SESS-009) uses the same path. Contract tests (socket drop, SIGKILL) + probe (thread equals a fresh attach after both). |
| CHAT-004 Loading overlay | ✅ (+ /resume) | Spinner over the thread while a `loading` snapshot replays; lifts 500 ms after the item count stops changing, or 12 s after it showed (`studio_core::overlay`; Electron restarts its cap with every change, see Differences). Also shown after a `/resume` until the replay settles (as the task asked; Electron shows none there). Probe. |
| CHAT-005 Connection-lost banner | ✅ | "Connection lost — reconnecting…" while retrying with Electron's backoff (500, 1000, 2000, 4000, 8000… ms + 0–400 ms jitter, 10 attempts), "Connection lost." after giving up. Local reconnect re-runs `connect-info`, which starts the daemon again. Fixture `title-bar.json`, hub unit tests, contract give-up test, probe + `m5-banner.png`. |
| CHAT-010 Web links (step 2) | ✅ | Right-click on a web link → Open in System Browser / Open in New Window / Copy Link. Probe (rows, Copy Link → clipboard). |
| CHAT-018 Timeline (bookmark glyph) | ✅ | Bookmarked rows show a bookmark glyph instead of the dot. The connecting rail line is still missing (◐ overall). |
| CHAT-020 Reading bookmarks | ✅ | After 0.9 s scrolled up: "Bookmark this spot" / "Bookmarked" for the item at the viewport top (+ px offset); the count pill steps to the previous bookmark (wrapping); the chevron opens the list (label, relative time, ×; Esc / outside click close). Hidden when the label no longer matches; persisted per session in `<app data>/agent-studio.bookmarks.json` (the Electron store's JSON value), pruned with the session. Fixture + probe + screenshot. |
| MODEL-001 Mode picker | ✅ | ⚡ chip with the mode name; "Permission mode" heading, descriptions, ✓; optimistic label, engine confirms. |
| MODEL-002 Model picker + More models | ✅ | Pinned ids under "More models" (open on hover or click; starts open if current); label changes when `acp_model` arrives; the "Switched to …" notice row. Contract + probe + `m5-pickers.png`. |
| MODEL-003 Model pill | ✅ | Fixture (model id without a list → "Opus 4.6"-style read-only pill). Not reachable with the fake adapter. |
| MODEL-004 Effort picker | ✅ | Gauge chip; hidden when `effortState` is null (legacy fake model) and back after switching. |
| MODEL-005 Placeholders | ✅ | Dimmed pulsing "Mode" / "Model" until anything is reported; menus close on an outside click (UI-003). |
| WIN-005 Session pill | ◐ | Above the thread (the frameless title bar is Phase 0): lane dot, host › project › title, status ("idle · 7m", "running", "needs you", "restarting…"…), chevron, tooltip, right-click → session menu, inline rename. Not yet: avatar/character, controller badge, unread mail icon, capture badges (Phase 2); click → session switcher (NAV-013, Phase 2). |
| WIN-006 Session actions | ◐ | "…" opens the same menu under the button. Links, tag, pin, roster and maximize buttons are Phase 2/4 features. |
| WIN-013 External links | ✅ | Clicks open the system browser (M1); nothing navigates the app window (no webview). |
| WIN-014 Link context menu | ✅ | As CHAT-010; right-click elsewhere in the thread shows nothing (falls through, as in Electron). Drawn by the app (`ui::menu`), not a native menu. |
| UI-001 Error banner | ✅ | Red strip with × (one at a time; a new error replaces it), under the connection banner. |
| UI-002 Toasts | ✅ | Bottom-right stack, info / warn / danger, 12 s auto-dismiss, ×, "Details" → modal with monospace text. First Phase 1 user: "Couldn't generate a title" (SESS-008); the rest are Phase 2+ areas. Probe. |
| UI-003 Context menu | ✅ | `ui::menu`: actions (✓, icon, description), disabled rows, headings, separators, submenus (› arrow, hover/click, flip left near the right edge), kept inside the window; closes on outside mouse-down / right-click, Escape, or choosing. |
| UI-004 Prompt dialog | ✅ (no caller yet) | Title, focused input with the name before the extension preselected (`stem_len`), Cancel / submit (disabled while empty), Enter submits trimmed, Escape / outside click cancels. Probe-driven; first real caller is Save As (Phase 4). |
| UI-005 Confirm / error dialogs | ✅ | Confirm (message, detail, red danger button, Enter confirms, Escape / outside click cancels) used by Delete Session; "Operation failed" error dialog (probe; Phase 4 callers). |
| SESS-001 New Session picker | ✅ (local) | "+ New" → targets step: open folders (none until Phase 4), the host's projects (`listProjects`), live-session folders, "Browse folder…" (Local); host badges; fuzzy filter. Creates the session and opens it. Remote hosts and the board's per-host scope come with Phases 2/3 (logic already in the fixture). |
| SESS-002 Browse folder | ◐ | Local: native folder dialog (`prompt_for_paths`) → session in that folder; Cancel creates nothing. Remote folder picker: Phase 3. |
| SESS-004 Open a session's chat | ✅ | Click in the sessions list (M1); the board, roster, notifications are Phase 2. |
| SESS-007 Rename inline | ✅ | Enter / blur commit the trimmed value, Escape cancels, empty/unchanged does nothing; the engine locks the title. Contract + probe. |
| SESS-008 Regenerate title | ✅ | Pill/list show "generating title…", item disabled meanwhile; a warn toast when the engine returns no title (Electron is silent — see Differences). |
| SESS-009 Restart | ✅ | "restarting…", `restart`, then re-subscribe + snapshot; history intact, nothing doubled. |
| SESS-011 Delete | ✅ | Confirm dialog with Electron's texts, `kill`, the chat closes when the session leaves the pushed list. |
| SESS-012 Live list | ◐ | Local host: seeded by `list`, follows pushes, re-listed after a reconnect. Multi-host union: Phase 3. |
| BROW-003 External browser | ◐ | `host::opener`: http(s) only ("Refusing to open non-http URL"), Linux default browser via `xdg-settings` → binary → `--new-window`, else the OS handler (macOS always). The browser list/picker UI belongs to the links popover (Phase 2). |

## Crates

**No new third-party crate.** Icons: 9 more Lucide SVGs copied from
gpui-kit-assets (ISC; zap, bookmark, bookmark-plus, bookmark-check, plus,
ellipsis, unplug, arrow-down, folder). New modules only: `studio_core::{models,
bookmarks, new_session, fuzzy, session, overlay}`, `engine_client::hub`,
`host::opener`, `ui::menu`, app `chrome.rs`, `palette.rs`,
`thread_view/bookmarks.rs`, `probe/m5.rs`.

Binary: release `agent-studio-gpui` **29,996,160 → 30,944,336 bytes (+948 KB, +3.2 %)** (M4 binary from the same toolchain), from the new code and icons only.

## Differences from the Electron app

The user accepted the overlay (both points), the regenerate-title toast and the
app-drawn menus as intended on 2026-12-27 (PLAN.md §5, D9).

- The overlay's 12 s cap counts from when it appeared (FEATURES.md wording);
  Electron restarts it with every item-count change, so there it never fires.
- The overlay also covers a `/resume` replay (requested for M5); Electron shows
  none there.
- "Regenerate title" that yields nothing shows a warn toast; Electron is silent.
- The session menu has only the Phase 1 items (Rename, Regenerate title,
  Restart session, Delete Session); Pin / unread / Tag / Character / Agent
  items / Controller come with Phase 2.
- Menus are drawn by the app, including the link menu (Electron: native).
- The pill lives in a bar above the thread until the frameless title bar
  (Phase 0); clicking it does nothing yet (switcher: Phase 2).
- A reconnect re-runs `connect-info`, which may start a daemon. With the real
  engine that is the same as Electron's local reconnect (`getEngine`), but see
  phase1-summary.md on sharing the installed engine safely.

## Follow-ups

- Hover-open of "More models" was only checked by state; check by hand.
- WIN-005/006 remaining parts and SESS-006's other items with Phase 2.
- `SESS-013` prune covers bookmarks only (drafts already); the rest with the
  Phase 2 prefs stores.
