# P2-M4 — ACCEPTANCE.md results (board, pins, unread, palette, switcher, activity bar, frameless title bar)

Checked on 2026-12-28, macOS arm64, `--sandbox --demo` (fake Claude adapter,
throwaway daemon; the real-shape seed adds 24 sessions with long non-ASCII
names). Plan: [PLAN.md §3, P2-M4](../../docs/rewrite/PLAN.md). No engine
change, no new crate (seven Lucide icons added to the embedded set).

Layers, as before:

1. **Logic** (`studio_core`, no GPUI, no IO) against shared fixtures generated
   from the TypeScript (`npm run fixtures`):
   - `board.rs` ← new **`board.json`** (19 cases): the inline logic of
     `SessionsBoard.tsx` transcribed in `tests/unit/board.mjs` — host columns
     (this machine first, remote hosts by label, connected / reconnecting /
     offline, summary "1 running · 1 needs you · 5 idle", empty texts, the
     host menu, the footer), card ordering (lane, snoozed below asking, newest
     first), card texts (title without the agent prefix, chip, unread / pin /
     controller / alarm, status line or "idle · 5m", Review / Later), the
     filters with their live counts, search (name, cwd, host, captured PR /
     ticket, tag name; offline pins by cached name / cwd / host), the pinned
     strip (pins in urgency order, offline pins of known hosts, the total),
     idle collapse (`CARD_CAP` 5, `MIN_IDLE` 3), how many pin tiles fit, the
     capture badge "fit" rule, the activity bar board button's tooltip, the
     pinned-metadata cache — and `view-prefs-store.ts` itself (togglePin drops
     the cache, toggleUnread, rememberPinned, pruneSessions) driven directly.
   - `navigation.rs` ← new **`navigation.json`** (22 cases): `CommandPalette.tsx`
     (commands with / without sessions, ranking — label hits over detail /
     badge hits, shorter label on ties, which rows keep it open, Escape /
     Backspace per step, placeholder and crumb with a host scope) and
     `SessionSwitcher.tsx` (most recently active first; exact capture, then
     partial capture, then fuzzy title, then project / host; status texts),
     with Vietnamese, emoji and "/" titles. `new_session::rank_targets` now
     uses the same ranking function.
   - `view_prefs.rs`: pins, pin metadata and unread flags in the Electron JSON
     shape; the app's prune keeps pins cached on a remote host (unit test).
   - `electron_data.rs`: the import unions pins, pin metadata and unread.
2. **Engine contract**: none needed — P2-M4 uses no new engine call (pins,
   unread, snooze, filters are app state; New session is SESS-001's
   `listProjects` / `create`, already covered).
3. **Window probe** `AGENT_STUDIO_PROBE=board` (73 checks; real clicks on the
   activity bar, the gear, the pill, filters, "Show N more idle" / "Show
   less", Later / Review, the title-bar Pin, the roster's "Open the board",
   "+N more" / "Show all pinned" / "Show less", right-clicks on pin tiles and
   an offline pin, "+ New", the column's "+ New session on local"; real keys:
   Mod+Space / Mod+Shift+P / Mod+E with the caret in the composer, Mod+Alt+E,
   Escape, Backspace, Enter, typed queries in Vietnamese):

```bash
cargo build -p agent-studio-gpui --features screenshot
AGENT_STUDIO_PROBE=board ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe
AGENT_STUDIO_PROBE_SHOTS=/tmp/shots AGENT_STUDIO_PROBE=board ./target/debug/agent-studio-gpui --sandbox --demo   # + screenshots
```

![The board: frameless title bar with search, filters and "+ New"; the activity bar with the board badge; pinned strip; the local column](p2-m4-board.png)

