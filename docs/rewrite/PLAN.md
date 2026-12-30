# Agent Studio — phased plan for the Rust + GPUI rewrite

Status: agreed 2026-12-26 (decisions D1–D9 in §5). Decision already taken: the desktop app is rewritten in
Rust with [GPUI](https://www.gpui.rs); the Node `engine/` stays.

Inputs: [FEATURES.md](FEATURES.md) (315 feature IDs, 287 to port, 28 dropped — 5 on 2026-12-25, 18 in D18, 5 in D21; AGENT-008…AGENT-010 added 2026-12-28),
[ENGINE-PROTOCOL.md](ENGINE-PROTOCOL.md), [ACCEPTANCE.md](ACCEPTANCE.md),
[fixtures/](fixtures/), and the spike in [`app-rs/`](../../app-rs/README.md) (verdict: GO —
12.5 MB binary, ~41 MB idle, engine contract tests pass from Rust).

Contents:
1. [Goals and principles](#1-goals-and-principles)
2. [Architecture of app-rs](#2-architecture-of-app-rs)
3. [Phases](#3-phases)
4. [Hard features — options and recommendation](#4-hard-features--options-and-recommendation)
5. [Risks and open decisions](#5-risks-and-open-decisions)
6. [Milestone 1 brief](#6-milestone-1-brief-ready-to-run)
7. [Feature → phase map](#7-feature--phase-map)

---

## 1. Goals and principles

| # | Principle | What it means in practice |
|---|---|---|
| G1 | **Electron keeps shipping** until the Rust app has parity for what the user does daily. | Both apps live in this repo. The Rust app is installed side by side ("Agent Studio (Rust)", own bundle id) until cut-over (§3, Phase 6). Bug fixes go to Electron as needed; new features go to Rust once Phase 2 is done. |
| G2 | **Engine unchanged**, or changed only additively. | The engine is the contract ([ENGINE-PROTOCOL.md](ENGINE-PROTOCOL.md)). Any engine change bumps `ENGINE_ID`, which gives a fresh daemon and re-provisions remotes, so: one engine change per release, never a breaking one, and the Electron and Rust builds of a release always ship the **same** engine build (§2.8). |
| G3 | **Every phase is checked against ACCEPTANCE.md IDs.** | A phase is done when every ID it owns passes its ACCEPTANCE.md test on macOS arm64 and Linux, and is ticked in that phase's PR. Feature IDs appear in Rust test names and PR titles (`CHAT-011: …`). |
| G4 | **Automated tests first for logic.** | All logic that does not draw pixels lives in GPUI-free crates and is covered by `cargo test`. The JSON fixtures in [fixtures/](fixtures/) stay the **single source of truth**: the TypeScript tests and the Rust tests read the same files; a behaviour change edits the fixture, and both sides must pass. |
| G5 | **No fork of Zed's GPL code** into this MIT repo (see §4.0). | Use Apache-2.0 GPUI, Apache/MIT crates (gpui-component, portable-pty, …) and our own code. |
| G6 | **Small, daily-usable slices.** | Each milestone produces a runnable app; the user can try it against the real daemon (with the engine-id guard from §2.8). |

Non-goals: Windows (Electron's Windows build keeps shipping as is; revisit after cut-over),
re-designing features (port behaviour as specified; improvements come after parity), and
porting the 5 dropped IDs.

---

## 2. Architecture of app-rs

### 2.1 Crate layout

```
app-rs/
  crates/
    engine_client/   (exists) wire codec, IPC client, typed API, attach/seq, thread builder,
                     sandbox daemon for tests. Gains: Hub (multi-host, reconnect/backoff),
                     Transport trait (Unix socket | SSH stream). No GPUI.
    core/            NEW. Pure app logic and models, no GPUI, no IO:
                     needs-you, roster groups, recent sessions, session format, display title,
                     resume command, login code, app messages, chat media rules, file refs,
                     preview links, media url, fuzzy, git parse, link extraction, diff lines,
                     markdown → block model (incremental), prefs stores + migrations,
                     theme resolution (VS Code colour defaults). 100 % fixture/unit tested.
    host/            (exists since M4: media reads) Side effects behind traits, no GPUI: Provider trait (fs, git CLI,
                     exec, pty) with Local and Ssh impls, settings/prefs persistence,
                     Electron data import, OS notifications/badge, opener (default browser,
                     reveal in file manager), keychain.
    ssh/             NEW (Phase 3). russh client: auth, SFTP, streamlocal forward,
                     provisioning (port of ssh-provision.ts). Runs its own tokio runtime.
    ui/              NEW. Reusable GPUI widgets: selectable rich text, markdown view,
                     multi-line editor, virtual list/tree, menus, popovers, dialogs, toasts,
                     avatar with motion, tabs, sash, icons, theme tokens.
    app/             (exists, becomes the shell) windows, layout, panels, routing, actions,
                     keymap, feature views (chat, roster, board, editors, …).
    webview/         NEW (Phase 5, optional). wry child-webview wrapper behind a feature flag.
```

Rules: `core` depends on nothing UI- or IO-related (serde only); `host` and
`engine_client` never depend on `gpui`; `ui` never talks to the engine. This keeps ~60–70 %
of the code testable with plain `cargo test` and no window.

Whether `ui` builds on [gpui-component](https://github.com/longbridge/gpui-component)
(Apache-2.0) or is fully own code is decided in Milestone 1 (§4.1, §5 D2).

### 2.2 State management

- **GPUI entities as stores.** One `Entity<HubState>` (hosts, connection state, the union
  session list), one `Entity<ThreadState>` per attached session, one `Entity<Prefs>`
  (view prefs, tags, characters, captures, bookmarks, recent commands, theme), one
  `Entity<Workspaces>` (open folders, tabs per session). Views hold handles and
  `cx.observe`/`cx.subscribe` to them.
- **Pure reducers inside.** Each entity wraps a `core` struct whose state changes go through
  pure functions (`ThreadModel::apply(event) -> Delta`, `NeedsYou::compute(...)`), so the
  same code is fixture-tested without GPUI. Entities only add `cx.notify()` and emit typed
  events.
- **Derived data is computed, not stored** (needs-you lanes, roster groups, links), exactly
  like the TS selectors; memoised per input version.

### 2.3 Event flow and threading

```
engine socket ──reader thread──▶ channel ──▶ foreground task (cx.spawn)
                                              │  ThreadModel::apply(ev) → Delta
                                              │  ListState::splice(delta range)
                                              ▼
                                         cx.notify() → views re-render changed rows only
UI action ──▶ background task (cx.background_spawn) ──▶ engine call ──▶ result ──▶ entity update
```

- Main thread: GPUI only. Never block it on IO.
- One reader thread per engine connection (as in the spike); calls run on GPUI's background
  executor. SSH runs on a dedicated tokio runtime thread (russh needs tokio); it exposes a
  blocking/channel `Transport` to `engine_client`, so the client code is the same for local
  and remote.
- PTY reads (terminal) and file watching (`notify`) each get a thread and post batched
  updates (≤ 60 Hz) to the foreground.
- **Incremental thread** (fixes the spike's whole-thread rebuild): the thread builder becomes
  an incremental reducer returning the changed item range; markdown is re-parsed only for the
  last (streaming) block; the list re-measures only spliced items. A property test asserts
  `fold(apply, events) == build_thread(events)` for every `build-thread.json` case.

### 2.4 Persistence of settings and view prefs — and migration from Electron

Where Electron keeps data today (`WIN-016`, `PREF-005`, `SSH-006`, `SKILL-001`):

| Data | Electron location |
|---|---|
| userData dir | macOS `~/Library/Application Support/agent-studio/`, Linux `~/.config/agent-studio/` (pinned to `agent-studio` even though the app name is "Agent Studio") |
| localStorage (`studio.colorTheme`, `agent-studio.view-prefs` v2, `agent-studio.tags`, `agent-studio.characters` v3, `agent-studio.captures`, `agent-studio.recent-commands`, `agent-studio.bookmarks`) | `<userData>/Local Storage/leveldb/` (Chromium LevelDB, origin `file://` in packaged builds) |
| Saved SSH hosts | `<userData>/remote-hosts.json` (password encrypted with Electron `safeStorage`, only if available) |
| Skills library | `<userData>/skills/` |
| Engine state, accounts, agents | `~/.agent-studio/` — owned by the engine, shared, untouched |

Rust app storage: `<userData>/app-rs/` (same parent dir, so one place to back up). Each
localStorage key becomes a file `<key>.json` holding **the same JSON value** the TS store
writes, so the TS store migrations (view-prefs v1→v2, characters → v3 with FNV-1a animal
mapping) are ported 1:1 and fixture-tested. Writes are atomic (temp file + rename),
debounced 250 ms. `remote-hosts.json` keeps its format; passwords move to the OS keychain
(`keyring` crate: macOS Keychain, Linux Secret Service).

Migration (first launch, and a "Re-import settings from Agent Studio (Electron)" command):

1. **Preferred:** a small additive change in the Electron app (one release before Rust
   ships): on start, export the seven localStorage keys to
   `<userData>/electron-export.json` (`{ key: rawString }`, rewritten on change). The Rust app
   reads that file. Robust, no LevelDB format knowledge.
2. **Fallback** (user never ran the exporting Electron build): read
   `<userData>/Local Storage/leveldb` directly with a pure-Rust LevelDB reader (read-only,
   copy the folder to a temp dir first so a running Electron's lock is never touched).
   Details and format in §4.9.
3. `remote-hosts.json`: read hosts as is. Encrypted passwords are **not** migrated (Chromium
   OSCrypt keys are per-app); the host falls back to key/agent auth and asks for the
   password once (current behaviour when decryption fails, SSH-006).
4. Skills library: used in place (`<userData>/skills/`), shared by both apps.

Import never deletes or edits Electron's data. While both apps are installed, each owns its
own prefs (no sync); the import command re-copies on demand.

### 2.5 Theming

`THEME-003` resolves VS Code colour JSONs into ~400 colours. Port `theme/resolve.ts` +
registry defaults into `core::theme` (pure, fixture-tested: generate a fixture from the TS
resolver for both built-in themes and assert equality), then map to a typed `Theme` struct
used by `ui`. Token colours map TextMate scopes → tree-sitter highlight names (the chat's
syntect highlighter already maps scopes → `highlight::Token`, see §4.4).

### 2.6 Packaging, signing, auto-update

| | macOS arm64 | Linux (x64 + arm64) |
|---|---|---|
| Bundle | `.app` + `.dmg` via `cargo-packager` (or `cargo-bundle`; see §4.10) | AppImage + `.deb` (+ `.rpm` via fpm, as today) |
| Contents | binary, `engine/dist`, `engine.tgz`, engine `node_modules` incl. Claude native binary, **a bundled Node runtime** (§5 D3), icons | same; `StartupWMClass agent-studio-rs` during transition, `agent-studio` after cut-over |
| Signing | Same long-lived self-signed identity as Electron (`build/mac/sign.cjs`, `MAC_CERT_P12` secret) so TCC grants persist; Developer ID + notarisation stays self-signed until cut-over (§5 D4, decided) | none (AppImage), deb/rpm unsigned as today |
| Bundle id | `co.uk.wolflogic.agentstudio.rs` during transition → `co.uk.wolflogic.agentstudio` at cut-over | — |
| Auto-update | Electron has none today. Phase 6: check GitHub Releases on start (once a day), banner "Update available" → download + verify SHA-256 → replace on restart (macOS: swap `.app`; AppImage: replace file). Until then: manual install, like today. | same |

The Rust app spawns the bundled `node` for `connect-info` and the daemon
(ENGINE-PROTOCOL §1.3), replacing `ELECTRON_RUN_AS_NODE=1`.

### 2.7 CI

New workflow `.github/workflows/app-rs.yml` (PRs touching `app-rs/`, `docs/rewrite/`,
`engine/`):

- `ubuntu-24.04`, `ubuntu-24.04-arm`, `macos-14`: `cargo fmt --check`, `cargo clippy -D warnings`,
  `cargo test --workspace` (needs Node + `npm --prefix engine ci && npm --prefix engine run build`
  for the contract tests), `npm test` (keeps the TS side and the fixtures in sync).
- Screenshot smoke test: run the app with `--sandbox --demo` + `screenshot` feature
  (offscreen `render_to_image`, as in the spike) and upload the PNGs as artifacts — cheap
  visual review per PR.
- `release.yml` gains Rust jobs (macOS arm64 dmg, Linux x64/arm64 AppImage+deb) on the
  same tags, so each release carries both apps with one engine build.
- Linux arm64 native runner replaces today's cross-build of the AppImage.

### 2.8 Living next to the Electron app (engine id guard)

Both apps talk to the same `~/.agent-studio` daemon. If their engine builds differ,
whichever starts last **retires the other's daemon** (sessions survive as suspended, but it
disrupts work). Rules:
- Release builds of both apps are built from the same commit → same `ENGINE_ID` → they share
  one daemon happily (the daemon supports several clients).
- Dev builds of the Rust app default to `--engine-dir=<installed Electron app>/Resources/engine`
  when present (the spike's `AGENT_STUDIO_ENGINE_DIR`), so trying a dev build never retires
  the user's daemon. Starting a different engine requires an explicit `--own-engine` flag
  and shows a confirm dialog.

**Built (2026-12-27, dogfood task, `feat/app-rs-dogfood`):** the Rust app uses the installed
Electron app's `Resources/engine`, run by the Electron binary with `ELECTRON_RUN_AS_NODE=1`
(what the Electron app does); no installed app → an error screen, never the repo engine
(overrides `AGENT_STUDIO_ELECTRON_APP`, `AGENT_STUDIO_ENGINE_DIR` + `AGENT_STUDIO_NODE`). Before
every `connect-info` — startup **and** reconnect — it lists the engine daemons (`ps`, their
`--engine-id=`/`--state-dir=` markers; `studio_core::engine_guard`, `engine_client::guard`) and
refuses when only daemons of other builds run on the state dir (startup: a full-window
explanation; reconnect: the banner, no retries). The flag is `--allow-engine-restart` (no confirm
dialog: passing the flag is the confirmation). Packaged as `Agent Studio GPUI.app`
(`app-rs/scripts/package-macos.sh`, bundle id `co.uk.wolflogic.agentstudio.gpui`).

---

## 3. Phases

Sizes are for one developer working with an agent; S ≤ 2 weeks, M 2–4, L 4–8.
Every phase ends with: ACCEPTANCE.md tests for its IDs passed on macOS arm64 + Linux,
`cargo test` + `npm test` green in CI, a packaged build the user can install side by side.

| Phase | Goal | Size | Cumulative |
|---|---|---|---|
| 0 | Foundations: crate split, CI, packaging skeleton, theme, prefs import | S (1.5 wk) | 1.5 wk |
| 1 | Core chat daily-usable (local engine) | L (6–7 wk) | ~8 wk |
| 2 | Roster, board, needs-you, agents & tasks, characters, accounts, notifications | L (5–6 wk) | ~14 wk |
| 3 | SSH remotes (6–7 wk by the milestone plan, planned 2026-12-30; was 3 wk) | L (6–7 wk) | ~20 wk → **daily-driver point** |
| 4 | Workspace: files, editors, branch in the status bar, skills, MCP panels (terminal and Source Control / Git Graph dropped, D18) | L (5–6 wk) | ~25 wk |
| 5 | Web-dependent features (HTML preview, browser, Mermaid, PDF, video) | M (3–4 wk) | ~29 wk |
| 6 | Cut-over: auto-update, rename/bundle id, retire Electron | S (1–2 wk) | ~30 wk |

Order change vs. the brief: a short **Phase 0** pulls the cross-cutting groundwork (crate
split, theme, prefs import, packaging, CI) out of Phase 1 so Phase 1 is pure chat work, and
a **Phase 6** makes the cut-over explicit. The daily-driver point is after Phase 3 because
the user runs agents on SSH hosts (agent-vm1); before that the Rust app is useful only for
local sessions.

### Phase 0 — Foundations (S, 1.5 weeks)

- **Goal:** the skeleton every later phase builds on; no new user-visible features beyond the
  window itself.
- **IDs:** WIN-001, WIN-002, WIN-003, WIN-015, WIN-016, WIN-017, WIN-019, NAV-001, UI-007,
  THEME-002, THEME-003, PREF-001, PREF-005.
- **Work:** split `core`/`host`/`ui` out of the spike; frameless window with custom controls
  and drag region (GPUI `WindowDecorations::Client` + `start_window_move`; on macOS the
  transparent titlebar with traffic lights); default app menu (Edit/View/Window via GPUI
  `set_menus`); panic hook → error screen + log (UI-007); `core::theme` port + fixture;
  prefs store + Electron import (§2.4); engine id guard (§2.8); bundled Node; `app-rs.yml` CI;
  `cargo-packager` producing an unsigned `.app` and AppImage.
- **Risks:** Linux client-side decorations on Wayland vs X11 (GPUI supports both; test GNOME
  + KDE); finding the Chromium LevelDB format edge cases (fallback path only).
- **Exit:** packaged app opens on both OSes with the user's theme imported from Electron;
  `core::theme` fixture equals the TS resolver output; prefs import test with a captured
  LevelDB folder fixture.

### Phase 1 — Core chat, daily-usable (L, 6–7 weeks)

- **Goal:** the user can do a full day of *local* agent chat in the Rust app: start/open
  sessions, read rich answers, select and copy anything, write multi-line prompts with
  images and slash commands, switch model/mode, answer permissions and questions, survive
  daemon restarts.
- **IDs:** WIN-005, WIN-006, WIN-013, WIN-014; UI-001…UI-005; SESS-001, SESS-002, SESS-004,
  SESS-007…SESS-009, SESS-011, SESS-012; CHAT-001…CHAT-022; MEDIA-001…MEDIA-006;
  TOOL-001…TOOL-006; PERM-001…PERM-005; COMP-001…COMP-009; CMD-001…CMD-007;
  MODEL-001…MODEL-005; BROW-003.
- **Key work (in milestone order):**
  1. *M1* selectable rich text + markdown block model + incremental thread (§6).
     **Done 2026-12-26** (`feat/app-rs-m1`; `app-rs/docs/m1-acceptance.md`).
  2. *M2* multi-line composer: undo/redo, word motion, IME, paste images (COMP-004), drafts,
     history, `@skill` and `/` autosuggest popovers. **Done 2026-12-26** (`feat/app-rs-m2`;
     `app-rs/docs/m2-acceptance.md`): built on gpui-component's `Textarea`; also brought
     forward the selection popover's Mention (CHAT-021), the `/resume` picker (CMD-005/006,
     `resume-command.json` passes in Rust), `/new` (CMD-004), the context meter (COMP-009) and
     the permission hint (PERM-004); new shared fixture `composer.json`.
  3. *M3* full GFM: tables, task lists, links (web + file paths, CHAT-010/011/012), code blocks
     with Copy and tree-sitter highlighting (an improvement: Electron has none), thinking
     blocks, tool cards with inline diffs (TOOL-004 LCS in `core`), plan/todo cards, forms.
     **Done 2026-12-26** (`feat/app-rs-m3`; `app-rs/docs/m3-acceptance.md`): highlighting uses
     **syntect** (MIT, pure Rust, bundled Sublime syntaxes, fancy-regex) instead of
     tree-sitter — no C toolchain for the Linux cross-builds, one crate for ~45 languages,
     +1.2 MB release binary; TypeScript uses the JavaScript grammar (no TS syntax in the
     bundled set). New `studio_core::{cards, highlight, html}`, shared fixture
     `tool-cards.json` (55 cases, transcribed in `tests/unit/tool-cards.mjs`), GFM footnotes,
     question forms answer through `elicitationResponse`, CHAT-018 timeline dots, Lucide icons
     embedded in `ui::assets`. Also the agreed CHAT-022 fix (history skips `[Agent Studio]`
     notices). Left for later: PERM-003 "Open in tab" (needs editor tabs, Phase 4; a Copy
     button stands in), the link right-click menu (CHAT-010 step 2, M5), images (M4).
  4. *M4* images: markdown/tool images, placeholders with reasons, lightbox gallery
     (GPUI `img()` with file/`data:`/https sources, decoded off-thread).
     **Done 2026-12-27** (`feat/app-rs-m4`; `app-rs/docs/m4-acceptance.md`):
     `studio_core::media` (port of `chat-media.ts` + `ChatImage`'s placeholder logic;
     `chat-media.json` grew to 53 cases, `ChatMedia.tsx` inline logic transcribed in
     `tests/unit/chat-image.mjs`), markdown images as blocks, a new `host` crate
     (`MediaProvider` trait + confined `LocalFs`, ready for the Phase 3 SSH provider;
     https via the system `curl`, no TLS crate yet), an image store that loads and
     decodes on the background executor (4096 px cap, 256 MB LRU with GPU-atlas drop),
     tool/bubble/plan images, the lightbox (own focus, ←/→ wrap, Esc, Reveal; "Open
     file" logs until Phase 4), agent folders via `listAgents` (MEDIA-003). Also: the
     M3 form bug (a cleared text field is sent as `""`, as in Electron) and big code
     blocks highlighted on a worker thread. No new third-party crate (binary +1.27 MB).
  5. *M5* Hub with reconnect + resync (CHAT-003/005), loading overlay, auto-scroll + jump,
     bookmarks, selection popover Copy/Mention, model/mode/effort pickers, title bar pill and
     session actions, New Session picker (local folders), dialogs/toasts/context menus.
     **Done 2026-12-27** (`feat/app-rs-m5`; `app-rs/docs/m5-acceptance.md`): `engine_client::hub`
     (Electron's backoff; local reconnect re-runs `connect-info`), `SessionThread::begin_resync`
     (contract tests: socket drop and daemon SIGKILL mid-reply → thread equals a fresh attach),
     overlay (also after `/resume`), pickers with "More models", own `ui::menu`, link menu,
     session pill + menu (Rename / Regenerate / Restart / Delete), toasts, prompt/confirm/error
     dialogs, bookmarks (persisted in the Electron JSON shape), New Session picker, `host::opener`.
     New shared fixtures `pickers.json`, `bookmarks.json`, `new-session.json`, `title-bar.json`;
     `fuzzy.json` and most of `session-format.json` now pass in Rust too. No new crate
     (+0.95 MB). **Phase 1 is code-complete:** 67 of 78 IDs ✅, 10 partial, 1 deferred —
     `app-rs/docs/phase1-summary.md` (per-ID status, gaps, numbers, and what's needed for daily
     use: default to the installed Electron app's engine + an engine-id guard, and a `.app`).
     Phase 1's exit items not yet done: Linux run, a 2-hour real session.
- **Mermaid fences** show highlighted source until Phase 5; **```html fences** show source with
  "Open in browser" (writes a temp file, opens the system browser) until Phase 5.
- **Risks:** text selection across many blocks in a virtual list (selection must survive
  rows being unmounted → selection kept in model coordinates, not in elements); streaming
  performance with long threads (bench: 5 000-item thread, 60 fps while streaming); IME.
- **Exit:** all Phase 1 IDs pass ACCEPTANCE.md; `build-thread`, `chat-media`, `file-refs`,
  `app-messages`, `resume-command` fixtures pass in Rust; a 2-hour real session without
  restarts; bench numbers recorded in `app-rs/README.md`.

### Phase 2 — Roster, board, agents & tasks, accounts (L, 5–6 weeks; ~9 weeks by the milestone plan below)

- **Goal:** manage many sessions and agents the way the user does today.
- **IDs:** WIN-004, WIN-007, WIN-008, WIN-010…WIN-012; NAV-002, NAV-004, NAV-007, NAV-009,
  NAV-011…NAV-014, NAV-017, NAV-018; UI-006; THEME-001; PREF-002…PREF-004;
  NOTIF-001…NOTIF-005; STATUS-001, STATUS-004…STATUS-006; SESS-006, SESS-010, SESS-013,
  SESS-014; ROSTER-001…ROSTER-014; BOARD-001…BOARD-013; TAG-005, TAG-006;
  AGENT-001…AGENT-010; CHAR-001…CHAR-007; ACCT-001…ACCT-007; LINK-001…LINK-005;
  CHAT-023; PERM-006; STUDIO-001…STUDIO-008; GIT-011, GIT-012.
- **Key work:** port `needs-you`, `roster-groups`, `recent-sessions`, `session-format`,
  `display-title`, `login-code` logic to `core` against their fixtures; roster, RunningBar
  (measured-width rule replaces container queries, WIN-012), board with host columns, pins,
  filters, search; avatars (54 PNGs from `assets/animals/`, motion via GPUI
  `with_animation`, reduced-motion respected); agents create/settings/delete dialogs, task
  nesting and task-update cards; account picker, sign-in dialog with code field, usage
  polling, status bar + popover + threshold toasts; OS notifications + dock badge
  (macOS `NSUserNotification`/`UNUserNotificationCenter` via `notify-rust` or
  `mac-notification-sys`; Linux D-Bus notifications; badge via `NSDockTile` / Unity
  launcher D-Bus); command palette and session switcher; studio MCP relay answering
  `list_sessions` … `cancel_turn` (STUDIO-*). LINK-003's "Open in app" item opens the
  system browser until Phase 5.
- **Risks:** notification click → focus the right session on Linux (D-Bus action
  callbacks); badge "fit" counting needs text measurement before layout (use
  `window.text_system().layout_line`).
- **Exit:** IDs pass; fixtures `needs-you`, `roster-groups`, `recent-sessions`,
  `session-format`, `display-title`, `login-code` pass in Rust; agents contract tests ported
  to `engine_client` (create/open/update/delete, tasks, accounts, usage, studio relay).

#### Phase 2 milestones (planned 2026-12-28)

Same standard as Phase 1's M1–M5: each milestone is a branch on top of the previous one
(`feat/app-rs-p2-m1` …), pure logic in `studio_core` tested against shared fixtures generated
from the TS code (`npm run fixtures`; inline TSX logic transcribed into `tests/unit/*.mjs` as in
Phase 1), engine contract tests in `engine_client` for every new engine call, window probes on
the real-shape seed, screenshots and `app-rs/docs/p2-mN-acceptance.md` with per-ID results.
Probes run through `app-rs/scripts/probes.sh` (D24): while working, only the probes of the area
changed; the full set (`all`, plus `load`) once before reporting; afterwards only the failures
again (the script already reruns a failure once and calls it flaky if it then passes). Probe
windows open in the background without taking focus.
Sizes are working days for one developer with an agent.

| Milestone | Scope | IDs | Size |
|---|---|---|---|
| P2-M1 | Roster, needs-you, running strip, avatars | 26 (+2 Phase 1 partials) | 7–8 d |
| P2-M2 | Agents, characters, session menu, Electron prefs import | 14 (+2) | 6–7 d |
| P2-M3 | Agent tasks, task-update cards, controller + studio relay | 12 | 5 d |
| P2-M4 | Board, pins, unread, palette, switcher, activity bar, shortcuts | 24 (+5) | 7–8 d |
| P2-M5 | Accounts, sign-in, usage, status bar | 10 | 5 d |
| P2-M6 | Notifications, dock badge, theme picker, safe pruning | 9 (+2) | 4 d |
| P2-M7 | Ticket patterns, capture badges, session links, git info (tags dropped, D21) | 10 (+3) | 3–4 d |
| P2-M8 | Agent export / import / copy to host | 4 | 4 d |

Total ≈ 41–46 working days (~9 weeks), more than the 5–6 weeks first estimated: Phase 2 grew
to 109 IDs (AGENT-008…010) and it takes over the Phase 0 items it needs (prefs import in M2,
theme in M6, the frameless title bar in M4), which Phase 1 skipped. D21 (2026-12-29) dropped
tags (TAG-001…TAG-004, THEME-004): 104 IDs now, P2-M7 1–2 days shorter. Every ID of the Phase 2
list is in at least one milestone's *IDs* below and nothing else is (checked by
`tests/unit/docs.test.mjs`). IDs marked "(part)" are done over several milestones (ROSTER-005,
ROSTER-007, CHAR-007, SESS-006) or finish later (NAV-007 in Phase 4, SESS-013 grows with each milestone). "(+N)" in
the table counts Phase 0 / Phase 1 items a milestone finishes on the way.

Order (as the user suggested, with two changes): the roster first, because it is what makes the
Rust app usable next to the chat every day (who needs me, who is running, jump back); then
agents and their tasks; then the board. Changes: **pins and the unread flag move into the
board milestone** (the board's pinned strip and mail icons are most of what they are for, and
the session menu gets Pin / Mark as unread at the same time), and **tags stay late** with the
other badges (captures, links). Export / import is last, as asked.

**P2-M1 — Roster, needs-you, running strip, avatars** (7–8 d; built on `feat/app-rs-p2-m1`)
- *IDs:* ROSTER-001, ROSTER-003…ROSTER-013 (ROSTER-007 part: click starts the front chat;
  its menu comes with M2/M8), WIN-007, WIN-010, WIN-011, WIN-012, NAV-007 (part: the roster
  sash; the side-panel sash is Phase 4), NAV-018, PREF-003, AGENT-006, CHAR-001, CHAR-002,
  CHAR-005, CHAR-006, CHAR-007 (part: the store and its migration; importing Electron's
  characters is M2), SESS-013 (part: what exists by then — attention, last viewed, characters,
  drafts, bookmarks; pins/tags/captures prune with their milestones).
- *Also:* Phase 1 partial WIN-005 (avatar and character name in the pill).
- **Done 2026-12-28** (`feat/app-rs-p2-m1`; `app-rs/docs/p2-m1-acceptance.md`): 19 ✅, 7 ◐
  (the parts named above as later milestones), probe `AGENT_STUDIO_PROBE=roster` (43 checks),
  new fixtures `roster.json` and `characters.json`, `agents_contract.rs`; no new crate (+1.4 MB
  faces). Interim agent faces until D10; avatar motion at 15 fps costs ~8 % CPU while something
  runs (see the acceptance doc's Differences). CHAT-018's rail moved to P2-M3.
- *Scope:* `studio_core::{attention, roster, recent, characters, display_title}` + the schedule
  labels of `session-format` (fixtures `needs-you`, `roster-groups`, `recent-sessions`,
  `display-title`, `session-format`; new `roster.json` from a transcription of the inline
  `SessionRoster.tsx` / `RunningBar.tsx` logic: sections, row status, strip lanes, card texts,
  tooltips; new `characters.json`: the FNV-1a look mapping, store migration, agent adoption);
  the right-hand roster replaces Phase 1's left session list; the running strip under the
  title bar with the measured-width Recent rule; the roster toggle with its badge; 54 animal
  faces embedded (+1.4 MB) with motion and reduced motion; seen tracking from window focus;
  view prefs (`activeBarVisible`, `rosterWidth`, `lastViewed`) in the Electron JSON shape.
- *Risks:* animation cost (a GPUI window redraws whole: tick at a low rate, only while an
  animated avatar is on screen, and measure idle CPU); without Electron's characters the
  user's agents show interim faces until M2's import (see D10); GPUI has no image rotation,
  so the "alert" wiggle becomes a sideways shake.
- *Exit:* the fixtures pass in Rust; a contract test for `openAgent` / `listAgents`; a roster
  probe (sections, nesting, seen tracking, strip lanes and the width rule, toggle and sash
  persisted, motion and reduced motion) on a seed with agents, tasks, waiting / running /
  exited / scheduled sessions; load and stress probe budgets unchanged.

**P2-M2 — Agents, characters, session menu, prefs import** (6–7 d)
- *IDs:* AGENT-001…AGENT-005, PERM-006, CHAR-003, CHAR-004, CHAR-007 (part: import),
  SESS-006 (part: Character ▸, Agent settings…, Delete agent…), ACCT-001, NAV-004, UI-006,
  ROSTER-005 (part: the Team "+").
- *Also:* the Phase 0 prefs import (PREF-005's import half, §2.4) and the Phase 1 partial
  MEDIA-003 (run against a real agent).
- *Scope:* New agent / Agent settings / Delete agent dialogs (folders editor, gh, account
  select), Characters dialog and the Character submenu, the gear menu and About; the Electron
  prefs import (characters, view prefs; captures are read in, used from M4/M7; tags were read
  in too until D21 dropped them — the import now ignores them).
- **Done 2026-12-28** (`feat/app-rs-p2-m2`; `app-rs/docs/p2-m2-acceptance.md`): the dialogs,
  Character submenu with faces, gear menu (with a Rust-only "Re-import from Agent Studio
  (Electron)"), About; the Electron export (`src/renderer/src/electron-export*.ts`, IPC
  `app:writeElectronExport`, own commit for a separate Electron PR) and the Rust import
  (`studio_core::electron_data`, `host::electron_data`, format in
  [ELECTRON-DATA.md](ELECTRON-DATA.md)) with the LevelDB fallback on `rusty-leveldb` 4.0 (MIT,
  temp copy); D12 avatar motion paused in the background. New fixtures `agents.json`,
  `electron-export.json`, `characters.json` grew `storeOps`; contract test `agent_dialog_calls`;
  probe `AGENT_STUDIO_PROBE=agents` (68 checks). Account add / sign-in stay P2-M5 (the select
  lists "Add account…" and "Sign in", which say so); SSH hosts in "Lives on" Phase 3.
- *Risks:* the import source (D10); native folder picker for AGENT-002 (exists since M5).
- *Exit:* agents contract tests ported (`createAgent`, `updateAgent`, `deleteAgent`,
  `listAccounts`); import tested against a captured Electron store fixture.

**P2-M3 — Agent tasks, task-update cards, controller, studio relay** (5 d)
- *IDs:* AGENT-007, CHAT-023, NAV-017, SESS-010, STUDIO-001…STUDIO-008.
- *Also:* the Phase 1 partial CHAT-018 (the timeline's connecting rail).
- *Scope:* task sessions under their agent with the done marker (logic from M1), task-update
  cards with "Open task", the controller role (session menu item, badge on pill/rows), the
  studio MCP relay answered by the Rust app (`onStudioRequest`) so a controller session works
  without Electron running.
- *Risks:* the relay must not answer twice when both apps run (ENGINE-PROTOCOL §8: who answers
  when two clients are attached).
- *Exit:* relay contract tests (`list_sessions` … `cancel_turn`) from `engine_client`.
- **Done 2026-12-28** (`feat/app-rs-p2-m3`; `app-rs/docs/p2-m3-acceptance.md`): task-update
  cards and the "[Agent Studio]" system line (`studio_core::app_messages`; `app-messages.json`
  grew card texts and `taskSession`), "Open task", the controller item and badge, the studio
  relay answered by the Rust app (`studio_core::studio` + `engine_client::studio`, new fixture
  `studio-tools.json` running `createStudioTools` against a fake world; claims first, so two
  attached apps answer once — contract test), CHAT-018's rail. No engine change, no new crate.
  Probe `AGENT_STUDIO_PROBE=tasks` (28 checks). NAV-017's notification click is P2-M6, its
  HTML-preview link Phase 4/5; the relay sees the local host only until Phase 3.

**P2-M4 — Board, pins, unread, navigation** (7–8 d)
- *IDs:* BOARD-001…BOARD-013, ROSTER-002, WIN-004, WIN-008, NAV-002, NAV-009,
  NAV-011…NAV-014, PREF-002, SESS-006 (part: Pin, Mark as unread).
- *Also:* the Phase 1 partials COMP-008, WIN-005 (unread icon, click → switcher), WIN-006
  (Pin button), SESS-001 (board host scope); the Phase 0 frameless title bar (WIN-001…003).
- *Scope:* the full-window board (host columns, ordering, idle collapse, cards with badge
  "fit", Review / Later, filters, search, pinned strip, offline pins), the activity bar (board
  button + badge, gear, theme button placeholder until M6), the command palette and session
  switcher, global shortcuts; the frameless title bar (WIN-001…003, a Phase 0 item) because
  the board title bar needs it.
- *Risks:* card badge "fit" needs text measurement before layout; frameless window on Linux.
- **Done 2026-12-28** (`feat/app-rs-p2-m4`; `app-rs/docs/p2-m4-acceptance.md`): the board over
  the chat and the roster (host columns, ordering, idle collapse, cards with capture badges
  that fit — text measured with the window's text system —, Review / Later, filters and search
  in the title bar, pinned strip with "+N more" and offline pins), pins and unread (session
  menu, title-bar Pin, mail icons, COMP-008; the import unions them), the activity bar (board
  button + badge, theme placeholder, the gear moved from the title bar), the palette's command
  step and host scope, the session switcher, Mod+Shift+P / Mod+E / Mod+Space from any field,
  the frameless title bar (macOS traffic lights inside it, a drag layer, double-click zoom;
  Linux keeps the system frame for now). New fixtures `board.json` and `navigation.json`
  (`studio_core::{board, navigation}`); no engine change, no new crate. Probe
  `AGENT_STUDIO_PROBE=board` (73 checks). Remote columns, reconnect and host actions wait for
  SSH (Phase 3); worktree chips and the links button for P2-M7 (tag icons / button dropped,
  D21); activity-bar views,
  Quick Open, Mod+N / Mod+S for Phase 4.

**P2-M5 — Accounts, sign-in, usage, status bar** (5 d)
- *IDs:* ACCT-002…ACCT-007, STATUS-001, STATUS-004…STATUS-006.
- *Scope:* add account, sign-in dialog (`login-code.json`), usage polling, the status bar
  usage item, popover and threshold toasts.
- *Risks:* ACCT-003 runs `claude auth login` in an embedded terminal, which is Phase 4 work
  (D11).
- **Done 2026-12-28** (`feat/app-rs-p2-m5`; `app-rs/docs/p2-m5-acceptance.md`): "Add account…"
  and "Sign in" in the account picker, the sign-in dialog (the engine's login command in a
  minimal terminal pane on `portable-pty` 0.9 — MIT, approved in D11 — with our own small
  screen model `studio_core::terminal`, no terminal-emulator crate; the code field), the
  status bar (plan label, usage item, popover), usage polling and the 50 % / 75 % toasts. New
  fixture `accounts.json` (`tests/unit/accounts.mjs`), `login-code.json` now runs in Rust;
  contract test `accounts_contract.rs` (`createAccount`, `accountLoginCommand`, `getUsage`);
  `host/tests/sign_in.rs` runs the sign-in in a real PTY against the sandbox's fake `claude`
  (`tests/engine/fake-claude.sh`; the Rust sandbox also blocks Node's network). No engine
  change. Probe `AGENT_STUDIO_PROBE=accounts` (57 checks). Remote hosts' logins and their
  sign-in terminal wait for SSH (Phase 3); the side-panel alignment and branch items of the
  status bar for Phase 4.

**P2-M6 — Notifications, badge, theme, pruning** (4 d)
- *IDs:* NOTIF-001…NOTIF-005, SESS-014, ROSTER-014, THEME-001, PREF-004.
- *Also:* the Phase 0 theme work THEME-001 needs (THEME-002, THEME-003: resolver + fixture).
- *Scope:* OS notifications with click → session, dock / launcher badge, the theme picker,
  the full prune guard.
- *Risks:* notification click on Linux (D-Bus actions); a notification crate (`notify-rust`
  or `mac-notification-sys`, MIT/Apache) is a new dependency — ask first.
- **Done 2026-12-28** (`feat/app-rs-p2-m6`; `app-rs/docs/p2-m6-acceptance.md`): **no new crate,
  no engine change.** Notifications go through gpui 0.3's own system notifications
  (UNUserNotificationCenter on macOS inside the app bundle, the freedesktop D-Bus service on
  Linux), the dock badge through `NSDockTile` (objc2-app-kit, already linked by gpui). The
  theme is a port of the VS Code colour resolver (`studio_core::theme`; VS Code's registry and
  both themes embedded from `app-rs/crates/core/data/themes.json`), applied at runtime through
  `ui::theme`'s accessors; the activity bar's palette menu adds a Rust-only "System". New
  fixtures `theme.json` and `notifications.json` (`tests/unit/theme.mjs`, `notify.mjs`); one
  prune gate for every per-session store. Probe `AGENT_STUDIO_PROBE=theme` (40 checks;
  notifications are recorded, never sent, in the sandbox). The Linux launcher badge needs a
  D-Bus crate (not added); remote hosts in the prune gate wait for Phase 3. **Follow-up (2026-12-29,
  same branch):** the theme button became a fixed palette icon; D18 (terminal, Source Control,
  Git Graph dropped) and D19 (sign-in without a terminal, expired-login card with Retry; new
  fixture `sign-in.json`; accounts probe 76 checks); two stress-probe flakes traced to their
  causes (a stale snapshot / events of an earlier attach rolled the thread back — fixed in the
  app with an attach generation; a fixed press point landing on a tool header — fixed in the
  probe).

**P2-M7 — Ticket patterns, capture badges, session links, git info** (3–4 d; was 5 d with tags)
- *IDs:* TAG-005, TAG-006, LINK-001…LINK-005, GIT-011, GIT-012, SESS-006 (part: the finished
  menu — Tag ▸ is dropped, D21, so the menu is complete without it).
- *Also:* the Phase 1 partials WIN-006 (links button), BROW-003 (browser picker in the links
  menu), WIN-005 (capture badges).
- *Dropped (D21, 2026-12-29):* TAG-001…TAG-004 and THEME-004 — the tag submenu, tag button,
  Tags dialog, tag icons and colours; the gear's "Tags" item is removed; the Electron import
  ignores tags.
- *Scope:* ticket patterns dialog and PR / ticket badges (capturing from the thread, the pill,
  board cards, the switcher), session links button + dialog + right-click menu, worktree chip
  and repo link via the `git` CLI.
- **Done 2026-12-29** (`feat/app-rs-p2-m7`; `app-rs/docs/p2-m7-acceptance.md`): D20 / D21
  recorded and tags removed from the docs, the code and the import; `studio_core::{links,
  git_info}` on the new fixture `session-links.json` (40 cases) and `git-parse.json`'s
  `parseWorktreeInfo` (8); `host::git`, browser detection; the links button, dialog and row
  menu, the pill and card badges (clickable), capturing from the open thread, the Ticket
  Patterns dialog, the worktree chip; the import merges patterns and captures. **No engine
  change, no new crate** (`url`, `fancy-regex` were already linked through gpui / syntect).
  Probe `AGENT_STUDIO_PROBE=links` (44 checks). LINK-003's "Open in app" opens the system
  browser until Phase 5; remote hosts' git info and repo links wait for SSH (Phase 3).

**P2-M8 — Agent export / import / copy to host** (4 d)
- *IDs:* AGENT-008, AGENT-009, AGENT-010, ROSTER-007 (part: its menu items Export… / Copy to
  host…).
- *Scope:* the export, import and copy dialogs over the engine transfer calls
  (`exportAgent`, `readTransfer`, `beginImport`, `writeImport`, `inspectImport`,
  `importAgent`, `closeTransfer`), fixture `agent-transfer.json`. Copy to another host needs
  a second host, so its full test waits for Phase 3 (local → local import is testable now).
- *Exit:* transfer contract tests from `engine_client` (the engine half came to `main` with
  PR #105).
- **Done 2026-12-29** (`feat/app-rs-p2-m8`; `app-rs/docs/p2-m8-acceptance.md`): `main` merged
  in (PR #105 / #106); D22 recorded; `studio_core::transfer` on `agent-transfer.json` (23 → 54
  cases: the dialogs' inline logic transcribed in `tests/unit/agent-transfer.mjs`); the
  engine_client transfer calls + `engine_client::transfer` (chunked download / upload,
  stage) with `transfer_contract.rs` (export → import round trip on a sandboxed daemon); the
  Export, Import and Copy dialogs (gpui's native save / open dialogs), menus as Electron's
  (a front chat's Export agent… / Copy agent to host…, the gear's Import Agent…, the Team
  "…" menu, Agent settings' "Move to another host"). **No engine change, no new crate.**
  Probe `AGENT_STUDIO_PROBE=transfer` (53 checks). Copy to host and importing onto an SSH
  host wait for Phase 3 (Copy shows disabled: "Remote hosts come with Phase 3").
  **Phase 2 summary:** `app-rs/docs/phase2-summary.md`.

Phase 1 partials not in Phase 2: SESS-002 / SESS-012 remote parts (Phase 3), CHAT-011 opening
files, MEDIA-006 Open file, PERM-003 Open in tab, WIN-006 Maximize (Phase 4).

### Phase 3 — SSH remotes (L, 6–7 weeks by the milestone plan below; first estimated M, 3 weeks)

- **Goal:** everything from Phases 1–2 works for sessions on SSH hosts, with the same
  provisioning and reconnect behaviour.
- **IDs:** SSH-001…SSH-012.
- **Key work:** an SSH layer (D25: the system OpenSSH client with one ControlMaster per host
  is recommended; russh the alternative — §4.11), Node discovery and native-binary scripts
  verbatim from `ssh-provision.ts`, the forward to the remote daemon socket, a multi-host
  Hub (one connection per host, merged session list, per-host reconnect), saved hosts +
  auto-reconnect, the Connect / Remote Hosts dialogs and the remote folder picker, a
  `MediaProvider` and git / exec over SSH, and the Phase 2 items that waited for a second
  host (board columns, pins, usage, transfer, the prune gate).
- **Risks:** see the milestones; the biggest is the multi-host refactor of `workspace.rs`
  (one `client` + `connector` + `engine_status` today).
- **Exit:** IDs pass against a local test `sshd` (D28) in `cargo test` on macOS and in the
  Linux CI job, and by hand against agent-vm1 (the user's Ubuntu host); `npm test` green;
  a packaged `.app` the user runs against agent-vm1 for a day.
- **→ Daily-driver point.** The user switches to the Rust app for chat/agents work; Electron
  stays installed for files/editors until Phase 4–5.

#### Phase 3 milestones (planned 2026-12-30)

Same conventions as Phase 2 (each milestone a branch on the previous one, `feat/app-rs-p3-m1`
…, base `feat/app-rs-p2-m8`; pure logic in `studio_core` against shared fixtures from the TS
code; engine contract tests in `engine_client`; window probes through `scripts/probes.sh`
(D24): the area's probes while working, the full set once before reporting;
`app-rs/docs/p3-mN-acceptance.md` with per-ID results). New for Phase 3: **every SSH test runs
against a throw-away local `sshd`** (D28) — never the user's hosts, `~/.ssh`, agent or
known_hosts. Sizes are working days for one developer with an agent.

| Milestone | Scope | IDs | Size |
|---|---|---|---|
| P3-M1 | SSH transport, saved hosts, auth, host keys, Connect dialog, test sshd | 4 (2 part) | 6–7 d |
| P3-M2 | Engine provisioning, tunnel, multi-host Hub, reconnect, Remote Hosts dialog | 7 (2 part) (+1) | 7–8 d |
| P3-M3 | Remote sessions everywhere: board, pins, palette, new session, folder picker, agents, usage, relay, prune gate | 2 (+8) | 6–7 d |
| P3-M4 | Remote files: images, file links, git info, repo links | 1 (+1) | 3–4 d |
| P3-M5 | Transfer between hosts; "Remove Agent Studio from this host" (D29) | 0 (+2) | 3 d |
| P3-M6 | Linux run, Linux launcher badge, exit checks | 0 (+1) | 3–4 d |

Total ≈ 28–33 working days (~6–7 weeks), double the first estimate: the 3 weeks covered SSH-001…
SSH-012 alone, while Phase 3 also takes the multi-host refactor of the app (Phases 1–2 were
built around one connection), the 11 Phase 2 partials and 2 Phase 1 partials that waited for a
second host, host-key checking (D27, new), and the Linux run both earlier phases left open.
Without P3-M6 (if the user moves the Linux run, D30): 25–29 days. "(+N)" counts earlier
phases' partials a milestone finishes; every carried item is named in exactly one milestone's
*Also* (checked by `tests/unit/docs.test.mjs`, like the Phase 2 *IDs*).

Order: transport first and alone (M1), because every later milestone needs it and it holds the
one real technical choice (D25); then the engine on a host (M2), which is what makes a remote
session exist at all; then everything that shows remote sessions (M3), then the remote file
reads (M4); transfer last (M5) because it needs two working hosts. **Daily-driver point after
M4** — M5 / M6 don't block daily use.

**P3-M1 — SSH transport, saved hosts, auth, host keys** (6–7 d)
- *IDs:* SSH-001, SSH-002, SSH-003 (part: one SSH connection per host, shared by everything
  on it; the engine during connect is M2), SSH-006 (part: the saved-hosts store and the
  Electron import; auto-reconnect on launch is M2).
- *Scope (with D25 = OpenSSH):* `host::ssh` — one ControlMaster per host (`ssh -M -N -f`,
  `ControlPath` in a short private runtime dir: macOS caps socket paths at 104 bytes; the app's
  own `-o` options win over the user's `~/.ssh/config`: `ControlMaster`, `ControlPersist`,
  `RemoteCommand none`, `RequestTTY no`, `ClearAllForwardings yes`, `ConnectTimeout 15`,
  `ServerAliveInterval`); `exec` over the master (measured 10 ms per call) wrapped in
  `sh -lc` with single-quoted arguments, byte caps (4 / 16 / 64 MB as Electron), a timeout, and
  stdout / stderr kept as bytes until complete (no split UTF-8 — Electron bug 1 below);
  `upload` by piping a file into `cat > <tmp> && mv`; the app binary as `SSH_ASKPASS`
  (`SSH_ASKPASS_REQUIRE=force`, OpenSSH ≥ 8.4) talking to the running app over a private
  socket, so password, key passphrase and "new host key" prompts are app dialogs;
  error texts mapped from ssh's stderr (`studio_core::ssh`: auth failed, host unreachable,
  timeout, host key changed, no streamlocal). Saved hosts (`remote-hosts.json` in the app's
  data dir, Electron's shape + an optional `alias`), the Electron import (D27), passwords per
  D27. Connect dialog (SSH-001) reached from the gear (the Remote Hosts dialog comes in M2:
  until then "Connect host…" sits directly in the gear). Host keys (D27): OpenSSH's
  known_hosts; an unknown key asks with its SHA256 fingerprint; a changed key refuses with
  OpenSSH's warning and no override.
- *Test harness:* `host/tests/support/sshd.rs` starts `/usr/sbin/sshd -D` (Linux:
  `openssh-server`) unprivileged on 127.0.0.1 and a free port with a temp host key, temp
  `authorized_keys`, `UsePAM no`, `StrictModes no`, `PerSourcePenalties no` (OpenSSH ≥ 9.8
  would otherwise penalise the test's quick reconnects) and a `ForceCommand` wrapper that sets
  `HOME` to a temp folder, so nothing touches the real home (tried on this Mac: works); the
  client runs with `-F <temp config>`, `IdentityAgent none`, `IdentitiesOnly yes`, temp
  `UserKnownHostsFile`, `GlobalKnownHostsFile /dev/null`. Tests: key, passphrase-protected
  key (askpass), new / known / changed host key, exec caps and timeout, non-ASCII output and
  paths, master death. Password login can't be tested here (an unprivileged sshd can't check
  passwords); the askpass round trip is the same code as the passphrase, and the user checks a
  password host by hand.
- *Fixtures:* `ssh.json` from the TS code — `shellQuote`, the port rule ("anything
  unparsable becomes 22"), `keyFor`, `expandRemote`, `joinPosix`, the folder-name rule of
  SSH-010, the saved-host record and its import.
- *Risks:* askpass on Linux without a display server (not our case: the app has a window);
  users' `~/.ssh/config` doing surprising things (`Match exec`, `ProxyCommand` prompting) —
  the error dialog shows ssh's own last stderr lines; Windows has no ControlMaster (Windows
  stays on Electron, D6).
- *Exit:* the harness tests pass on macOS and Linux CI; probe `ssh` (Connect dialog: fields,
  enablement, Connecting…, inline errors, the host-key prompt and askpass dialog against the
  test sshd).
- **Done 2026-12-30** (`feat/app-rs-p3-m1`; `app-rs/docs/p3-m1-acceptance.md`): `studio_core::ssh`
  (fixture `ssh.json`, 41 cases), `host::{ssh, askpass, ssh_auth, secrets}`,
  `host/tests/ssh.rs` (10 tests against the throw-away sshd), the app's `hosts.rs` and probe
  `hosts` (named so instead of `ssh`; 49 checks against two sshds). The master is the app's own
  `ssh -M -N` child with `ControlPersist=no` (its exit is seen at once; a reconnect is tried
  straight away and by the next command — < 1 s in the tests); mux commands never dial on their
  own (`ProxyCommand=false`, `BatchMode=yes`). Linux CI: not run yet (P3-M6).

**P3-M2 — Engine provisioning, tunnel, multi-host Hub, reconnect** (7–8 d)
- *IDs:* SSH-003 (part: the engine during connect; a failed first connect torn down),
  SSH-004, SSH-005, SSH-006 (part: auto-reconnect on launch, lost hosts listed), SSH-007,
  SSH-008, SSH-009.
- *Also:* NAV-004 (the gear's Remote Hosts item, now enabled).
- *Scope:* `engine_client::remote` — Node probe, `version` check, upload of the installed
  Electron app's `engine.tgz` (the same file the local engine comes from, §2.8), unpack,
  verify, the native-binary script and prune script **verbatim** from `ssh-provision.ts`,
  `connect-info`, then the forward: `ssh -O forward -L <local.sock>:<remote socket>` with
  `StreamLocalBindUnlink yes` gives a local Unix socket, so `engine_client::Client` stays as it
  is (tried here: works, also with emoji / Vietnamese payloads; `ssh -W <socket>` works too).
  The engine guard runs on the remote as well (`ps` over exec, `studio_core::engine_guard`), so
  a dev build never retires the installed Electron's remote daemon. **Multi-host Hub:**
  `workspace.rs` moves from one `client` / `connector` / `engine_status` to a map of host
  connections (`local`, `ssh:<user@host>`), each with its own connector, status and reconnect
  loop; the session list is the union with `host` on each item; every session-scoped call is
  routed to the owning host; `Hosts` (transfer) is built from the map. Reconnect: when the
  forward drops but the master is alive, Electron's backoff (10 tries); **when the master
  itself died, the SSH connection is re-made inside the same loop** (Electron retries 10 times
  on the dead ssh2 client first — bug 3 below); lost hosts retried in the background at 15 s,
  30 s, 60 s, then every 120 s. Remote Hosts dialog (SSH-008), Disconnect / Forget (SSH-009),
  reconnect-saved on launch, the banner per host.
- *Tests:* contract test `remote_contract.rs`: the sandboxed daemon provisioned behind the test
  sshd (the engine built by `npm run engine`; the natives cache pre-seeded with the sandbox's
  fake `claude`, so no `npm pack` / network), connect → list → attach a session → kill the
  forward → resync without gaps → kill the master → reconnect → kill the remote daemon →
  reconnect; provisioning re-runs only for a new ENGINE_ID; prune keeps a folder still in
  use; the remote guard refuses another build's daemon.
- *Risks:* the `workspace.rs` refactor touches every Phase 1–2 feature — the full probe set
  runs at the end and the load / stress budgets must not move; first provision over a slow
  link (engine.tgz ~ MBs; show "Installing Agent Studio on <host>…" progress).
- *Exit:* contract test green on macOS and Linux CI; probes `ssh` (Remote Hosts dialog,
  statuses, Disconnect / Reconnect / Forget) and all existing probes unchanged.
- **Done 2026-12-30** (`feat/app-rs-p3-m2`; `app-rs/docs/p3-m2-acceptance.md`): `studio_core::remote`
  (the scripts verbatim — a unit test checks every line against `ssh-provision.ts`),
  `host::remote` (named so instead of `engine_client::remote`: it needs `host::ssh`, and
  `host` already depended on `engine_client` for tests), the tunnel by `ssh -O forward -L`,
  the remote guard; `host/tests/remote_contract.rs` (6 tests; the "remote" HOME, XDG_RUNTIME_DIR
  and TMPDIR are temp folders, asserted before the first engine start); the app's Hub
  (`remote_hosts.rs`: the local `client` stays, SSH hosts in a map — a smaller change than
  moving the local engine into the map too, same behaviour); Remote Hosts dialog; probe
  `remote` (47 checks; the probe PLAN called `ssh` is P3-M1's `hosts`, updated). `Hosts`
  (transfer) is still built with no remotes: Copy to host stays disabled until P3-M5 (D23 (1)),
  which builds it from the Hub map. Linux CI: not run yet (P3-M6).

**P3-M3 — Remote sessions everywhere** (6–7 d)
- *IDs:* SSH-010, SSH-011.
- *Also:* BOARD-002 (live remote columns), BOARD-010 (Connect / Disconnect / Forget host),
  BOARD-012 (an offline pin's host reconnects), NAV-012 (remote hosts' rows and the folder
  picker), SESS-002 / SESS-012 (their remote parts: new session and resume on a host),
  PREF-004 (every remembered host connected before pruning), ACCT-006 (remote hosts' own
  logins in usage polling), and, not counted, ACCT-003's remote sign-in (the hidden PTY runs
  `ssh -tt` over the master), AGENT-001 / AGENT-002's "Lives on" host and typed remote
  folders, the studio relay over every host (STUDIO-001 "the local host only until Phase 3").
- *Scope:* the remote folder picker (SSH-010; listing by one exec of `find -L <dir>
  -mindepth 1 -maxdepth 1 -type d -print0` — NUL-separated, so any name survives — plus `mkdir`
  and a `cd && pwd -P` resolve), remote session folders remembered across reconnects (SSH-011),
  board columns / host actions / pins, the palette's host rows, agents on hosts.
- *Risks:* each Phase 2 screen assumed one host; the probes get a second (fake) host from
  a second sandboxed daemon behind the test sshd.
- *Exit:* probes `board`, `roster`, `agents`, `accounts` grow remote checks; a new
  `remote` probe (two hosts, one dropped and restored while the board is open).

**P3-M4 — Remote files: images, file links, git info, repo links** (3–4 d)
- *IDs:* SSH-012 (what Phase 3 uses of it: reads, git, the capped exec; the Explorer's
  write / upload / download half comes with the Phase 4 file panels on the same calls).
- *Also:* GIT-011 (remote hosts), and, not counted (✅ for local already), MEDIA-001…MEDIA-004
  and CHAT-012 on SSH, GIT-012 / LINK-005 for remote sessions.
- *Scope:* `host::media::SshFs` implementing `MediaProvider` (confine as `LocalFs`, `stat` +
  capped `cat` over the master, 25 MB cap, the same placeholder reasons as Electron); file
  links and gitignored checks over exec; `host::git` taking an exec function so the same
  `git rev-parse` / `remote get-url` code serves both kinds of host. D26: https images.
- *Exit:* the `media` and `links` probes with a remote session; contract tests for
  `SshFs` (non-ASCII names, outside-root refusal, the size cap).

**P3-M5 — Transfer between hosts, remove from a host** (3 d)
- *Also:* AGENT-009 (importing onto an SSH host), AGENT-010 (Copy to host, enabled).
- *Scope:* the Phase 2 transfer dialogs over the multi-host `Hosts` (nothing new in the
  engine); D23 (1)'s disabled state removed. Optional (D29): "Remove Agent Studio from this
  host…" in the Remote Hosts dialog and the board column's "…" menu.
- *Exit:* `transfer_contract.rs` runs local → remote → local between two sandboxed daemons;
  the `transfer` probe copies to the test host.

**P3-M6 — Linux run and exit checks** (3–4 d; D30)
- *Also:* NOTIF-005 (the Linux launcher badge: the `com.canonical.Unity.LauncherEntry`
  signal sent with the `gdbus` command-line tool — no D-Bus crate).
- *Scope:* build and run the app on Linux (x64 VM or arm64 AppImage like Electron's): window,
  client-side decorations (D16 (2)), PTY sign-in, notifications, SSH to the test sshd and to
  agent-vm1; the AppImage from `package-linux`; the open Phase 1–2 real-use checks the user can
  do with the daily-driver build.
- *Exit:* `app-rs/docs/phase3-summary.md` with per-ID status and the numbers (size, memory,
  CPU per connected host).

Electron bugs found while planning (the Rust app does it right; Electron fixes only if asked):
1. `ssh-exec.ts` decodes each stdout / stderr chunk on its own (`d.toString()`), so a
   multi-byte character split across chunks becomes two "�" (the provider's own `exec` already
   avoids this for stdout, not for stderr).
2. No timeout on remote commands: a hung `git` or `node` on the host hangs that call forever
   (the sandbox-check timeout went with 70d10a2).
3. After the SSH transport itself dies, `acp-ipc.ts` `reconnect` retries 10 times on
   the dead ssh2 client (~55 s of backoff) before giving up; only then does the renderer's 15 s retry connect
   afresh — about a minute before a host comes back after a network blip.
4. Hosts are keyed `user@host` with the port ignored: two saved hosts differing only in port
   overwrite each other (`remote-hosts.ts`, `ipc.ts`). The Rust app keeps the key (pins,
   board columns and session `host` fields carry it) but stores the port with the host and
   refuses a second host with the same key.
5. Two connects to the same host at once (launch reconnect racing a manual Connect or the
   background retry) both see "not connected" and open two ssh2 clients; the first leaks.
6. Likely (not reproduced): with a passphrase-protected `~/.ssh/id_ed25519` and the key in the
   agent, ssh2 fails parsing the default key ("no passphrase given") before trying the agent,
   so such users can't connect without typing a key path.
7. After `ready`, the ssh2 client keeps only the one-shot `error` listener from connect: a
   second transport error has no listener, which in Node is an uncaught exception in main.
- Not a bug, a note: the host sandbox check (bwrap / socat / userns probe, banner, How-to-fix)
  that the brief for this plan mentions was removed from Electron in 70d10a2 together with the
  command sandbox; there is nothing to port.

### Phase 4 — Workspace: files, editors, skills (L, 5–6 weeks; was 7–8 before D18)

- **Goal:** the right-hand workspace: explorer, editors, diffs, the branch in the status bar,
  skills library and session MCP/Skills panels. The integrated terminal, the Graph / Terminal
  buttons, Source Control and the Git Graph are dropped (D18).
- **IDs:** WIN-009, WIN-018; NAV-003, NAV-005, NAV-006, NAV-008, NAV-010, NAV-015, NAV-016;
  UI-008, UI-009; STATUS-002, STATUS-007; PROJ-001…PROJ-005, PROJ-007;
  FILE-001…FILE-015; EDIT-001…EDIT-011, EDIT-014, EDIT-017, EDIT-018; GIT-007;
  MCP-001…MCP-008; SKILL-001…SKILL-013.
- **Key work:** virtual tree with chain compression (FILE-001); tabs per session
  with preview tabs; code editor (§4.2) with tree-sitter highlighting, undo, find, 5 MB/binary
  guards; read-only side-by-side + inline diff with hunk navigation (§4.2); image viewer;
  native markdown preview (re-uses Phase 1 markdown view); the branch via the `git` CLI as
  today (`git-parse.json`'s status part); upload/download with progress; Quick Open
  (`fuzzy.json`); Skills Manager and project skill injection.
- **Risks:** the editor is the biggest single item (scope it to "VS Code-lite": no LSP,
  no multi-cursor at first — Electron's Monaco has language workers only for
  JSON/CSS/HTML/TS/JS, so "no LSP" loses diagnostics for those five; acceptable, see §4.2).
- **Exit:** IDs pass; `fuzzy`, `git-parse` (status), `media-url` fixtures pass in Rust.

### Phase 5 — Web-dependent features (M, 3–4 weeks)

- **Goal:** the features that need a web engine or a heavy renderer.
- **IDs:** MEDIA-007…MEDIA-010; EDIT-012, EDIT-013, EDIT-015, EDIT-016; BROW-001, BROW-002.
- **Key work:** per §4: wry child webview for HTML previews and the in-app browser (with the
  `preview-links.json` navigation rules enforced in the navigation handler); Mermaid →
  SVG in-process with merman, drawn by GPUI `img()`; PDF via pdfium-render; video via the
  system player.
- **Risks:** webview z-order/focus/resizing inside a GPUI window, especially on Linux
  (WebKitGTK needs GTK; GPUI is not a GTK app — §4.1); bundle size from pdfium.
- **Exit:** IDs pass, or the fallback chosen in §4 is accepted by the user and recorded in
  FEATURES.md for that ID.

### Phase 6 — Cut-over (S, 1–2 weeks)

- **Goal:** the Rust app becomes "Agent Studio"; Electron is retired.
- **Work:** auto-update (§2.6); switch bundle id/name/WM_CLASS to the Electron values (the
  data dir is already shared, prefs already imported); final re-import prompt; release notes;
  move Electron sources to a `legacy/` branch or tag (no deletion of history); Windows
  decision (§5 D6).
- **Exit:** one full week of daily use with no regression reports; every non-dropped ID in
  §7 passed or has a user-accepted deviation noted in FEATURES.md.

---

## 4. Hard features — options and recommendation

Facts checked on 2026-12-26 (crates.io API for versions/licences, GitHub sources, Context7
docs for gpui-kit). Versions move fast in this ecosystem; re-check when a phase starts.

### 4.0 Licences: what we may reuse

| Code | Licence | Use in this MIT repo |
|---|---|---|
| `gpui` 0.3.0, `gpui_platform` 0.3.0 (crates.io; source now in its own repo [zed-industries/gpui](https://github.com/zed-industries/gpui), which has only `LICENSE-APACHE`) | Apache-2.0 | ✅ dependency (already pinned) |
| Zed app crates: `editor`, `markdown`, `markdown_preview`, `terminal`, `terminal_view`, `ui`, `theme`, `language`, `rope`, `text`, `multi_buffer`, `collab` ([zed/crates](https://github.com/zed-industries/zed/tree/main/crates), each `Cargo.toml`: `license = "GPL-3.0-or-later"`; repo root has `LICENSE-GPL` + `LICENSE-APACHE`) | GPL-3.0-or-later | ❌ **do not copy or depend on.** Linking or copying GPL code makes the distributed app a derivative work: the binary as a whole must ship under GPL-3 with source offered ([GPL FAQ](https://www.gnu.org/licenses/gpl-faq.html)). Our own files could stay MIT, but the app could no longer be distributed under MIT. Reading Zed's code to learn techniques is fine; re-typing it line by line is copying. |
| [gpui-component](https://github.com/longbridge/gpui-kit) 1.1.0 (repo now "gpui-kit"; pins `gpui = "=0.3.0"`) | Apache-2.0 | ✅ dependency candidate (editor, text view, lists, table, dock, diff) |
| [gpui-webview](https://github.com/longbridge/gpui-kit/tree/main/crates/webview) 1.1.0 (wry wrapper, "still experimental") | Apache-2.0 | ✅ candidate (Phase 5) |
| [wry](https://github.com/tauri-apps/wry) 0.58.2, [russh](https://github.com/Eugeny/russh) 0.67.1 + russh-sftp 4.0.0, [portable-pty](https://crates.io/crates/portable-pty) 0.9.0, pulldown-cmark 0.13, tree-sitter-highlight 0.27, syntect 5.3, resvg/usvg 0.51, [merman](https://docs.rs/crate/merman/latest) 0.14, [pdfium-render](https://crates.io/crates/pdfium-render) 0.9.8, rusty-leveldb 4.0, cargo-packager 0.11 | Apache-2.0 and/or MIT | ✅ |
| `mupdf` crate 0.8 | AGPL-3.0 | ❌ |
| GStreamer / FFmpeg libraries (via gstreamer-rs / ffmpeg-next) | LGPL (FFmpeg: LGPL or GPL by build) | ⚠️ possible with dynamic linking, but heavy; not recommended |

Add `cargo deny` with a licence allow-list (MIT, Apache-2.0, BSD, ISC, Zlib, Unicode, MPL-2.0)
to CI so a GPL crate cannot slip in transitively.

### 4.1 HTML live preview and in-app browser (MEDIA-007…MEDIA-009, EDIT-015, EDIT-016, BROW-001, BROW-002, LINK-003 "Open in app")

GPUI has no web engine. Options:

| Option | macOS | Linux | Notes |
|---|---|---|---|
| A. Child webview inside the GPUI window ([gpui-webview](https://github.com/longbridge/gpui-kit/blob/main/website/docs/webview.md) / wry `build_as_child`) | WKWebView, works | **X11/XWayland only** — GTK cannot embed into another toolkit's Wayland surface; GPUI picks one display server for the whole app, so the *whole app* would have to run on XWayland | With GPUI's normal backend the native view sits above everything (covers GPUI menus/popovers/tooltips) and cannot be clipped — bad for inline previews in a scrolling chat. The "gpui-fast" backend can composite overlays above it. |
| B. Separate top-level webview window (wry + its own window) | works | works on Wayland and X11 (own GTK window; needs `gtk::init` + pumping GTK events from a GPUI task) | No overlay/clipping problems; feels less integrated. |
| C. System browser (write temp file / serve a localhost URL) | works | works | Loses sandbox and in-app link rules (EDIT-016), but simplest. |
| D. CEF / Servo | heavy (CEF ≈ +200 MB) or immature | | Rejected. |

**Recommendation:**
- **EDIT-015/016 (HTML file preview):** option **B** — a preview window per file, wry with a
  custom protocol serving the project root (port of `media-protocol.ts` `resolveSite`, 403 above
  root) and a navigation handler implementing `preview-links.json` (external → OS, project file →
  open tab in main window, `#anchor` → allow). On macOS, embed it as a tab with option A later if
  wanted (tabs are full-pane, so the overlay limitation matters less).
- **MEDIA-007…009 (```html in chat):** no inline auto-rendering. Show the highlighted source with
  "Preview" (opens the option-B window with a `data:`-equivalent custom-protocol page, sandbox rules
  of MEDIA-009) and Copy. This is a deliberate deviation (†): inline guests in a virtual,
  scrolling list are exactly what option A cannot clip.
- **BROW-001/002 and LINK-003 "Open in app":** option **C** (system browser) by default; the
  in-app browser is low value next to a real browser. If the user wants it, reuse the option-B
  window with a small nav bar (BROW-002) — about 1 week.
- Gate all of it behind the `webview` crate/feature so Phase 1–4 builds don't need WebKitGTK.

### 4.2 Monaco editor and diff view (EDIT-006, EDIT-017, SKILL-005/006, TOOL-004)

| Option | Licence | Assessment |
|---|---|---|
| A. Zed `editor` crate | GPL-3.0-or-later | ❌ licence (§4.0), also pulls `language`, `multi_buffer`, `project`… |
| B. [gpui-component](https://github.com/longbridge/gpui-kit) `input` in code-editor mode: rope (ropey), tree-sitter highlighting, LSP hooks (diagnostics/completion/hover via lsp-types), README claims stable at 200K lines; it also has `highlighter` and `diff` modules | Apache-2.0 | ✅ best fit; same `gpui =0.3.0` pin as ours |
| C. Own editor on ropey + tree-sitter | MIT | 6–10 weeks just for a solid editor; only if B fails |

**Recommendation:** **B.** Spike it in Phase 4 week 1 against EDIT-006's acceptance test
(5 MB guard, undo per buffer, language from extension, save/dirty). Diff view (EDIT-017): try
gpui-component's `diff`; if it lacks side-by-side + hunk navigation, build it from two read-only
editor instances with a line-aligned diff from the `similar` crate (MIT/Apache) — ~1.5 weeks.
No LSP at first (Electron only has Monaco's built-in JSON/CSS/HTML/TS/JS workers); LSP is a
post-parity improvement. The Phase 1 composer (COMP-001) also uses B's multi-line input if
Milestone 1 adopts gpui-component (§5 D2); TOOL-004's inline chat diff stays a simple custom
element (LCS in `core`, fixture-tested).

### 4.3 Terminal (TERM-001…TERM-008) — dropped (D18)

The integrated terminal is not ported (dropped from the rewrite 2026-12-28, the user rarely uses
it). The only PTY in the Rust app is the hidden one the sign-in dialog runs `claude auth login`
in (ACCT-003, `portable-pty`, D11); no terminal emulator crate is planned.

### 4.4 Markdown rendering: selection, tables, streaming (CHAT-008…CHAT-012, CHAT-021, PERM-003, EDIT-014, SKILL-005)

GPUI 0.3 core has **no selectable text**; Zed's `markdown` crate implements selection but is GPL.

| Option | Assessment |
|---|---|
| A. gpui-component `TextView` (`markdown(...)`, `.selectable(true)`, parses with markdown-rs) | ✅ Apache-2.0; covers GFM + selection; unknown: streaming cost, cross-message selection, custom blocks (file links, images, code-block Copy, Mermaid placeholder) |
| B. Own renderer: pulldown-cmark (GFM via `Options`: tables, task lists, strikethrough) → `core` block model → GPUI elements with an own selection model (`ui::SelectableText`: hit-test via `TextLayout::index_for_position`, selection kept in model coordinates `(item, block, offset)`, painted as quads) | ✅ full control; ~2–3 weeks more than A |

**Recommendation:** Milestone 1 starts with a 2-day **bake-off**: render the `build-thread`
fixture and a 5 000-item synthetic thread with A; check streaming (one re-parse per chunk of the
last block only), selection across messages, and custom elements. If A passes, use it; otherwise
B (the spike already has the pulldown-cmark half). Either way the **parsing/block model lives in
`core`** so `file-refs.json`/`chat-media.json` rules are applied before rendering and stay
fixture-tested. Code highlighting: tree-sitter-highlight with a small grammar set (rust, ts/js,
json, python, bash, go, toml, yaml, md, html, css) — an improvement over Electron (none).
**Changed in M3:** the chat uses syntect (`studio_core::highlight`; pure Rust, no per-grammar C
builds, +1.2 MB); TextMate scopes map straight to a small token set coloured by `ui::theme`.
The Phase 4 code editor still gets its highlighting from gpui-component (tree-sitter).

### 4.5 Mermaid (MEDIA-010, EDIT-014 diagrams)

| Option | Assessment |
|---|---|
| A. Render in Node (engine side) with the mermaid package | ❌ not headless: mermaid needs a real DOM/layout (`getBBox`); [mermaid-cli](https://github.com/mermaid-js/mermaid-cli) and [mermaid-isomorphic](https://github.com/remcohaszing/mermaid-isomorphic) drive Chromium via Puppeteer/Playwright (+150 MB) |
| B. Pure-Rust renderer [merman](https://docs.rs/crate/merman/latest) 0.14 (MIT/Apache, aims for mermaid@11 parity, SVG/PNG output; very young — 0.x, updated daily) or [mermaid-rs-renderer](https://github.com/1jehuang/mermaid-rs-renderer) 0.3 (MIT) → SVG → GPUI `img()` (renders SVG in colour through resvg/usvg, which GPUI already depends on) | ✅ in-process, offline, fast; fidelity risk |
| C. Render inside a hidden webview (wry) and capture SVG | Works where the webview works; Linux Wayland caveats (§4.1) |
| D. Show source only | Fallback |

**Recommendation:** **B (merman)** behind a `core`-free `mermaid` module, debounced 150 ms, theme
light/dark, with **D** as the automatic fallback on any render error (that is also today's
behaviour for unparseable diagrams). Before committing, run it over a corpus of the diagram types
the agents actually produce (flowchart, sequence, class, state, gantt, ER) and compare to
mermaid@11 output; if fidelity is poor, use C on macOS + D on Linux.

### 4.6 PDF viewer (EDIT-013)

| Option | Assessment |
|---|---|
| A. [pdfium-render](https://crates.io/crates/pdfium-render) 0.9.8 (MIT/Apache) + a bundled pdfium shared library (prebuilt binaries, e.g. bblanchon/pdfium-binaries — not verified for licence; pdfium itself is BSD-3/Apache) | ✅ best quality; +~6 MB per platform; render visible pages to images off-thread, zoom, page nav |
| B. [hayro](https://docs.rs/crate/hayro/latest) 0.10 (pure Rust) | Self-described experimental, incomplete |
| C. mupdf | ❌ AGPL |
| D. Open in the system viewer (Preview / default app; remote files downloaded to temp) | Trivial fallback |

**Recommendation:** **A**, with "Open in default app" in the toolbar replacing Chromium's print
(print = system viewer). If schedule is tight, ship **D** first (†) — PDFs are rarely opened in
this app.

### 4.7 Video viewer (EDIT-012)

No GPUI video component exists. Options: gstreamer-rs (LGPL libs, big runtime dependency),
ffmpeg-next (LGPL/GPL libs), a webview `<video>` (§4.1 limits), or the system player.
**Recommendation:** **system player** (local: open the file; SSH: stream-download to temp with the
transfer indicator, then open) (†). Revisit only if the user asks — video is a rare file type here.

### 4.8 Other "hard in GPUI" items

| IDs | Problem | Recommendation |
|---|---|---|
| WIN-001, WIN-003 | Frameless window + drag region | GPUI client-side decorations (`WindowDecorations::Client`), `window.start_window_move()` on title-bar mouse-down, macOS transparent titlebar with native traffic lights. No webview flags needed. Phase 0. |
| WIN-012 | CSS container queries | Measure available width in a `canvas`/layout pass, drop Recent cards by the same thresholds (432/306/180 px) — a pure function in `core`, unit-tested. |
| ROSTER-009, BOARD-005, CHAR-002 | CSS keyframe animations, reduced motion | GPUI `with_animation` (repeat, easing) for breathe/bob/wiggle/hop and dot pulse; read the OS reduced-motion setting (macOS `accessibilityDisplayShouldReduceMotion`, Linux `org.gnome.desktop.interface enable-animations`) at start. Badge "fit" counting via `text_system().layout_line` widths. |
| THEME-003 | VS Code colour resolution | Pure port to `core::theme` + fixture generated from the TS resolver (§2.5). |
| FILE-001 | VS Code tree widgets | Own virtual tree on `uniform_list` (flattened visible rows, chain compression in `core`, lazy load). gpui-component's virtual list/tree can replace it if adopted. |
| PERM-003, SKILL-005, EDIT-014 | Rich markdown | Same native markdown view as §4.4 (EDIT-014 adds Mermaid via §4.5, links inert, images via media rules). |

### 4.9 Reading Electron's localStorage (for §2.4 fallback)

[rusty-leveldb](https://github.com/dermesser/leveldb-rs) 4.0 (MIT, snappy supported) can read
the Chromium LevelDB. Format (from Chromium's
[`cached_storage_area.cc`](https://chromium.googlesource.com/chromium/src/+/main/third_party/blink/renderer/modules/storage/cached_storage_area.cc)
`StorageFormat {UTF16 = 0, Latin1 = 1}` and the older
[`local_storage_context_mojo.cc`](https://chromium.googlesource.com/chromium/src/+/72.0.3626.96/content/browser/dom_storage/local_storage_context_mojo.cc)):
key = `"_" + origin + "\x00" + <format byte> + key`, value = `<format byte> + bytes`
(0x00 → UTF-16LE, 0x01 → Latin-1); plus `META:<origin>` and `VERSION` entries. The packaged
origin is `file://`. Copy the folder first (LevelDB `LOCK`). Pin this with a fixture made from a
real profile. This is why the Electron-side JSON export (§2.4 step 1) is preferred.

### 4.10 Packaging tools

[cargo-packager](https://github.com/crabnebula-dev/cargo-packager) 0.11 (Apache/MIT) builds
`.app`/DMG/deb/AppImage, supports a macOS signing identity and notarisation (Apple ID or
notarytool profile), and has `cargo-packager-updater` (own endpoint + signature key) — use it for
both bundling and Phase 6 updates. Zed runs its own update server; not needed here (GitHub
Releases is enough). Alternative: cargo-bundle 0.12 (no updater).

### 4.11 SSH (Phase 3)

*First written 2026-12-26 (russh recommended). Re-checked 2026-12-30 with scratch experiments
on this Mac (OpenSSH_9.9p2 client and an unprivileged `/usr/sbin/sshd` on 127.0.0.1); the
recommendation changed to the system OpenSSH client — D25.*

| | A. System OpenSSH (`ssh` + ControlMaster) | B. [russh](https://github.com/warp-tech/russh) 0.67.1 + russh-sftp 4.0 | C. libssh2 (`ssh2` crate 0.9.7) |
|---|---|---|---|
| `~/.ssh/config`, aliases, ProxyJump / ProxyCommand | ✅ all, as in the terminal | ◐ `russh-config` parses a subset and runs ProxyCommand; ProxyJump by hand (direct-tcpip) | ❌ none (`ssh2-config` is a separate parser) |
| ssh-agent, FIDO keys, certificates, 1Password / Secretive agents (`IdentityAgent`) | ✅ | ◐ agent and certificates yes; `IdentityAgent` only if we parse it; no FIDO | ◐ agent yes, FIDO no |
| known_hosts | ✅ the user's own (`~/.ssh/known_hosts`, hashed entries, `@cert-authority`, `@revoked`) | ✅ reads OpenSSH's file (tried: accepted a key OpenSSH wrote); we write new keys ourselves | ✅ OpenSSH format |
| Unix-socket forward to the daemon | ✅ `-O forward -L local.sock:remote.sock` over the master, or `-W remote.sock` (both tried, UTF-8 payload round-trips) → `engine_client::Client` unchanged | ✅ `channel_open_direct_streamlocal` (tried) — the channel is async, so a socketpair bridge into our blocking client | ◐ not checked (no scratch build: C option ruled out on the other rows) |
| Password / passphrase / new-host prompts | via `SSH_ASKPASS` = the app binary (OpenSSH ≥ 8.4 `SSH_ASKPASS_REQUIRE=force`) | in-process | in-process |
| Runtime model | blocking processes — fits our std-thread crates | async: needs a tokio runtime in the app | blocking |
| Binary size, dependencies | +0 MB, no crate | scratch client with tokio + russh-sftp: 5.7 MB release (≈ +5 MB); ~200 crates, all MIT / Apache / BSD-3 / ISC (no GPL), incl. the C library `aws-lc-sys` (or `ring`) — a C cross-compiler for the Linux arm64 build | +~1 MB plus OpenSSL on Linux; C build |
| Windows later | ◐ Windows' OpenSSH has no ControlMaster (one process per channel instead) | ✅ | ✅ |
| Maintenance | OpenSSH itself | active, one main maintainer, 0.x with breaking API changes between releases (e.g. `check_server_key` now takes a key-or-certificate) | binding updated less often than russh |
| Speed | exec over the master 10 ms (measured) | in-process | in-process |

The engine has no file calls (ENGINE-PROTOCOL §3), so remote file reads (images, git, the
folder picker) go over SSH either way: with A as capped `exec` (`stat`, `cat`, `find -print0`,
`git`), with B through SFTP. Electron's SFTP use is the engine upload (A: piped into `cat`) and
file reads.

**Recommendation: A**, with B as the fallback if A misbehaves somewhere (the transport sits
behind one `host::ssh` interface so it can be swapped). A gives everything the user's terminal
has (config, ProxyJump, agents, known_hosts) for no binary size and no new crate, keeps the
engine client unchanged, and is the reference implementation; its costs are an askpass helper
(~1 d), mapping ssh's stderr to messages, and no Windows ControlMaster (Windows stays on
Electron, D6).

### Summary of recommendations

| Feature | Recommendation | Parity |
|---|---|---|
| HTML file preview (EDIT-015/016) | wry webview in a separate window, custom protocol + link rules | full behaviour, different placement |
| ```html in chat (MEDIA-007…009) | source + "Preview" button → webview window | † no inline auto-render |
| In-app browser (BROW-001/002, LINK-003) | system browser; optional webview window later | † |
| Code editor + diff (EDIT-006/017) | gpui-component editor (Apache-2.0); diff from it or two editors + `similar` | full (no LSP, as today minus Monaco's 5 workers) |
| Markdown (CHAT-008 etc.) | bake-off in M1: gpui-component TextView vs own pulldown-cmark + selection | full (+ code highlighting) |
| Mermaid (MEDIA-010) | merman → SVG → `img()`, source fallback | full if fidelity OK |
| PDF (EDIT-013) | pdfium-render + bundled pdfium; system viewer as fallback | full / † |
| Video (EDIT-012) | system player | † |
| Zed code | do not reuse (GPL-3.0-or-later); GPUI itself is Apache-2.0 | — |

---

## 5. Risks and open decisions

### Risks

| Risk | Mitigation |
|---|---|
| GPUI churn: 0.x, moved to its own repo, breaking releases; gpui-component pins an exact gpui | Pin exact versions (`=0.3.0`), upgrade deliberately once per phase, keep GPUI usage behind `ui` widgets. |
| Two apps share one daemon; different engine builds retire each other's daemon | Same-commit releases; dev builds use the installed engine by default (§2.8). |
| Selectable text + virtual list + streaming is harder than it looks | M1 tackles it first, with a bench; bake-off decides library vs own (§4.4). |
| Editor scope creep (Phase 4) | "VS Code-lite" scope, gpui-component editor, LSP explicitly post-parity. |
| Linux webview needs X11/GTK | Separate webview window (§4.1), `webview` feature optional. |
| Size estimate (~30 weeks) slips | Daily-driver point after P3-M4 (~19 weeks on the plan's original scale) delivers most value; Phases 4–5 can overlap with Electron for files/terminal. |

### Decisions (D1–D6 decided by the user on 2026-12-26, D7–D9 on 2026-12-27, D10–D19 on 2026-12-28, D20–D22 on 2026-12-29, D23–D31 on 2026-12-30)

| # | Decision | Recommendation | Status |
|---|---|---|---|
| D1 | Inline ```html previews in chat and the in-app browser: accept the fallbacks in §4.1 (source + Preview window; system browser)? | **Yes.** Saves ~2–3 weeks and avoids the worst GPUI/webview problems; revisit after cut-over. | **Decided (2026-12-26): yes** — html blocks in chat = source + Preview window; in-app browser → system browser. |
| D2 | Depend on gpui-component (Apache-2.0, large, exact gpui pin) for editor, text view, lists, or write our own widgets? | **Use it**, decided concretely by the M1 bake-off. It is the only permissive source of a code editor and selectable markdown for GPUI. | **Decided (2026-12-26): use gpui-component** (approved as a dependency, exact version compatible with gpui 0.3.0); the M1 bake-off still runs and its result is recorded in `app-rs/docs/m1-bakeoff.md`. **M1 bake-off result:** the chat thread uses our own renderer (`core` block model + `ui::SelectableText`), because gpui-component's `TextView` drops a selection as soon as its rows scroll out of a virtual list and only accepts markdown text; gpui-component remains the choice for the composer, editor, diff, lists and dialogs. |
| D3 | Node for the engine: bundle a pinned Node runtime in the app (+~45 MB compressed) or require a system Node ≥ 18? | **Bundle** (today Electron *is* the Node; requiring Node would be a regression for users). | **Decided (2026-12-26): bundle Node.** |
| D4 | macOS signing: keep the self-signed certificate (as Electron does today) or buy an Apple Developer ID ($99/year) for notarisation, which makes downloads open without Gatekeeper warnings and makes auto-update smooth? | **Keep self-signed** until cut-over; decide on Developer ID at Phase 6 (costs money → your call). | **Decided (2026-12-26): self-signed until cut-over.** |
| D5 | Video and PDF: system viewer instead of in-app (†)? | **PDF in-app with pdfium; video → system player.** | **Decided (2026-12-26): PDF in-app (pdfium), video → system player.** |
| D6 | Windows: the Electron app has a Windows build today. Drop Windows, keep shipping the Electron Windows build, or port later (GPUI has a Windows backend)? | **Keep the Electron Windows build frozen** through cut-over, decide afterwards. | **Decided (2026-12-26): keep the Electron Windows build frozen.** |
| D7 | Chat code highlighting: syntect instead of tree-sitter, and keep highlighting in chat code blocks although Electron has none (CHAT-009)? | **Yes to both** (pure Rust, no C toolchain, +1.2 MB). | **Decided (2026-12-27): syntect approved; highlighting in chat code blocks is the intended behaviour** (ACCEPTANCE/FEATURES CHAT-009 updated). |
| D8 | https chat images (MEDIA-001): keep fetching through the system `curl` (M4) or add a Rust TLS client now (ureq + rustls, ~1.5–2.5 MB and a C-compiled crypto crate)? | **Keep `curl` until Phase 3**; revisit when the SSH crate (russh) brings a crypto crate anyway. | **Decided (2026-12-27): keep the system `curl` until Phase 3; no TLS crate now.** Revisit together with russh. |
| D9 | The four M5 differences from Electron (`app-rs/docs/m5-acceptance.md` "Differences"): (1) the loading overlay also covers a `/resume` replay; (2) its 12 s cap counts from when it appeared (Electron restarts the cap on every change); (3) "Regenerate title" that yields no title shows a warning toast (Electron is silent); (4) menus (link menu, session menu) are drawn by the app, not native. | **Accept all four** as the Rust app's intended behaviour. | **Decided (2026-12-27): all four accepted as intended** (FEATURES/ACCEPTANCE CHAT-004, WIN-014, SESS-006, SESS-008 updated). |
| D10 | Phase 2 needs the user's Electron data (characters and their agent links, pins, tags, captures) — Electron keeps it in Chromium's localStorage only. How should the Rust app get it: (a) the §2.4 plan — a small additive Electron change that writes `<userData>/electron-export.json`, or (b) read Chromium's LevelDB directly (`rusty-leveldb`, MIT, named in §4.9), read-only from a temp copy? Until then (P2-M1) agents without a character get an **interim face** derived from the agent id (FNV-1a, not saved), so the Team section lists them. | **(a) first, (b) as fallback**, both in P2-M2: (a) is robust and needs no format knowledge; (b) covers a user who never runs the exporting Electron build. | **Decided (2026-12-28): (a) first, (b) as fallback.** A small Electron change writes the renderer's persisted stores that Phase 2 needs to a JSON file in Electron's userData dir (format in [ELECTRON-DATA.md](ELECTRON-DATA.md)); without that file the Rust app reads Chromium's localStorage LevelDB from a temp copy. `rusty-leveldb` (MIT) approved for the fallback. |
| D11 | ACCT-003 (sign-in) runs `claude auth login` in an embedded terminal; the terminal is Phase 4. For P2-M5: (a) a minimal PTY pane now (`portable-pty`, MIT, planned for Phase 4 anyway; output as plain text + the code field), or (b) open the login in the system terminal app (Terminal.app / `x-terminal-emulator`) with the code pasted there? | **(a)**: keeps the code field and the flow inside the app; the PTY crate is needed in Phase 4 regardless. | **Decided (2026-12-28): (a)** — a minimal terminal pane on `portable-pty` (approved) is built in P2-M5, not before. |
| D12 | P2-M1's avatar animation costs ~8 % of a core while something runs, also with the window in the background. | Pause it while the window is not focused (or hidden / occluded where the OS says so). | **Decided (2026-12-28): pause in the background**, built in P2-M2 with CPU measured before / after (`app-rs/docs/p2-m2-acceptance.md`). |
| D13 | P2-M1 differences: (1) the roster header keeps Phase 1's "+ New" and omits "Open the board" (ROSTER-002) until the board exists; (2) the avatar's "alert" wiggle is a sideways shake (GPUI can't rotate images). | Accept both. | **Decided (2026-12-28): both accepted** — "+ New" stays and "Open the board" comes with P2-M4; the shake is the intended look. |
| D14 | P2-M2 differences (`app-rs/docs/p2-m2-acceptance.md` "Differences"): (1) the gear sits in the title bar (menu opens below it) until the activity bar; (2) the gear menu shows later-milestone items disabled, plus the Rust-only "Re-import from Agent Studio (Electron)"; (3) About shows "0.1.0 (Rust app)"; (4) the import merges, so a character deleted in Electron after an import stays in the Rust app. | Accept all four. | **Decided (2026-12-28): all four accepted** — the gear moves to the activity bar in P2-M4. The Electron export commit (9ac1c9c) goes into a separate Electron PR later, together with the agent export/import PR. |
| D15 | P2-M3 differences (`app-rs/docs/p2-m3-acceptance.md` "Differences"): (1) the task-update card's reply fold height is estimated from the text, not measured (borderline replies may fold differently); (2) the controller badge also sits on roster rows; (3) each relay call answered writes `[studio] <tool> from <sid>: ok\|error` to the app log; (4) two relay fixes: a failed session watch no longer leaks "being delivered to", and a clip never cuts an emoji in half. | Accept all four. | **Decided (2026-12-28): all four accepted.** Electron still has both relay bugs of (4) (`deliver` leaks the session on a failed watch; JS clips can split a surrogate pair). |
| D16 | P2-M4 differences (`app-rs/docs/p2-m4-acceptance.md` "Differences"): (1) pin tiles without a character show the session title; (2) macOS uses the native traffic lights inside the frameless title bar, Linux keeps the system frame; (3) the Electron import unions pins and unread; (4) remote pins stay cached with offline tiles; (5) the fuzzy highlight uses correct character offsets; (6) capture-badge fit uses the computed column width. | Accept all six. | **Decided (2026-12-28): all six accepted** — (2) Linux keeps the system frame until its first real run, then gets client-side decorations; (4) until Phase 3 brings SSH; (5) Electron's Quick Open ranking quirk is kept and revisited with NAV-010 in Phase 4. |
| D17 | P2-M5 differences (`app-rs/docs/p2-m5-acceptance.md` "Differences"): (1) the sign-in terminal is a minimal plain-text pane, not xterm.js; (2) the login command is typed after the shell has drawn its prompt (2 s at the latest); (3) the sign-in dialog blocks the app shortcuts (Mod+Shift+P, Mod+E, Mod+Space); (4) an unparseable reset time shows no "Resets …" line; (5) emails are shortened by characters, not UTF-16 units. | Accept all five. | **Decided (2026-12-28): all five accepted** — (1) superseded by D19 (no visible terminal at all). |
| D18 | Scope cut (user, 2026-12-28): features the user rarely uses are not ported. | Drop them; keep their IDs marked "DROPPED (not ported)". | **Decided (2026-12-28): dropped from the rewrite** — the integrated terminal TERM-001…TERM-008 and the status bar's Graph / Terminal buttons STATUS-003 (the only PTY left is the hidden one of the sign-in dialog), Source Control and the Git Graph GIT-001…GIT-006, GIT-008…GIT-010. Kept: GIT-007 (branch in the status bar), GIT-011 / GIT-012 (a session's branch / worktree, remote URL), TOOL-005 (tool output in chat). Phase 4 shrinks from 7–8 to 5–6 weeks (§3); §4.3's terminal plan and the alacritty_terminal option are gone. |
| D19 | Sign-in without a visible terminal (user, 2026-12-28), including when a login expires. | The login command still runs in the hidden PTY; the dialog shows only "Open sign-in page", the code field, status lines and Start again / Done, with the raw output behind a collapsed "Details"; an expired login shows a card in that chat with "Sign in" and, afterwards, "Retry". | **Decided (2026-12-28)** — built on `feat/app-rs-p2-m6` (`app-rs/docs/p2-m6-acceptance.md`, "Sign-in without a terminal"). |
| D20 | P2-M6 differences (`app-rs/docs/p2-m6-acceptance.md` "Differences"): (1) a third theme choice "System (Light / Dark Modern)", stored as `"system"`, following the OS appearance live; (2) the Electron import takes the theme only while the Rust app has none; (3) Light Modern's secondary text is dimmer (one "dim" colour, 75 % of the foreground, where Electron dims some labels with CSS opacity); (4) each notification has its own tag carrying the session id, so a click on one left over from an earlier run still opens its session; (5) no Linux launcher badge yet. | Accept all five. | **Decided (2026-12-29): all five accepted** — (5) until a D-Bus crate is needed anyway (Phase 3/4), then ask. (The palette icon, the expired-login card and the terminal-free sign-in were asked for by the user: D19.) |
| D21 | Scope cut (user, 2026-12-29): tags are dropped from the rewrite — the user doesn't use them. | Drop session tags and their colours; keep ticket patterns and capture badges (they classify a session's links, not tags). | **Decided (2026-12-29): dropped** — TAG-001…TAG-004 (tag a session, built-in tags, manage custom tags, tag display) and THEME-004 (tag colour palette), marked "DROPPED (not ported)" like D18. No Tag ▸ in the session menu, no title-bar tag button, no gear "Tags" item, no tag icon on cards, no board search by tag name, no tags store; the Electron import ignores tags (the global tag list and each session's tag). Kept: TAG-005, TAG-006, LINK-001…LINK-005, GIT-011, GIT-012. P2-M7 shrinks from 15 (+3) IDs / 5 d to 10 (+3) / 3–4 d; Phase 2 from 109 to 104 IDs. |
| D22 | P2-M7 differences (`app-rs/docs/p2-m7-acceptance.md` "Differences"): (1) links are rescanned at most once a second while a turn streams (and once when it ends); (2) the Electron import merges ticket patterns (Electron's replace the same id, new ones are added) and captures (only for sessions the Rust app has none for); (3) patterns use the `fancy-regex` dialect, not JavaScript's; (4) the pattern kind is a PR / Ticket toggle, not a select; (5) browser detection stays Electron's (binaries on PATH, so macOS usually lists only "System default"); (6) git info is probed when the board opens (then every minute while it is open), not per mounted row. | Accept all six. | **Decided (2026-12-29): all six accepted** — (5) macOS app detection (`open -a`) was offered, not requested; it stays out unless asked for. |
| D23 | P2-M8 differences (`app-rs/docs/p2-m8-acceptance.md` "Differences"): (1) Copy to host is disabled until Phase 3 ("Remote hosts come with Phase 3" on the menu items and Agent settings' button; Electron shows it enabled and refuses inside the dialog); (2) import's account picker has no "Add account…" (accounts are added from New agent / Agent settings); (3) the export time is relative ("exported 5m ago"), not the locale date and time (no time-zone crate); (4) the save dialog opens at the home folder (gpui's save dialog needs a folder; Electron's opens at the last folder used). The Team header's new "…" button needed no decision. | Accept all four. | **Decided (2026-12-30): all four accepted** — (1) until Phase 3 brings SSH; (2) easy to add if wanted. |
| D24 | Window probes and the testing workflow (user, 2026-12-30): every probe opened a real app window that came to the front, and tasks ran all 14 probes several times per milestone, so the window kept popping up over the user's work. | Probe windows open without activating the app or taking focus and go behind every other window; inside the app a probe window counts as focused (simulated focus), so no check is weakened. One runner script; run only the area's probes while working and the full set once before reporting. | **Decided (2026-12-30)** — `app-rs/crates/app/src/quiet.rs` (probe builds only; the normal app is unchanged) and `host::quiet` (macOS `orderBack`); a notification click in a probe counts the activation request without performing it. `app-rs/scripts/probes.sh` runs given probes or `all` (+ `load`), one summary line each, reruns a failure once (FLAKY if it then passes), exits non-zero on failure, and on macOS fails a probe whose app ever became frontmost. README "Testing workflow"; §3 Phase 2 milestone conventions. |
| D25 | Phase 3's SSH layer: (a) the system OpenSSH client with one ControlMaster per host, (b) russh (pure Rust, async, +~5 MB, ~200 permissive crates incl. a C crypto library), (c) libssh2 bindings. | **(a)** — the user's `~/.ssh/config`, ProxyJump, agents and known_hosts work as in the terminal, +0 MB, no new crate, the engine client stays unchanged (§4.11, both forwards tried). (b) stays the fallback behind the same interface. | **Decided (2026-12-30): (a)** — the system `ssh` (OpenSSH) with one shared ControlMaster connection per host; russh only as a fallback behind the same `host::ssh` interface. |
| D26 | https chat images (D8 said revisit with the SSH crate): keep the system `curl`, or add a Rust TLS client (ureq + rustls)? | **Keep `curl`** if D25 = (a): no crypto crate arrives with SSH, so the reason to switch is gone. If D25 = (b), ureq + rustls on russh's `aws-lc-rs` adds ~1–2 MB — then switch. | **Decided (2026-12-30): keep `curl`.** |
| D27 | Saved hosts, passwords and host keys next to Electron. Electron keeps `remote-hosts.json` (host, port, user, key path, password encrypted with Electron's own keychain key) and checks **no** host keys. | Import Electron's hosts once at the first start and from the gear's "Re-import from Agent Studio (Electron)" (as D10), merging; passwords are **not** carried (Electron's key is Electron's) — the first connect asks, and a saved password goes to the macOS Keychain through the `security` tool (Linux: `secret-tool` when installed, else not saved). Host keys: OpenSSH's known_hosts (the user's, shared with the terminal); an unknown key asks with its fingerprint, a changed key refuses. This is new behaviour (Electron accepts any key). | **Decided (2026-12-30): as recommended** — Electron's saved hosts imported once plus a "Re-import" item; passwords asked on first connect and saved to the macOS Keychain; host keys through known_hosts (a new host's fingerprint is confirmed, a changed key is refused). |
| D28 | Testing SSH without real machines. | A throw-away unprivileged `sshd` on 127.0.0.1 per test (tried on this Mac: key login, exec, both socket forwards, a `ForceCommand` wrapper giving a temp HOME so `~/.agent-studio-server` lands in a temp folder); the Linux CI job installs `openssh-server`. Client always with a temp config / key / known_hosts and no agent; the natives cache pre-seeded with the fake `claude` (no `npm pack`, no network). Never the user's hosts, `~/.ssh` or agent. Password login and agent-vm1 are checked by the user by hand at the end. Not Docker, not an in-process russh server (it wouldn't test OpenSSH's behaviour). | **Decided (2026-12-30): tests use a throw-away local `sshd` only.** |
| D29 | "Remove Agent Studio from this host" (offered in Phase 2, not decided). | **Yes, in P3-M5** (~0.5 d): in the Remote Hosts dialog and a board column's "…" menu; a confirmation; stops the host's daemons (`pkill -f .agent-studio-server/`) and deletes `~/.agent-studio-server`, then forgets the host. Agents and session history (`~/.agent-studio`) stay unless the user ticks "Also delete agents and session history on <host>". | **Decided (2026-12-30): yes, in P3-M5.** |
| D30 | The Linux run (open since Phase 1) — inside Phase 3 as P3-M6, or later? | **P3-M6**, after the daily-driver point (M4) so it doesn't delay it; the Linux launcher badge comes with it through the `gdbus` tool (no D-Bus crate; D20 (5)). | **Decided (2026-12-30): P3-M6**, with the `gdbus` badge. |
| D31 | P3-M1 differences (`app-rs/docs/p3-m1-acceptance.md` "Differences" 1–6): (1) Username and Port may stay empty for an `~/.ssh/config` alias (the config's User / Port apply); (2) host keys are checked (a new key asks with its fingerprint, a changed key is refused — D27); (3) the host key is `user@host:port` for a non-22 port (port-22 hosts keep Electron's `user@host`); (4) a Cancel on an ssh question ends that connect; (5) the Connect dialog lists the saved hosts as chips and shows ssh's output behind "Details" under an error; (6) the status bar shows an item per SSH host. | Accept all six; revisit (6) in P3-M2 once the Remote Hosts dialog exists. | **Decided (2026-12-30): all six accepted** — (6) revisited in P3-M2: replaced by one summary item that opens the Remote Hosts dialog (`app-rs/docs/p3-m2-acceptance.md` "Differences"). |

---

## 6. Milestone 1 brief (ready to run)

**Task: "M1 — crate split, selectable markdown thread, incremental thread model"**
(first slice of Phase 1, together with the parts of Phase 0 it needs; ~2.5 weeks).
Base: `feat/gpui-spike` (or `main` once the spike and docs are merged). Branch:
`feat/app-rs-m1`. No engine changes; Electron app untouched.

**Scope**
1. **Crate split.** Create `app-rs/crates/core` (no gpui, no IO; `serde`, `serde_json`
   only) and `app-rs/crates/ui` (gpui widgets). Move `engine_client/src/thread.rs`'s pure
   parts (thread items, `buildThread` port, `recapOf`, `modelLabel`) into
   `core::thread` and re-export from `engine_client` so existing tests keep passing.
2. **Incremental thread model.** `core::thread::ThreadModel { items, … }` with
   `apply(&mut self, ev: &Value) -> Delta` where `Delta { removed: Range<usize>, inserted: usize }`
   (items replaced at the tail while streaming). `build_thread(events)` becomes
   `fold(apply)`. The app's thread list uses `ListState::splice` with the delta instead of
   rebuilding.
3. **Markdown block model.** `core::markdown::parse(text) -> Vec<Block>` (pulldown-cmark with
   GFM options: tables, task lists, strikethrough, autolinks; raw HTML shown as text like
   today) and `reparse_tail(prev, text)` that re-parses only from the last block boundary
   while streaming. Inline runs carry styles and link targets. File-path detection from
   `fixtures/file-refs.json` (CHAT-011/012) applied in `core`.
4. **Bake-off (2 days, first).** gpui-component `TextView` markdown with `.selectable(true)`
   vs. own `ui::SelectableText`. Criteria: selection across several messages and across
   rows that scroll out of view; copy as plain text; 60 fps streaming into a 5 000-item
   thread; custom elements (code block with Copy, file link, image placeholder). Write the
   result and the choice into `app-rs/docs/m1-bakeoff.md` and **stop and ask** before adding
   gpui-component as a dependency (new dependency → user approval).
5. **Rendering.** Headings, paragraphs, emphasis, inline code, lists (nested, ordered, task),
   blockquotes, tables, horizontal rules, code blocks with Copy (no highlighting yet — that
   is M3), web links opening in the system browser (CHAT-010), file links (click → log/route
   stub until Phase 4), user bubbles (CHAT-007), thinking blocks collapsed (CHAT-013),
   interrupted/error rows (CHAT-015/016), model notices (CHAT-017).
6. **Selection & copy.** Drag to select across blocks/messages, Cmd/Ctrl+C, Cmd/Ctrl+A in the
   thread, the CHAT-021 popover with **Copy** (Mention comes in M2 with the composer).
7. **Auto-scroll** (CHAT-019): stick to bottom while streaming unless the user scrolled up;
   "jump to bottom" button.

**Files**
- New: `app-rs/crates/core/{Cargo.toml,src/lib.rs,src/thread.rs,src/markdown.rs,src/file_refs.rs}`,
  `app-rs/crates/core/tests/fixtures.rs`, `app-rs/crates/ui/{Cargo.toml,src/lib.rs,src/selectable_text.rs,src/markdown_view.rs}`,
  `app-rs/docs/m1-bakeoff.md`.
- Changed: `app-rs/Cargo.toml` (members), `app-rs/crates/engine_client/src/{thread.rs,lib.rs}`,
  `app-rs/crates/app/src/{workspace.rs,markdown.rs (removed → ui)}`, `app-rs/README.md`.

**Tests**
- `core/tests/fixtures.rs`: every `build-thread.json` case through `build_thread` **and**
  through event-by-event `apply` (must be equal; also after every prefix of the events);
  `file-refs.json` cases.
- `core` unit tests: markdown blocks for a GFM sample (table, task list, nested list, code
  fence, autolink); `reparse_tail` equals full `parse` for every prefix of 20 streamed samples.
- `engine_client` contract tests unchanged and passing.
- A bench (`cargo bench` or an ignored test with timing output): apply 5 000 events + render
  model; record numbers in README.
- `npm test` still passes (fixtures untouched unless a TS change is made too).

**Done when**
- `cargo test --workspace` and `npm test` pass; `cargo clippy -D warnings` clean.
- `--sandbox --demo` shows a seeded thread with a table, task list, nested list, code block and
  file link; text can be selected across two messages and pasted elsewhere; Copy on a code
  block works; streaming a long reply stays smooth and only the tail re-renders
  (`AGENT_STUDIO_DEBUG=1` logs delta sizes).
- ACCEPTANCE.md tests pass for CHAT-007, CHAT-008 (except images/highlighting), CHAT-010,
  CHAT-013, CHAT-015, CHAT-016, CHAT-017, CHAT-019, CHAT-021 (Copy part); results listed in the
  PR description.
- Screenshot via the `screenshot` feature committed to `app-rs/docs/`.
- Pushed on `feat/app-rs-m1`; no PR unless the user asks.

---

## 7. Feature → phase map

Every feature ID in [FEATURES.md](FEATURES.md) appears exactly once below (checked by
`tests/unit/docs.test.mjs`). `X-001…X-005` means the whole range. Columns P0–P6 are the
phases of §3; "Dropped" are the 28 IDs not ported (5 decided 2026-12-25, 18 in D18, 5 in D21). Nothing is deferred beyond Phase 5: the
features that may end up as a fallback instead of full parity are marked † (decided in §4,
recorded in FEATURES.md when chosen).

| Area | P0 | P1 | P2 | P3 | P4 | P5 | Dropped |
|---|---|---|---|---|---|---|---|
| WIN | WIN-001…WIN-003, WIN-015…WIN-017, WIN-019 | WIN-005, WIN-006, WIN-013, WIN-014 | WIN-004, WIN-007, WIN-008, WIN-010…WIN-012 | | WIN-009, WIN-018 | | |
| NAV | NAV-001 | | NAV-002, NAV-004, NAV-007, NAV-009, NAV-011…NAV-014, NAV-017, NAV-018 | | NAV-003, NAV-005, NAV-006, NAV-008, NAV-010, NAV-015, NAV-016 | | |
| UI | UI-007 | UI-001…UI-005 | UI-006 | | UI-008, UI-009 | | |
| THEME | THEME-002, THEME-003 | | THEME-001 | | | | THEME-004 |
| PREF | PREF-001, PREF-005 | | PREF-002…PREF-004 | | | | |
| NOTIF | | | NOTIF-001…NOTIF-005 | | | | |
| STATUS | | | STATUS-001, STATUS-004…STATUS-006 | | STATUS-002, STATUS-007 | | STATUS-003 |
| SESS | | SESS-001, SESS-002, SESS-004, SESS-007…SESS-009, SESS-011, SESS-012 | SESS-006, SESS-010, SESS-013, SESS-014 | | | | SESS-003, SESS-005 |
| ROSTER | | | ROSTER-001…ROSTER-014 | | | | ROSTER-015, ROSTER-016 |
| BOARD | | | BOARD-001…BOARD-013 | | | | |
| TAG | | | TAG-005, TAG-006 | | | | TAG-001…TAG-004 |
| AGENT | | | AGENT-001…AGENT-010 | | | | |
| CHAR | | | CHAR-001…CHAR-007 | | | | |
| ACCT | | | ACCT-001…ACCT-007 | | | | |
| LINK | | | LINK-001…LINK-005 | | | | |
| CHAT | | CHAT-001…CHAT-022 | CHAT-023 | | | | |
| MEDIA | | MEDIA-001…MEDIA-006 | | | | MEDIA-007…MEDIA-010 † | |
| TOOL | | TOOL-001…TOOL-006 | | | | | |
| PERM | | PERM-001…PERM-005 | PERM-006 | | | | |
| COMP | | COMP-001…COMP-009 | | | | | |
| CMD | | CMD-001…CMD-007 | | | | | |
| MODEL | | MODEL-001…MODEL-005 | | | | | |
| MCP | | | | | MCP-001…MCP-008 | | |
| STUDIO | | | STUDIO-001…STUDIO-008 | | | | |
| PROJ | | | | | PROJ-001…PROJ-005, PROJ-007 | | PROJ-006 |
| FILE | | | | | FILE-001…FILE-015 | | |
| EDIT | | | | | EDIT-001…EDIT-011, EDIT-014, EDIT-017, EDIT-018 | EDIT-012 †, EDIT-013 †, EDIT-015 †, EDIT-016 † | |
| GIT | | | GIT-011, GIT-012 | | GIT-007 | | GIT-001…GIT-006, GIT-008…GIT-010 |
| TERM | | | | | | | TERM-001…TERM-008 |
| BROW | | BROW-003 | | | | BROW-001 †, BROW-002 † | |
| SSH | | | | SSH-001…SSH-012 | | | |
| SKILL | | | | | SKILL-001…SKILL-013 | | |

Phase 6 owns no feature IDs (cut-over work only).

Counts: P0 13 · P1 78 · P2 104 · P3 12 · P4 70 · P5 10 · Dropped 28 → 287 + 28 = 315.

Interim behaviour of features whose full version comes later: LINK-003 "Open in app" →
system browser until P5; PERM-003 "Open in tab" uses the native markdown view from P1;
MEDIA-007/010 fences show source (+ "Open in browser" for html) from P1 until P5.
