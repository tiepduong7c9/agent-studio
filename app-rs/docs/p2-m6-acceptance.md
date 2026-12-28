# P2-M6 — ACCEPTANCE.md results (notifications, dock badge, theme, pruning)

Checked on 2026-12-28, macOS arm64, `--sandbox --demo` (fake Claude adapter,
throwaway daemon, the real-shape seed). Plan: [PLAN.md §3,
P2-M6](../../docs/rewrite/PLAN.md). **No engine change, no new crate.**

## How notifications work (and what was checked for real)

- **Delivery is gpui's own API.** gpui 0.3 has
  `App::show_system_notification` / `dismiss_system_notification` /
  `on_system_notification_response`. On macOS it is
  **UNUserNotificationCenter** (a worker thread owns the centre; the
  authorisation prompt comes with the first notification); on Linux it is the
  freedesktop notification service over D-Bus, implemented inside gpui (no
  crate of ours). So neither `notify-rust` nor `mac-notification-sys` nor
  `osascript` is needed.
- **The dock badge** is `NSApplication.dockTile.setBadgeLabel` through
  `objc2-app-kit` 0.3.2 — the version gpui's macOS platform already links; the
  lockfile gained three dependency edges and no crate (`host::badge`). Linux:
  no launcher badge yet (Electron uses the Unity launcher API over D-Bus;
  that would need a D-Bus crate — not added).
- **macOS needs the app bundle.** gpui turns notifications off when the
  process has no bundle id (a plain `cargo run` binary): it logs
  "system notifications disabled: not running from an app bundle" and
  nothing shows. Inside `Agent Studio GPUI.app` (ad-hoc signed) they are
  delivered — see "Real check" below.
- **Never in tests.** Every notification and badge change is recorded
  (`NotifyCtl.posted / dismissed / badge`); in `--sandbox` nothing reaches the
  OS unless `AGENT_STUDIO_SYSTEM_NOTIFICATIONS=1` is set. All probes run in the
  sandbox.
- **Logging.** gpui reports authorisation results only through the `log`
  crate, which nothing printed; `main.rs` now installs a tiny stderr logger
  (warnings, and the notification info lines) — they land in `app.log`.
- **Self-test.** `AGENT_STUDIO_NOTIFY_SELFTEST=1` posts one notification 3 s
  after start (title "Agent Studio GPUI — notification test", body in
  Vietnamese with ⌘ and an emoji), whatever the focus; a click on it is
  logged (`[notify] clicked …`).

**Real check (2026-12-29).** The packaged, ad-hoc-signed `Agent Studio GPUI.app`
was started from its bundle in `--sandbox --demo` with
`AGENT_STUDIO_SYSTEM_NOTIFICATIONS=1` and the self-test: gpui enabled
notifications (no "not running from an app bundle" line), and the app handed
21 notifications to UNUserNotificationCenter (the self-test plus the demo
seed's sessions finishing — the window was not focused, so Electron's rule
sent them all; a bigger burst than intended) with **no authorisation error and
no delivery failure logged** within ~10 s. Whether they appeared on screen
depends on the answer to macOS's permission prompt, which a test can't see —
**so the on-screen result, a real click and the dock badge are for the hand
test below.** UNUserNotificationCenter needs a bundle id (the .app has one);
nothing in this check needed more than the ad-hoc signature (D4 unchanged).

**Rule since then (user, 2026-12-29):** the packaged app is never run with
notifications forced on again — every test uses the recording sink only
(`--sandbox` without `AGENT_STUDIO_SYSTEM_NOTIFICATIONS`).

## Theme

Electron resolves every registered VS Code colour (monaco-editor's registry,
plus the app's git / chat / tag colours) for the chosen theme into `--vscode-*`
variables. The Rust app now does the same: `studio_core::theme` ports
`color.js` (RGBA/HSLA with VS Code's rounding, lighten / darken / transparent /
mix / makeOpaque, luminance, getLighter/DarkerColor, CSS formatting),
`colorUtils.js`'s transforms (darken, lighten, transparent, opaque, oneOf,
lessProminent, ifDefinedThenElse, mix), `resolve.ts`, `tokens.ts` and the
stored-id fallback of `theme/index.ts`. VS Code's registry is serialised from
the real monaco-editor by `npm run fixtures` into
`app-rs/crates/core/data/themes.json` (with both built-in themes), so the Rust
app resolves from the same defaults; `theme.json` checks all 286 colours of
both themes byte for byte.

