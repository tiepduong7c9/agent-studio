# P2-M6 — ACCEPTANCE.md results (notifications, dock badge, theme, pruning)

Checked on 2026-12-28 (follow-up 2026-12-29), macOS arm64, `--sandbox --demo` (fake Claude adapter,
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
| PREF-004 Safe pruning | ◐ | One gate (`may_prune`, the Electron rule: the engine reported, saved hosts resolved, every remembered host connected — plus the local connection up) now guards every store: pins / pin metadata / unread / last viewed / tags (view prefs), drafts (pruned unguarded before), bookmarks, character assignments, attention. No SSH hosts until Phase 3 (pins on remote hosts are kept, D16 (4)); the captures store with P2-M7 (tags are dropped, D21). Probe + fixture. |
| *(ACCT-003, P2-M5)* | ✅ | Since D19 without a visible terminal: Open sign-in page, code field, status line, Details (see the follow-up). Also opened from an expired login's card, for an account or this machine's own login. Accounts probe. |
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

## Follow-up (2026-12-29, same branch)

### Scope cuts (PLAN D18)

Dropped from the rewrite (user rarely uses them), marked "DROPPED (not
ported)" in FEATURES.md / ACCEPTANCE.md and in PLAN's phase map: the terminal
TERM-001…TERM-008, the status bar's Graph / Terminal buttons STATUS-003, Source
Control and the Git Graph GIT-001…GIT-006, GIT-008…GIT-010. Kept: GIT-007,
GIT-011, GIT-012, TOOL-005. Phase 4 shrinks from 7–8 to 5–6 weeks; PLAN §4.3's
terminal plan, the alacritty_terminal option and the Git Graph / Source Control
tree rows of §4.8 are gone; ACCEPTANCE THEME-003 no longer compares Source
Control's git colours. `tests/unit/docs.test.mjs` knows the 23 dropped IDs.
The only PTY left is the sign-in dialog's hidden one.

### Sign-in without a terminal (PLAN D19)

**The dialog.** `claude auth login` still runs in a shell in a hidden PTY
(the engine's `accountLoginCommand`; for this machine's own login the same
command without `CLAUDE_CONFIG_DIR`, from the engine's bundled Claude binary
or `claude` on PATH — no engine change). What it prints is read through the
screen model, never shown or logged: an **"Open sign-in page"** button for the
link it printed (in the sandbox the URL is only recorded — no browser opens),
the code field with **Send code** (the CLI reads the code with echo off; the
no-'#' warning stays), one **status line** — "Starting Claude's sign-in…",
"Open the sign-in page, sign in, then paste the code it shows here.", "Code
sent — waiting for Claude to confirm…", "Signed in as <email>.", "Sign-in
failed: <the CLI's line>", "The sign-in stopped (exit code N). Start again." —
**Start again / Done**, and the raw output under a collapsed **"Details"**.

![The sign-in dialog: Open sign-in page, the code field, the status line](p2-m6-sign-in-waiting.png)

![A wrong code: "Sign-in failed: OAuth error: Invalid code"](p2-m6-sign-in-failed.png)

![Details opened: the raw output](p2-m6-sign-in-details.png)

**Expired logins — where they come from today.** Electron has no handling:
the failure is just an error line in its chat. The installed ACP adapter
(`@agentclientprotocol/claude-agent-acp` 0.106) turns every login failure —
the CLI's synthetic "Not logged in · Please run /login", "Login expired · Run
/login to sign in again, …", a 401 on its credential re-check, a startup
refusal — into JSON-RPC error −32000 **"Authentication required[: <CLI
text>]"**; the engine's acp-session emits it as an `acp_error` event (or
"Failed to start Claude (ACP): Authentication required…" when the session
can't start). Older adapters let the CLI text through as the reply; raw API
failures read "API Error: 401 … authentication_error" / "OAuth token has
expired". The usage call (`getUsage`) only reports a missing token, not an
expired one, so it is not used as a signal.

**In the Rust app.** `studio_core::signin` recognises all of these in the
open session's last turn (an error or a reply after the last prompt; usage-limit
banners that also mention /login are not login problems) — fixture
`sign-in.json`, 37 cases from `tests/unit/sign-in.mjs` (the reference, since
Electron has no such rules). The chat then shows **"<account> is signed out —
Sign in"** with the short reason ("Login expired", "Not logged in",
"Authentication required", …); with the window in the background it also
posts "Signed out of Claude — sign in to continue." and keeps the needs-you
mark. **Sign in** opens the dialog for the session's account (or this
machine's own login). After "Signed in", Done turns the card into "<account>
is signed in again" with **Retry** (sends the last prompt again — text only;
attachments of that prompt are not resent) and **Restart session**. A new
prompt in that chat removes the card. The adapter recreates its query after a
re-login by itself, so Retry is normally enough.

