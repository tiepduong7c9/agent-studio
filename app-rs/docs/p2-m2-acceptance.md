# P2-M2 — ACCEPTANCE.md results (agents, characters, session menu, Electron data import)

Checked on 2026-12-28, macOS arm64, `--sandbox --demo` (fake Claude adapter,
throwaway daemon) with P2-M1's team seed (agent "Mia" waiting with two tasks,
agent "Bo Builder" not running, a plain running session) plus a sandbox
`electron-userdata/electron-export.json` the demo writes once the agents exist
(Mia's Electron character with her own face, "Scout" on the plain session, a
pin and a tag). Plan: [PLAN.md §3, P2-M2](../../docs/rewrite/PLAN.md); data
format: [ELECTRON-DATA.md](../../docs/rewrite/ELECTRON-DATA.md).

Layers, as before:

1. **Logic** (`studio_core`, no GPUI) against shared fixtures generated from the
   TypeScript (`npm run fixtures`):
   - `agents.rs` ← new **`agents.json`** (44 cases): the folders editor's add,
     the Save "changed" rule, the settings / delete texts, `trashOf`,
     `ipcError`, what New agent sends, the account select's options and status
     line, the Characters dialog's rows / "Assigned to N" / Duplicate name, the
     Character submenu, Electron's full session menu (the Rust app checks its
     subset against it), the gear menu and About — the inline TSX logic
     transcribed in `tests/unit/agents.mjs`;
   - `characters.rs` ← `characters.json` grew 4 **`storeOps`** cases (the real
     zustand store: new / edit / duplicate / delete / assign / Generic, and
     AGENT-001's linked character and AGENT-005's removal by agent id + host);
   - `electron_data.rs` ← new **`electron-export.json`** (4 cases, from
     `src/renderer/src/electron-export.ts`): every exported file parses; merge
     into an empty and a non-empty Rust app (Electron wins by character id,
     Rust-only characters and assignments kept, layout only on first import,
     later last-viewed time wins, a second import changes nothing); Chromium
     key / value decoding (Latin-1, UTF-16LE, META entries) unit-tested.
2. **Host** (`host::electron_data`): the LevelDB of a **throwaway Electron
   profile** (`crates/host/tests/fixtures/make-electron-profile.cjs`, under
   `/tmp`, never a real profile) reads back exactly the export fixture's values
   and leaves the folder byte-for-byte unchanged (no `LOCK` created); the export
   wins, a broken export falls back, no source → none; a database with
   snappy-compressed tables (long-lived profile) reads correctly.
3. **Engine contract** (`engine_client/tests/agents_contract.rs`,
   `agent_dialog_calls`, real daemon): `listAccounts` / `createAccount`,
   `createAgent` with folders + gh + account and its errors (no name, too broad),
   **PERM-006** (agent session → `auto`, plain session stays `default`),
   `updateAgent` (saved, `restart` lists the idle front chat; not a folder,
   unknown account, unknown agent), `deleteAgent` (sessions gone, home in
   `agents/.trash`, = `trash_of`; unknown → false).
4. **Window probe** `AGENT_STUDIO_PROBE=agents` (68 checks; real clicks on the
   gear, the Team "+", and a right-click on Bo's row — the roster is scrolled
   with the wheel to reach it):

```bash
cargo build -p agent-studio-gpui --features screenshot
AGENT_STUDIO_PROBE=agents ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe
```

![New agent from the Team "+"](p2-m2-new-agent.png)

![Agent settings](p2-m2-settings.png)

![Delete agent](p2-m2-delete.png)

![Characters dialog, with where the data came from](p2-m2-characters.png)

![Session menu: Character ▸ with faces](p2-m2-char-menu.png)

![Gear menu](p2-m2-gear.png)

![About](p2-m2-about.png)

Screenshots: `AGENT_STUDIO_SCREENSHOT_P2M2=new-agent|settings|delete|characters|char-menu|gear|about AGENT_STUDIO_SCREENSHOT=<png> AGENT_STUDIO_SCREENSHOT_DELAY_MS=15000 ./target/debug/agent-studio-gpui --sandbox --demo`.

## Per ID