![Pins: "+N more", an offline host's column, a waiting card with Review / Later](p2-m4-pins.png)

![Search by a captured PR: the card's badges fit, then "+5"](p2-m4-search-badges.png)

![The command palette from Mod+Shift+P](p2-m4-palette.png)

![The session switcher with a Vietnamese query](p2-m4-switcher.png)

## Per ID

Legend: ✅ passes its ACCEPTANCE.md test · ◐ partial (what's missing, which milestone).

| ID | Result | How checked / notes |
|---|---|---|
| BOARD-001 Open and close the board | ✅ | Mod+Space (from the composer: nothing typed), the activity bar button, the roster's "Open the board", the palette's "Open Sessions Board". Escape clears the search, then closes. A card click, Review, the switcher or "Open task" close it. The roster hides; the chat keeps its state underneath. Probe. |
| BOARD-002 Host columns | ◐ | "local" column with the summary, count and connection dot; remote columns appear for hosts this app knows — until SSH (Phase 3) only the hosts of pins cached on one, shown offline ("offline", "Reconnect host"). Fixture covers connected / reconnecting / offline. |
| BOARD-003 Card ordering | ✅ | Fixture + probe (lane order on the live board). |
| BOARD-004 Idle cards collapse | ✅ | max(3, 5 − active); "Show N more idle" / "Show less" (real clicks); all shown while searching. Fixture + probe. |
| BOARD-005 Card content | ◐ | Avatar, mail / pin icons, title (agent prefix stripped, `#123` mono, full name tooltip), controller badge, alarm with the schedule tooltip, character chip, PR / ticket badges "as many as fit, then +N" (text measured with the window's text system; data from the imported capture store — capturing itself is P2-M7), project with the cwd tooltip, status / "idle · 5m", done time, asking style, current highlight; relative times age every 30 s. The worktree chip came with P2-M7 (GIT-011); the tag icon is dropped (D21, 2026-12-29). |
| BOARD-006 Card status texts | ✅ | Fixture (every state, "restarting…" / "generating title…" while busy) + probe ("Waiting — snoozed" after Later). |
| BOARD-007 Review / Later | ✅ | Later drops it from Needs me and every needs-you count until it stops waiting; Review opens it (real clicks). |
| BOARD-008 Board filters | ✅ | All / Active only / Needs me with live counts (real clicks); kept while the app runs; empty texts. |
| BOARD-009 Board search | ✅ | Title bar search (focused on open, clear ×): name, cwd, host, captured PR / ticket, tag name (imported tags — no longer since D21, 2026-12-29: tags are dropped); offline pins by cached fields. Probe: Vietnamese fragment, a PR number, the "Bug" tag (now: not matched), no matches. |
| BOARD-010 Column host actions | ◐ | "+ New session on local" and the "…" menu's "New session here" open the palette scoped to the host (real click). Disconnect / Reconnect / Forget host and "Connect host…" show disabled ("SSH hosts: Phase 3"). |
| BOARD-011 Pinned strip | ✅ | "Pinned N", 212 px tiles in urgency order with avatar, name / role, title, dot, controller badge, host, one-word status, time; "+N more" from the measured row width; "Show all pinned" / "Show less"; "No pinned sessions match"; tiles have the session menu (difference 1). |
| BOARD-012 Pin / unpin | ◐ | Session menu, title-bar Pin (filled icon, Pin / Unpin tooltip), saved with its metadata; a pin cached on an unreachable host shows as a dimmed "Offline" tile, right-click → Unpin. Clicking it says reconnecting comes with Phase 3 (difference 4). |
| BOARD-013 Mark as unread / read | ✅ | Session menu; mail icon on the card and the pill; viewing keeps it; saved. |
| ROSTER-002 "Open the board" | ✅ | First roster row (real click). D13's "+ New" stays in the header. |
| WIN-001 Main window | ✅ | Frameless (the app draws the bar), 1400×900 within the screen, at least 800×500, not remembered. |
| WIN-002 Window controls | ◐ | macOS: the system traffic lights inside the app's bar (difference 2). Linux keeps the system frame and its buttons until client-side resize edges exist (difference 2). |
| WIN-003 Drag region | ✅ (by hand) | A drag layer under the bar's content (`WindowControlArea::Drag`), double-click → the system's zoom (macOS `titlebar_double_click`, Linux `zoom_window`); buttons, the pill and the search take their own clicks (probe: real clicks on the pill, Pin, filters, search). Moving the window with the mouse can't be scripted — check by hand once. |
| WIN-004 Workspace mode | ◐ | "Agent Studio" with no session; workspace names come with workspaces (Phase 4). |
| WIN-005 Session pill | ◐ | Phase 1 partials done: mail icon when unread, click → switcher (real click). PR / ticket capture badges in the pill came with P2-M7. |
| WIN-006 Session actions | ◐ | Pin button ✅; the links button came with P2-M7, the tag button is dropped (D21); Maximize Phase 4. |
| WIN-008 Board title bar | ✅ | "Agent Studio › Sessions", search, filters, primary "+ New" → New Session targets. (No side-panel toggle until Phase 4.) |
| NAV-002 Activity bar | ◐ | Board button with the needs-you badge and tooltip, a theme button (placeholder until P2-M6), the gear. Explorer / Source Control / Skills / MCP come with their panels (Phase 4). |
| NAV-009 Board toggle | ✅ | Mod+Space twice opens / closes; picking a session in the switcher closes the board. |
| NAV-011 Command palette | ✅ | Mod+Shift+P toggles; "Type a command"; New Session / Go to Session (only with sessions) / Open Sessions Board; fuzzy filter, label hits highlighted; "No matches". |
| NAV-012 New Session targets | ◐ | Crumb "New Session [on host]", host scope from a board column, Escape / Backspace back to the commands (scope dropped). Open folders (Phase 4) and remote hosts' rows / remote folder picker (Phase 3) as in M5. |
| NAV-013 Session switcher | ✅ | Mod+E toggles; most recently active first; captures, title, project / host ranking; badges for matching captures; avatar, character chip, highlighted title, project, host; "No open sessions" / "No matching sessions"; Enter opens. |
| NAV-014 Global shortcuts | ◐ | Mod+Shift+P, Mod+E, Mod+Space win over a focused text field (bound in its "Input" context too), not with Alt; Escape closes menus, pickers, dialogs, the board. Mod+P Quick Open, Mod+N, Mod+S belong to the editor (Phase 4). On macOS Cmd+Space is usually Spotlight's: Ctrl+Space works, as in Electron. |
| PREF-002 Pinned-session metadata | ✅ | Name / cwd / host cached for pinned live sessions; an unreachable host's pin still shows; unpinning drops it. |
| SESS-006 (part) Pin, Mark as unread | ✅ | First two items, labels follow the state. Tag ▸ is dropped (D21, 2026-12-29). |
| COMP-008 Sending clears "follow up" | ✅ | Probe (typed and sent from the composer). |
| SESS-001 (board host scope) | ✅ | The column's New session scopes the targets. |

## Differences from Electron (need a yes/no)

1. **Pin tiles of sessions without a character show the session title.**
   Electron's pin tile shows the title only next to a character name, so a
   plain session's tile has no name at all (an Electron bug; `board.json`
   records Electron's behaviour, the Rust view falls back to the title). Also
   "Rename" from a pin tile edits the title on the board card (Electron's pin
   tile has no title field, so nothing visible happens). *Recommend: accept.*
2. **Window controls.** macOS keeps its native traffic lights inside the
   app's bar (Electron draws its own minimize / maximize / close on every OS).
   Linux keeps the system frame for now: a frameless GPUI window on Linux
   needs client-side resize edges, which can't be tested here (the build
   compiles). *Recommend: accept; do Linux client-side decorations when the
   Linux build gets its first real run (PLAN's open Phase 1 exit check).*
3. **The import unions pins and unread** (Electron's join the Rust app's), the
   same rule as characters (D14): an unpin in Electron doesn't reach the Rust
   app, and a pin removed in the Rust app comes back while Electron still has
   it. *Recommend: accept.*
4. **Remote pins until SSH (Phase 3).** The prune keeps pins (and their
   unread / tag) cached on a remote host, because this app never lists those
   sessions yet; their hosts get an offline column and offline tiles, and a
   click says reconnecting comes with Phase 3. *Recommend: accept.*
5. **Highlighting in titles with emoji or "/".** The palette and switcher use
   `fuzzyMatch`, whose file-path rule matches a "/"-free query against the
   part after the last "/" first — "zür" in "café / naïve / Zürich" ranks and
   highlights there, in both apps (the Quick Open quirk noted earlier, kept
   for parity). Electron highlights by UTF-16 offsets, so a match after an
   emoji is drawn shifted; the Rust app highlights the right characters.
   *Recommend: accept (the Quick Open rule itself is revisited with NAV-010 in
   Phase 4).*
6. **Card badge "fit" uses the column's computed width** (columns are 200–320
   px from the window width), not a resize observer; the fit rule itself is
   Electron's (`board.json`). *Recommend: accept.*

## Numbers

| | |
|---|---|
| release binary | 35.40 MB (P2-M3: 34.76 MB; +0.64 MB, no new crate) · `Agent Studio GPUI.app` 35 MB |
| probes | composer 47, cards 32, media 15, m5 55, stress 19, roster 43, agents 68, tasks 28, **board 73**, load 23 (release, two runs: replay app 40 / 38 ms of 250, settled 154 / 120 ms after the last byte of 300, UI behind ≤ 19 ms of 250) — all pass. One m5 run missed MODEL-002's model-label check (a timing flake in a Phase 1 check; two re-runs 55/55); the board probe's Later click once landed between buttons while cards moved and is retried (logged as INFO). |
| tests | `cargo test --workspace`, clippy -D warnings with and without `screenshot`, `cargo fmt --check`, `npm test` (unit 672 + engine 59), `tsc -p tsconfig.web.json`, `electron-vite build` — all pass. Linux: not compiled here (no Linux target / system libraries on this Mac); the P2-M4 code has no `#[cfg]` platform blocks, only `cfg!()` expressions whose both branches compile on macOS. |
| window | 1400×900 at start (Phase 1: 1100×820), minimum 800×500 |