![The signed-out card in an agent's chat](p2-m6-signed-out-card.png)

![After signing in: Retry / Restart session](p2-m6-signed-in-again.png)

**Probe.** The accounts probe (76 checks) drives the GUI dialog with real
clicks (Open sign-in page, Send code, Details, Start again, Done) against the
sandbox's fake `claude auth login`, then the expired-login flow: the fake
adapter fails every prompt of a config folder that has a `.fake-expired`
marker exactly like the real adapter (`RequestError.authRequired` with the
CLI's "Login expired · Run /login …" text; also the prompt `expired-login`),
and the fake login removes the marker when it succeeds. Checked: the engine's
error text, the card with the account's name, the notification (recorded) and
needs-you mark in the background, Sign in → the dialog for that account →
signed in → Retry / Restart session → Retry gets a real reply and the card
goes.

**Test by hand.**
1. Sign in to an account from New agent / Agent settings → Sign in: no
   terminal; click "Open sign-in page", sign in in the browser, paste the code,
   Send code → "Signed in as <email>." → Done.
2. A wrong code: "Sign-in failed: …"; "Details" shows what Claude printed;
   Start again.
3. Expired login (safe way): in a throwaway account, sign out of it from a
   terminal (`CLAUDE_CONFIG_DIR=<its folder> claude auth logout`), then send a
   prompt in an agent session on that account → the card "<account> is signed
   out — Sign in"; Sign in → the dialog → Done → Retry → the prompt runs.
4. The same with the app in the background: a notification "Signed out of
   Claude — sign in to continue."

### The stress probe's flakes — both causes found

1. **"live turn over" (an app bug, fixed).** The probe switches A → B → A …
   twelve times while the 11 MB real-shape session streams. Snapshots and
   live events were matched to the open session by session id only, so a
   slow snapshot of an *earlier* attach of the same session (or events queued
   from its dropped subscription) could land after the newer attach's data
   and re-seat the thread with an older "working" status; the turn's final
   "idle" had already passed, so the chat showed "working" forever while the
   session list (and the roster) said idle — the failed run's log shows the
   list's "Done" after the reopen and the thread still working. Fix: every
   attach has a generation; snapshots and events of an older attach are
   dropped (`workspace.rs`, `attach_gen`). A user could hit this by switching
   quickly between big sessions.
2. **"drag past the edge selects (0 chars)" (a probe bug, fixed).** The drag
   started at a fixed point near the top of the thread, but what sits there
   depends on how far the live stream had scrolled; tool-card headers and
   images deliberately start no selection (`clickable()` / the image's
   `stop_propagation`), so now and then the press landed on one. A first fix
   (press on the topmost painted text) still failed 3 of 6 runs; a probe
   readout of the selection showed why: that text sometimes started right at
   the thread's top edge, and a press 6 px below the edge never reached the
   thread at all (no selection, no drag). Which element takes those first
   pixels was not pinned down. The probe now presses on painted text well
   inside the thread (`ThreadView::probe_text_point`: 24 px below the top, away
   from the bottom); a failure prints the press point and the selection state.

**Runs after both fixes:** stress 19/19 in 9 of 9 runs (6 + 3 in the final
batch). The fix of (1) is in the app, so it is in the .app too.

**A cost caught on the way.** The signed-out check first ran on every thread
change; during a resumed session's replay (which clears `loading` with its
`acp_reset`) it walked back through long replies on each delta, and the load
probe's replay UI time rose from 39–42 ms to 53 ms (measured against a build of
the previous commit, alternating runs). The rule is now bounded — the last 64
items, replies up to 400 characters (the CLI's login texts are one line), in
the JS reference and the fixture too — and the check only judges finished
turns: 42 vs 43 ms.


## Numbers

| | |
|---|---|
| release binary | 36.29 MB (P2-M5: 36.01 MB; +0.28 MB in P2-M6 — the theme port, the embedded registry + themes JSON (54 KB), notifications, badge, the GUI sign-in and signed-out card) · `Agent Studio GPUI.app` 36 MB at `app-rs/target/macos/Agent Studio GPUI.app` |
| probes | theme 40, **accounts 76** (57 → 76: the GUI sign-in and the expired-login flow), composer 47, cards 32, media 15, m5 55, roster 43, agents 68, tasks 28, board 75, stress 19 (9/9 runs since the fixes), load 23 (release: replay app 43 / 43 ms of 250, settled ≤ 125 ms of 300, UI behind ≤ 24 ms of 250) — all pass. |
| tests | `cargo test --workspace` (196), clippy -D warnings with and without `screenshot`, `cargo fmt --check`, `npm test` (unit 823 + engine 59), `tsc -p tsconfig.web.json`, `electron-vite build` — all pass. Fixtures: `theme.json` 33, `notifications.json` 19, `sign-in.json` 37. Linux: not compiled here; the new code's only platform split is `host::badge` (a no-op off macOS), notifications go through gpui's cross-platform API. |