Legend: ✅ passes its ACCEPTANCE.md test · ◐ partial (what's missing, which milestone).

| ID | Result | How checked / notes |
|---|---|---|
| AGENT-001 Create an agent | ✅ (local) | Team "+" (real click) and gear → New Agent…; empty name → disabled; typed name; Shuffle (never the owl); Enter → "Creating…" → the front chat opens with its face, its character (name, role, face) is linked to the agent and assigned; inline errors. Fixture + contract + probe. "Lives on" shows only *This computer* until SSH (Phase 3). |
| AGENT-002 Allowed folders editor | ✅ (local) | Native picker "Allow"; trailing slashes dropped, no duplicates, × removes. Remote typed paths come with Phase 3 (the logic is ported and fixture-tested). |
| AGENT-003 Allow GitHub CLI | ✅ | Checkbox in New agent and settings; saved and read back (contract + probe). |
| AGENT-004 Agent settings dialog | ✅ | From the session menu and a not-running agent's row; "<name>: settings", "Lives on local · home …", Save only when changed + the restart note, Save restarts the returned idle sessions, permission-files note, danger zone; unknown agent → "This agent was not found. Is its host connected?". |
| AGENT-005 Delete an agent | ✅ | Confirmation with open tasks, `.trash` path, branches kept; confirm → sessions vanish, the open chat closes, its character(s) leave the team, settings closes; gone from its host → "It no longer exists on local. Remove it from the Team list?" / "Remove from team". |
| PERM-006 Agent sessions in Auto | ✅ | Engine behaviour: contract test (agent → `auto`, plain → `default`) and probe (the new agent's chat is in Auto; the mode picker shows "Auto"). The "model without auto → default" branch can't be driven with the fake adapter (it always offers auto). |
| CHAR-003 Assign a character | ✅ | Character ▸ lists saved characters with faces (✓ on the current one), Generic, New character… (random face, assigned, opens the dialog on it), Manage characters…; persisted per session. |
| CHAR-004 Characters dialog | ✅ | Generic + "Your characters" with counts; big idle face; Name (24) / Role (32) apply as typed; face picker (54); Randomize (never the owl); Duplicate → "<name> 2" selected; Delete → its sessions show the owl; "Assigned to N session(s)." / "Not assigned yet…"; also says where imported data came from. |
| CHAR-007 Persistence and migration | ✅ | The P2-M1 store + **the Electron import**: characters (through the v1/v2 → v3 migration), assignments, from `electron-export.json` or the LevelDB; re-import when the source changes (probe: a changed role is picked up, an unchanged source isn't re-imported); interim faces only for agents still without a character. |
| SESS-006 Session context menu (part) | ◐ | Character ▸, Agent settings… (agent sessions), Delete agent… (front chat only), Rename, Regenerate, Restart, Delete Session — checked per kind (front chat, task, plain) against Electron's list minus the later items. Pin / Mark as unread (P2-M4), controller (P2-M3) still to come; Tag ▸ is dropped (D21, 2026-12-29). |
| ACCT-001 Claude account picker | ✅ (list) | "Your own Claude login", accounts with email / "— not signed in", "(missing account)", "Add account…"; status line "Signed in as …" / "Not signed in: the agent can't work until it is." with Sign in / Sign in again. **Add account and Sign in** are ACCT-002 / ACCT-003 (P2-M5, the terminal pane D11): the item and button say so. |
| NAV-004 Manage (gear) menu | ◐ | Gear in the title bar (the activity bar comes with P2-M4), menu below it: New Agent…, —, Skills, Tags, Characters, Ticket Patterns, Remote Hosts, —, About. Skills (Phase 4), Tags / Ticket Patterns (P2-M7; since D21, 2026-12-29, "Tags" is removed and Ticket Patterns works), Remote Hosts (Phase 3) are shown disabled with when. Rust addition: "Re-import from Agent Studio (Electron)". |
| UI-006 About dialog | ✅ (difference) | "Agent Studio", "Version 0.1.0 (Rust app)", the description, the Vecteezy credit, OK; plus where imported data came from. The version is the Rust app's own (Electron's is 0.6.6). |
| ROSTER-005 Team "+" | ✅ | The "+" on the Team header opens New agent (real click). Rest of ROSTER-005 since P2-M1. |
| PREF-005 (import half, §2.4) | ✅ | Pins, unread, tag per session, tags (ignored since D21, 2026-12-29), captures, theme, recent commands, bookmarks imported into `agent-studio-rs` (used from their milestones); restart keeps them (files). |
| MEDIA-003 (Phase 1 partial) | ✅ | Real agent from the dialog with an allowed folder outside the project (a non-ASCII path); its chat gets the folder as an image root; a reply `![chart](<…/chart.png>)` decodes. "Open file" in the lightbox stays Phase 4. |

Also **ROSTER-007** (part): a not-running agent's right-click menu has Agent
settings… and Delete agent… (Export / Copy to host: P2-M8).

## Electron export / Rust import

- Electron commit: `9ac1c9c` ("Electron: export the persisted view state …"),
  `src/` only, cherry-pickable for a separate Electron PR. Typecheck and
  `electron-vite build` pass; **not run in a live Electron app** (its pure part
  is fixture-tested; the IPC is a 6-line atomic write).
- Format v1 and import rules: [ELECTRON-DATA.md](../../docs/rewrite/ELECTRON-DATA.md).
- The Rust app reads it at startup, re-checks the source every 30 s (size +
  mtime; values fingerprinted, so nothing happens unless a value changed), and on
  the gear menu's re-import. In `--sandbox` the Electron folder is
  `<sandbox>/electron-userdata`; nothing in this task read the user's real
  profile.

## D12: avatar motion paused in the background

Avatars (and the running dot's pulse, and the dialogs' idle faces) move only
while the window is focused; GPUI has no occlusion signal, and a hidden,
minimized or covered window is not the active one. Unfocused → still faces and
**no animation timer at all** (the probe: 0–1 ticks in 3 s; focused: ~15/s;
focus again resumes).

CPU of one core, release, the `agents` probe on the demo seed (3 animated rows
and running dots), 3 s per state, measured from the process's own CPU time:

| State | CPU | Animation ticks |
|---|---|---|
| Focused, avatars moving | **8.7 %** (P2-M1 measured ~8 %) | ~15 / s |
| Background, P2-M1 behaviour (`AGENT_STUDIO_ANIMATE_UNFOCUSED=1`) | 1.0 % in the probe window* | ~15 / s |
| **Background now (D12)** | **0.3 %** | 0 |

\* The probe's window is itself in the background, where macOS doesn't drive
its frames, so P2-M1's background cost shows only as the timer's wakeups here.
For a background window that is still visible (another app in front, the
common case), each of those 15 ticks / s redraws the whole window, i.e. the
~8–9 % of the focused row; with D12 there is no timer at all. Debug-build
numbers are in the probe log only (not representative).

## Differences from Electron (need a yes/no)

1. **Gear in the title bar** (right, next to the roster toggle) until the
   activity bar (P2-M4); the menu opens below it instead of beside it.
2. **Gear menu items of later milestones are shown disabled** with when they
   come; plus the Rust-only "Re-import from Agent Studio (Electron)".
3. **About shows the Rust app's version** ("Version 0.1.0 (Rust app)") and
   where the imported data came from.
4. **Import rules** (ELECTRON-DATA.md): a merge, not a copy — characters made
   in the Rust app survive; a character deleted in Electron after an import
   stays in the Rust app.
5. **Sign-in / Add account** visible but not working until P2-M5.

## Crates

| Crate | Version | Licence | Why | Size |
|---|---|---|---|---|
| `rusty-leveldb` | 4.0.2 | MIT | read Chromium's LevelDB (fallback) | +1.24 MB binary for the whole milestone (crate + dialogs) |
| ↳ `snap` | 1.x | BSD-3-Clause | snappy blocks | (in the above) |
| ↳ `crc32c`, `integer-encoding`, `bytes`, `rand` 0.8, `fs2`, `errno` | — | MIT / Apache-2.0 | its dependencies | (in the above) |

No GPL code. `studio_core` stays serde-only; `host` now depends on
`studio_core` (no highlighting) and `rusty-leveldb`.

## Numbers

| | |
|---|---|
| release binary | 34.48 MB (P2-M1: 33.24 MB; +1.24 MB incl. rusty-leveldb and the dialogs) |
| load probe (release, 500-round resume) | replay app 41–43 ms (budget 250), settled 151–200 ms after the last byte (300), UI behind ≤ 24 ms (250); snapshot re-open app 28 ms (150), settled 192 ms (300) — in budget (one earlier run right after a build had two wall-clock misses with app time 50 ms; two reruns clean) |
| probes | composer 47, cards 32, media 15, m5 55, stress 19, load 23, roster 43, **agents 68** — all pass |
| tests | `cargo test --workspace`, clippy -D warnings with and without `screenshot`, `cargo fmt --check`, `npm test` (unit 561 + engine), `tsc -p tsconfig.web.json`, `electron-vite build` |
