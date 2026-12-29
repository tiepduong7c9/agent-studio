# P2-M1 — ACCEPTANCE.md results (roster, needs-you, running strip, avatars)

Checked on 2026-12-28, macOS arm64, `--sandbox --demo` (fake Claude adapter,
throwaway daemon) with the new **team seed**: agent "Mia" (front chat waiting
for a permission, a running task "Mia · Port the roster #42", a finished task
"Mia · Release notes"), agent "Bo Builder" with its front chat closed (not
running), a plain running session "watch CI – tiếng Việt", plus the Phase 1
demo and the real-shape seed. Plan: [PLAN.md §3, Phase 2 milestones](../../docs/rewrite/PLAN.md).

Three layers, as in Phase 1:

1. **Logic** (`studio_core`, no GPUI) against shared fixtures generated from the
   TypeScript:
   - `attention.rs` ← `needs-you.json` (19 cases; port of `needs-you.ts`),
   - `roster.rs` ← `roster-groups.json` (3; `roster-groups.ts`) and the new
     **`roster.json`** (31: `useActiveSessions`, `statusOf`, the roster's
     sections and rows, `reasonOf`, the strip's lanes / cards / tone /
     visibility, the Recent cards by width, the roster toggle, `clampRosterWidth`,
     `characterTitle` — the inline TSX logic transcribed in `tests/unit/roster.mjs`),
   - `recent.rs` ← `recent-sessions.json` (4),
   - `characters.rs` ← `display-title.json` (11) and the new **`characters.json`**
     (6: `toAnimal` incl. the FNV-1a mapping of old 3D looks, `characterLabel`,
     the store's own v1/v2 → v3 migration, `adoptAgentSessions` — the real
     modules: a test-only load hook stubs Vite's `import.meta.glob`),
   - `session.rs` ← the rest of `session-format.json` (all 15 cases now:
     `scheduleLabel`, `scheduleShort`),
   - `view_prefs.rs` (Electron's `agent-studio.view-prefs` v2 shape, other keys
     kept), `motion.rs` (the CSS keyframes sampled in time) — unit tests.
2. **Engine contract** (`engine_client/tests/agents_contract.rs`, real daemon):
   `createAgent`, `listAgents` (front chat, open tasks, home), `openAgent` on a
   running agent / an unknown id / after its front chat was closed (a new one),
   task sessions carrying `agentId` + `agentTask`.
3. **Window probe** `AGENT_STUDIO_PROBE=roster` (43 checks, real clicks at the
   painted bounds of rows, cards, the toggle and the sash):

```bash
cargo build -p agent-studio-gpui --features screenshot
AGENT_STUDIO_PROBE=roster ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe
```

![Roster, strip and pill with Mia's front chat open](p2-m1-roster.png)

![Roster hidden: the toggle's badge counts the 2 other sessions that need you](p2-m1-hidden.png)

## Per ID

Legend: ✅ passes its ACCEPTANCE.md test · ◐ partial (what's missing, which milestone).

| ID | Result | How checked / notes |
|---|---|---|
| ROSTER-001 Roster show/hide and width | ✅ | Right-hand "Sessions" panel; the toggle hides/shows it, visibility and width persist (`agent-studio.view-prefs.json`, Electron shape). Probe: real click on the toggle, file contents; sash drag below. |
| ROSTER-003 Needs you section | ✅ | Every session needing you (snoozed skipped), in session-list order (the app no longer re-sorts the engine's list), with a count; "Nothing waiting on you." when empty; current row highlighted. Fixture + probe (order). |
| ROSTER-004 Scheduled section | ✅ (logic) | "Looping · next in 5m" etc. and the tooltip lines. Fixture only: the fake adapter can't arm a loop/cron, so no live scheduled session in the probe. |
| ROSTER-005 Team grouped by character | ◐ | Groups, order, count (probe: count = rows + not-running agents). The "+" (New agent) comes with the dialog in **P2-M2**. |
| ROSTER-006 Tasks nested under their agent | ✅ | 24 px avatars, agent-name prefix stripped, stand-in header "Mia · ↑ Needs you · listed above" (click opens the front chat), "Tasks" label. Fixture + probe. |
| ROSTER-007 Not-running agent row | ◐ | "Not running · click to start"; click starts its front chat (AGENT-006, probe: real click). Right-click menu (Agent settings / Export / Copy / Delete) comes with **P2-M2 / P2-M8**. |
| ROSTER-008 Recent section | ✅ | Up to 12 not shown above, newest activity first, still avatar, "Idle · 5m" / "Suspended · 2h" / "Done · not viewed". Fixture + probe. |
| ROSTER-009 Row status, dot, avatar motion | ✅ | Status texts, lane dots (running pulses), alert / done hop / idle breathe / busy bob, 36 / 24 px. Fixture (status) + probe (motion over time, reduced motion). |
| ROSTER-010 Row naming and tooltip | ✅ | Character name + title as sub-line (else the title), `#123` in the mono face, tooltip "<character> — <name>\n<host> › <project>" + schedule lines. Fixture. |
| ROSTER-011 Needs-you rules | ✅ | Waiting (unless snoozed), done until viewed, exited until viewed; tasks only while waiting. Fixture `needs-you.json` + probe (finished task is a quiet marker). |
| ROSTER-012 Viewing marks seen | ✅ | Seen = chat on screen + window focused (GPUI window activation); a turn finishing while unfocused gets Done, focus clears it. Probe. |
| ROSTER-013 Recently-viewed ranking | ✅ | `lastViewed` stamped on and off screen (30 kept); Recent cards from it. Fixture + probe. |
| WIN-007 Roster toggle with badge | ✅ | Panel-right button, highlighted while visible; hidden → badge with the *other* sessions needing you, tooltip "Show the sessions roster — N need(s) you". Fixture + probe + `p2-m1-hidden.png`. |
| WIN-010 Running strip lanes | ✅ | "Needs you N" (main chats only), "Running N", grey "Recent" (≤ 3, excluding the screen and the strip, filled by activity); amber / blue / quiet tone; not shown when empty. Board-mode rules are in the logic (board is P2-M4). Fixture + probe. |
| WIN-011 Strip cards | ◐ | Dot (running pulses), avatar (moving; Recent still and greyed), name + muted subtitle / reason, `Task · title`, tooltip; click opens (probe: real click); right-click → session menu with inline rename on the card. Controller badge: **P2-M3** (SESS-010). |
| WIN-012 Strip overflow | ✅ | Lanes scroll sideways (a vertical wheel scrolls them, GPUI's single-axis rule); Recent takes only the room left, measured at paint, and drops cards below 432 / 306 / 180 px. Fixture (thresholds) + probe (6 window widths: 3 → … → 0 cards, each equal to the rule for the measured room). |
| NAV-007 Resizable panels | ◐ | Roster sash: 4 px, highlight, resize cursor, default 220, clamped 160…⅓ window, persisted (probe: real drag +80 px, clamp at 366 px in a 1100 px window). The side-panel sash is **Phase 4**. |
| NAV-018 Seen tracking | ✅ | As ROSTER-012 (no board yet, so "board closed" always holds). |
| PREF-003 Last-viewed list | ✅ | As ROSTER-013; persisted in `agent-studio.view-prefs.json`. |
| AGENT-006 Open an agent's front chat | ✅ | `openAgent` → its chat opens (no workspace); errors in the banner; a saved character is assigned to it (interim faces are matched by agent id instead). Contract test + probe. |
| CHAR-001 Character avatar | ✅ | 54 faces embedded (`ui/assets/animals`, same PNGs and credit as Electron) on a white disc with a hairline; tooltip `<Name> · <role>` / "No character assigned". |
| CHAR-002 Avatar motion | ✅ (difference) | Breathe 3.2 s, bob 0.9 s, wiggle 1.6 s, hop once 0.7 s; still under the OS reduce-motion setting (`host::motion`). GPUI can't rotate an image, so the wiggle is the sideways shift the face's top would make (see Differences). |
| CHAR-005 Generic character | ✅ | Owl, no name, "Generic"; interim faces never pick the owl. |
| CHAR-006 Name and shortened titles | ✅ | `display-title.json`; pill shows "Mia · <title>", rows the stripped title. |
| CHAR-007 Persistence and migration | ◐ | Store in the Electron v3 shape with its migrations (fixture), unknown fields kept. **Importing Electron's characters is P2-M2** (decision D10); until then agents get interim faces (below). |
| SESS-013 Prune state of gone sessions | ◐ | Attention, last viewed, character assignments, drafts, bookmarks pruned when the live engine list drops a session (probe). Pins / captures prune with their milestones (P2-M4 / P2-M7); tags are dropped from the rewrite (D21, 2026-12-29). |

Phase 1 partials touched: **WIN-005** — the pill now has the avatar, the
character name and a needs-you-aware status/dot (done / seen exited); controller,
unread and capture badges and click → switcher stay with P2-M3 / M4 / M7.
**CHAT-018** (timeline rail) was planned here and is **not done** — moved to P2-M3.

## Differences from Electron (need a yes/no)

1. **Interim agent faces (D10).** The Rust app can't read Electron's characters
   yet, so each agent the engine lists gets a character for the session only —
   named after the agent, face from its id — and its sessions nest under it.
   Your real agents will show different faces than in Electron until the import
   (P2-M2). Plain sessions you gave a character in Electron show without one.
2. **"+ New" in the roster header.** Electron starts sessions from the palette
   and the board (P2-M4); until then the roster header keeps Phase 1's "+ New".
   The "Open the board" row (ROSTER-002) is left out until the board exists.
3. **Wiggle = sideways shake** (no image rotation in GPUI).
4. **Animation cost.** GPUI redraws the whole window, so moving avatars are
   drawn at 15 fps: **~8 % CPU of one core while any session runs or needs
   you** (release, 1100 × 820, three animated rows), 0 % when nothing moves or
   with reduce motion on. Options: accept; or pause the motion while the window
   is in the background; or cache the thread view so a tick redraws only the
   roster (larger change, risk to the list's scrolling).

## Numbers

| | |
|---|---|
| release binary | 33.24 MB (M5: 30.94 MB; +2.3 MB: the 54 faces 1.4 MB + roster code; no new crate) |
| load probe (release, 500-round resume) | replay app 41 ms (budget 250), settled 193 ms after the last byte (budget 300); snapshot re-open app 27 ms (150), settled 196 ms (300) — all in budget |
| probes | composer 47, cards 32, media 15, m5 55, stress 19, load 23, **roster 43** — all pass |