`ui::theme` turns the resolved colours into the UI palette (each accessor
names its VS Code colour: `editor.background`, `sideBar.background`,
`foreground`, `descriptionForeground`, `input.border`, `textLink.foreground`,
`button.background`, `inputValidation.*`, `diffEditor.*`,
`editor.selectionBackground` …) and the code colours into syntax colours
(`toMonacoRules`, as Electron's Monaco gets them). The palette is global and
swapped at runtime; the ~590 uses of the old fixed dark constants became
accessor calls (`rgb(BG())`) and the ~15 hard-coded colours were tokenised, so
a theme change is one `refresh_windows()`. gpui-component (composer, inputs)
switches its light / dark mode with it. The stored choice is applied before
the first frame.

Screenshots (probe, `AGENT_STUDIO_PROBE_SHOTS`), Light Modern then Dark Modern:

| view | Light Modern | Dark Modern |
|---|---|---|
| chat (markdown, table, code, status bar) | ![](p2-m6-light-chat.png) | ![](p2-m6-dark-chat.png) |
| tool cards (diff, failed card) | ![](p2-m6-light-cards.png) | ![](p2-m6-dark-cards.png) |
| board | ![](p2-m6-light-board.png) | ![](p2-m6-dark-board.png) |
| dialog (New agent) | ![](p2-m6-light-dialog.png) | ![](p2-m6-dark-dialog.png) |
| sign-in dialog, terminal pane | ![](p2-m6-light-sign-in.png) | ![](p2-m6-dark-sign-in.png) |
| status bar popover | ![](p2-m6-light-status-popover.png) | ![](p2-m6-dark-status-popover.png) |
| the theme menu | ![](p2-m6-light-theme-menu.png) | ![](p2-m6-dark-theme-menu.png) |

## Layers

1. **Logic** (`studio_core`, no GPUI, no IO) against new shared fixtures
   generated from the TypeScript:
   - `theme.rs` ← **`theme.json`** (33 cases; `tests/unit/theme.mjs`):
     `resolveThemeVariables` for both themes, `toMonacoRules` for both,
     `availableThemes`, `themeFor` (nothing stored, empty, unknown, a label,
     non-ASCII junk), 20 `color.js` operations.
   - `notify.rs` ← **`notifications.json`** (19 cases; `tests/unit/notify.mjs`,
     transcribed from `App.tsx`, `notify.ts`, `src/main/ipc.ts`): the
     claudeStatus watcher over multi-step lists (finished / waiting
     unfocused, nothing focused, already waiting at start, status-less
     sessions, a session leaving the list, exited sessions and agent tasks),
     titles with a Vietnamese name and the "Claude Code" fallback, the
     outstanding set (post / OS close / click / focus), the badge count
     (snoozed excluded, agent tasks only while waiting), the prune gate.
   - `electron_data.rs`: the import takes Electron's theme only while the
     Rust app has none (unit test).
2. **Window probe** `AGENT_STUDIO_PROBE=theme` (40 checks): the demo's
   Electron export brings Dark Modern; a real click on the palette button;
   the menu's items and ✓; Light Modern re-themes live (palette,
   gpui-component's mode, token colours, the saved file); System follows a
   dark / light OS appearance and is read back; a fixed choice ignores the
   OS; a forced re-import keeps the Rust app's choice. Then a session named
   "Sửa lỗi đăng nhập – ⌘K 🚀": nothing while focused; unfocused, "Finished
   responding." and "Waiting for your input." with the Vietnamese title, one
   per transition; the badge = the board button's count, −1 after snoozing;
   a click opens that session (board closed), asks for the window and
   dismisses all; focus dismisses all; the prune gate keeps a pin while the
   connection is down and drops it (and its last-viewed time) after a real
   delete. Every view in both themes is screenshotted on the way.

```bash
cargo build -p agent-studio-gpui --features screenshot
AGENT_STUDIO_PROBE=theme ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe
AGENT_STUDIO_PROBE_SHOTS=/tmp/shots AGENT_STUDIO_PROBE=theme ./target/debug/agent-studio-gpui --sandbox --demo   # + screenshots
```

**Window focus in the probe.** Whether macOS really brings a background test
window to the front after `activate_window()` varies; when it does, its
activation event lands late and flips "focused". The probe therefore sets the
focus through a probe-only override that the activation observer respects
(`Roster::probe_focus`, `screenshot` feature only), so its notification
checks don't depend on the desktop.

## Per ID

Legend: ✅ passes its ACCEPTANCE.md test · ◐ partial (what's missing, which milestone).

| ID | Result | How checked / notes |
|---|---|---|
| NOTIF-001 "Finished" OS notification | ✅ | working → idle while the window is unfocused: "<session name>" (or "Claude Code") / "Finished responding."; any session, background ones included; nothing while focused. Fixture + probe; real delivery: see "Real check". |
| NOTIF-002 "Waiting" OS notification | ✅ | Into waiting from a known, different status while unfocused: "Waiting for your input."; already waiting at start: nothing. Fixture + probe. |
| NOTIF-003 Notification click | ✅ | Dismisses every outstanding notification, `cx.activate(true)` + `activate_window()` (restores a minimized window), opens the session's chat (board closed). A click on a notification from before a restart still opens its session (the session id is in the tag). Probe (the click handler driven directly) + unit test; a real click: test by hand. |
| NOTIF-004 Auto-dismiss on return | ✅ | Focus by any route (activation observer) takes every outstanding one down (`dismiss_system_notification` per tag; `removeDeliveredNotificationsWithIdentifiers` on macOS). Probe; on screen: test by hand. |
| NOTIF-005 Dock / launcher badge | ◐ | The needs-you count (snoozed excluded) on the macOS dock tile; 0 clears it. Linux launcher badge: not yet (needs a D-Bus crate). Probe (recorded value) + fixture. |
| SESS-014 OS notifications for background sessions | ✅ | As NOTIF-001…004. |
| ROSTER-014 Needs-you badges (activity bar and dock) | ✅ | The board button's badge (P2-M4) and the dock badge show the same count. Probe. (Linux dock: NOTIF-005.) |
| THEME-001 Colour theme picker | ✅ | A fixed palette button (Lucide "palette"; Electron draws a sun/moon — Differences 6) at the bottom of the activity bar ("Select Color Theme"), the menu beside it: Light Modern, Dark Modern with ✓ on the current one, plus the Rust-only "System (Light / Dark Modern)" (Differences 1). Live re-theme, no reload; code colours follow (there is no editor yet — Phase 4). Probe (real click) + screenshots. |
| THEME-002 Theme persistence and startup | ✅ | `studio.colorTheme.json` (Electron's `studio.colorTheme` value), default Light Modern, unknown ids fall back to the first theme, applied before the first frame (no light flash in dark). The Electron import fills it while the Rust app has none (Differences 2). Probe + fixture. |
| THEME-003 VS Code colour resolution | ◐ | Every registered colour resolved exactly as Electron (fixture, 286 colours × 2). The app's views use a palette of ~30 of them (the colours Electron's CSS uses most); native scrollbars follow gpui-component's mode. (The git decoration colours are still resolved — they are in the registry Electron resolves — but nothing uses them: Source Control is dropped, D18.) |
| PREF-004 Safe pruning | ◐ | One gate (`may_prune`, the Electron rule: the engine reported, saved hosts resolved, every remembered host connected — plus the local connection up) now guards every store: pins / pin metadata / unread / last viewed / tags (view prefs), drafts (pruned unguarded before), bookmarks, character assignments, attention. No SSH hosts until Phase 3 (pins on remote hosts are kept, D16 (4)); tags / captures stores with P2-M7. Probe + fixture. |
| *(NAV-017, P2-M3)* | ✅ | Its notification-click route now works. (The HTML-preview link: Phase 4/5.) |

## Differences from Electron (need a yes/no)

1. **A third theme choice, "System".** Electron has only Light Modern and Dark
   Modern; the Rust app adds "System (Light / Dark Modern)", stored as
   `"system"`, following the macOS appearance live. *Recommend: accept* (you
   asked for it; Electron ignores the value if it ever saw it).
2. **The Electron import takes the theme only while the Rust app has none.**
   Before, any Electron change (a pin, a draft…) re-imported Electron's theme
   over a choice made in the Rust app. *Recommend: accept* (same rule as the
   roster width).
3. **Light Modern's secondary text is dimmer than Electron's.** Light Modern
   sets `descriptionForeground` equal to `foreground` (#3b3b3b); Electron's
   CSS then dims some labels with opacity, the Rust views use one "dim"
   colour, so there it is 75 % of the foreground over the background.
   *Recommend: accept.*
4. **Notification identity.** Each notification gets its own tag (Electron
   shows each one too); the session id is part of the tag, so a click on a
   notification left over from a previous run still opens that session
   (Electron's click handler would be gone). *Recommend: accept.*
5. **No Linux launcher badge yet.** *Recommend: accept until a D-Bus crate is
   needed anyway (Phase 3/4), then ask.*
6. **The theme button is a palette icon**, the same in every mode (Electron:
   sun/moon). *Asked for by the user (2026-12-29).*
7. **An expired login gets a card in the chat** ("<account> is signed out —
   Sign in", then Retry / Restart session) and a notification; Electron only
   shows the error line. *Asked for by the user (D19).*
8. **The sign-in dialog has no terminal** (D19; supersedes D17 (1)).
9. **Background sessions get the card when opened.** Detection reads the
   open session's thread; peeking at a background session would need its
   snapshot, which stamps its `lastAttachedAt`. A background session whose
   login expired still needs you (its turn ended unwatched, "Finished
   responding."); the card appears when you open it. *Recommend: accept;
   an engine field for the last turn's error would make it immediate (engine
   change — ask first if wanted).*

## What to test by hand

1. Install the new .app, start it, switch to another app, send a long prompt
   from Electron or let a running session finish: a notification
   "<session name>" / "Finished responding." (first time: macOS asks to allow
   notifications for "Agent Studio GPUI"). Click it: the window comes back
   with that session open, other Agent Studio notifications disappear.
2. Get two notifications while in another app, then alt-tab back: both go.
3. A permission prompt while away: "Waiting for your input.".
4. Minimize the window, wait for a notification, click it: restored.
5. Dock icon: the number equals the board button's badge; viewing the
   sessions clears it.
6. Theme: palette → Dark Modern / Light Modern / System; quit and relaunch —
   no flash of the other theme; System follows macOS's appearance switch.
7. If no notification ever appears: run the binary from Terminal with
   `AGENT_STUDIO_NOTIFY_SELFTEST=1` and look at the `[WARN]`/`[INFO]` lines,
   and System Settings → Notifications → Agent Studio GPUI.

## Numbers

| | |
|---|---|
| release binary | 36.21 MB (P2-M5: 36.01 MB; +0.20 MB — the theme port, the embedded registry + themes JSON (54 KB), notifications, badge) · `Agent Studio GPUI.app` 36 MB at `app-rs/target/macos/Agent Studio GPUI.app` |
| probes | **theme 40** (3/3 runs), composer 47, cards 32, media 15, m5 55, roster 43, agents 68, tasks 28, board 75, accounts 57, load 23 (release, two runs: replay app 41 / 41 ms of 250, settled 117 / 118 ms after the last byte of 300, UI behind ≤ 20 ms of 250) — all pass. stress 19: passed 9 of 11 runs; the two failures were different timing checks ("live turn over" once, "drag past the edge selects" once), not reproduced in 3 alternating runs against the P2-M5 build (base 3/3, this branch 3/3) nor after palette reads were made lock-free (2/2). No cause found in P2-M6 code; to watch. |
| tests | `cargo test --workspace` (195), clippy -D warnings with and without `screenshot`, `cargo fmt --check`, `npm test` (unit 788 + engine 59), `tsc -p tsconfig.web.json`, `electron-vite build` — all pass. Linux: not compiled here; the new code's only platform split is `host::badge` (a no-op off macOS), notifications go through gpui's cross-platform API. |
