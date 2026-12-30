# Agent Studio — feature inventory (Electron app, for the GPUI rewrite)

What the current desktop app does, feature by feature, so a Rust/GPUI rewrite
can be built and checked against it. Derived from the code on `main` at
4dc6dc0 (app 0.6.6, engine 0.5.13+a2c19be3) by reading `src/main`,
`src/preload`, `src/renderer` and `src/shared`.

Companion documents:
- [ENGINE-PROTOCOL.md](ENGINE-PROTOCOL.md) — the app ↔ engine contract the Rust client must implement.
- [ACCEPTANCE.md](ACCEPTANCE.md) — manual test per feature ID (same IDs as here).
- [fixtures/](fixtures/) — language-neutral test tables for the pure logic (see "Automated coverage").
- [PLAN.md](PLAN.md) — phased rewrite plan; its §7 maps every ID here to a phase.

## Conventions

- **ID** `AREA-NNN` is stable: keep it when porting, and reference it in Rust tests/PRs.
- **Where** lists the current source files (main ones first).
- **Uses** lists the preload bridge call (`window.studio.*`, defined in `src/preload/index.ts`)
  → Electron IPC channel → engine command (`sessionManager.<cmd>`, see ENGINE-PROTOCOL §3), and
  localStorage keys. In the Rust app the preload/IPC hop disappears: UI code calls the
  engine client or a local service directly.
- **GPUI:** "hard in GPUI" marks features that rely on web technology (webviews/iframes,
  Monaco, xterm.js, Mermaid, PDF/video in Chromium, rich HTML/CSS markdown rendering).
- The app has a compile-time flag `SESSIONS_SIDEBAR = false` (App.tsx). Features only reachable
  with it on, or not reachable at all, are inventoried for completeness.
- **Dropped — not ported** (decision 2026-12-25): SESS-003 (new-session pane), SESS-005 (resume
  from disk history), ROSTER-015 (old sessions sidebar), ROSTER-016 (old sidebar search) and
  PROJ-006 (close a workspace). All are unreachable in today's Electron app. Their headings say
  "DROPPED (not ported)", their IDs are kept (nothing renumbers) and their acceptance tests are
  skipped. The Electron code stays as it is.
- **Dropped — not ported** (decision 2026-12-28, PLAN D18; the user rarely uses them): the
  integrated terminal TERM-001…TERM-008 and the status bar's Graph / Terminal buttons
  (STATUS-003) — the only PTY left is the hidden one of the sign-in dialog (ACCT-003); and the
  Source Control panel and Git Graph, GIT-001…GIT-006, GIT-008…GIT-010. Kept: GIT-007 (branch in
  the status bar), GIT-011 / GIT-012 (a session's branch / worktree and remote URL), TOOL-005
  (tool output in chat). Marked the same way.
- **Dropped — not ported** (decision 2026-12-29, PLAN D21; the user doesn't use tags): session
  tags TAG-001…TAG-004 (tag a session, built-in tags, manage custom tags, tag display) and the
  tag colour palette THEME-004. The Rust app has no Tag ▸ submenu, tag button, Tags dialog, tag
  icon or tags store; an Electron import ignores tags. Kept: TAG-005 / TAG-006 (ticket patterns
  and PR / ticket capture badges — they classify links, not tags). Marked the same way.

## Counts

| Area | Prefixes | Features |
|---|---|---|
| 1. App shell, layout, global UI | WIN 19, NAV 18, UI 9, THEME 4, PREF 5, NOTIF 5, STATUS 7 | 67 |
| 2. Sessions, roster, board, agents, accounts | SESS 14, ROSTER 16, BOARD 13, TAG 6, AGENT 10, CHAR 7, ACCT 7, LINK 5 | 78 |
| 3. Chat thread and composer | CHAT 23, MEDIA 10, TOOL 6, PERM 6, COMP 9, CMD 7, MODEL 5, MCP 8, STUDIO 8 | 82 |
| 4. Projects, files, editors, git, terminal, browser, SSH, skills | PROJ 7, FILE 15, EDIT 18, GIT 12, TERM 8, BROW 3, SSH 12, SKILL 13 | 88 |
| **Total** | | **315** (287 to port, 28 dropped) |

## Hard in GPUI (29)

| Group | Features |
|---|---|
| Embedded web content (webview / iframe / data: guests) | MEDIA-007, MEDIA-008, MEDIA-009, EDIT-015, EDIT-016, BROW-001, BROW-002, LINK-003, PERM-003 |
| Code editor and diff (Monaco) | EDIT-006, EDIT-017, SKILL-005 |
| Terminal (xterm.js) | TERM-005 |
| Rich rendering (GFM markdown, Mermaid, PDF, video) | CHAT-008, CHAT-011, MEDIA-010, EDIT-012, EDIT-013, EDIT-014 |
| Graph/tree/layout and CSS-only effects | GIT-001, GIT-010, FILE-001, ROSTER-009, BOARD-005, CHAR-002, WIN-001, WIN-003, WIN-012, THEME-003 |

The biggest risks, in order: (1) the HTML live preview and in-app browser
(MEDIA-007..009, EDIT-015/016, BROW-*) — GPUI has no web view, so these need a
platform webview (wry) in a separate surface, or must open externally;
(2) Monaco editor + diff view (EDIT-006/017) — needs a native code editor
(e.g. Zed's editor crate) with syntax highlighting and a side-by-side diff;
(3) xterm terminal (TERM-005) — needs a VT parser/renderer (alacritty_terminal);
(4) chat markdown (CHAT-008/011) — GFM tables, code blocks, links with
file-path detection, streaming; (5) Mermaid (MEDIA-010) — no native renderer,
render via a JS runtime/webview or show source; (6) PDF/video viewers (EDIT-012/013).

## Automated coverage

`npm test` runs everything below (see `tests/README.md`).

| Test | What it pins | Feature IDs |
|---|---|---|
| `tests/engine/wire.test.mjs` + `fixtures/wire-values.json` | byte-exact wire encoding/framing | (protocol §2) |
| `tests/engine/sessions.contract.test.mjs` | daemon start/handshake, create/list/snapshot/events/seq, prompt, permission, cancel, error, usage, mode/model/effort, titles, rename, regenerate, conversations (/new, /resume), restart, controller, persistence across daemon restart, kill | SESS-001, SESS-004, SESS-007…SESS-012, CHAT-001, CHAT-003, CHAT-004, PERM-001, PERM-002, COMP-002, COMP-003, COMP-009, CMD-004…CMD-006, MODEL-001, MODEL-002, MODEL-004, CHAT-017, SSH-005 (connect-info) |
| `tests/engine/agents.contract.test.mjs` | agents (create/open/update/delete, auto mode, homes), agent tasks + git worktrees, accounts, usage, studio MCP relay, projects, skills | AGENT-001…AGENT-007, PERM-006, ACCT-002, ACCT-003 (login command), ACCT-004 (getUsage), STUDIO-001, engine `listProjects` (its UI, SESS-005, is dropped), SKILL-003, SKILL-005, MCP-005 |
| `tests/engine/transfer.contract.test.mjs` | agent export → import between two sandboxed hosts: archive contents and exclusions, manifest, history on/off, new id, name clash, folder remap, fresh permissions, refused archives (`..`, absolute paths, links, bad manifest), refused while busy | AGENT-008, AGENT-009, AGENT-010 (engine half) |
| `fixtures/agent-transfer.json` | import/copy dialog logic: folder remap rows, blockers, import options, copy targets, busy check; the dialogs' inline logic (`tests/unit/agent-transfer.mjs`: default file name, size label, "engine too old" error, Left out rows, titles / buttons / notes, the re-created character, preview face, app data); non-ASCII names and folders | AGENT-008, AGENT-009, AGENT-010 |
| `app-rs/crates/engine_client/tests/transfer_contract.rs` (cargo) | the Rust app's transfer calls on a sandboxed daemon: chunked export to a file, stage (upload + inspect), import as a new agent and compare file by file, without history, and the errors the dialogs show (unknown agent, not an archive, busy, unknown command) | AGENT-008, AGENT-009 (Rust half) |
| `fixtures/needs-you.json` | needs-you lanes / attention model | ROSTER-003, ROSTER-011, ROSTER-012, ROSTER-014, WIN-007, WIN-010, NAV-018, BOARD-007 |
| `fixtures/roster-groups.json` | Team grouping | ROSTER-005, ROSTER-006, ROSTER-007 |
| `fixtures/recent-sessions.json` | recent sessions | ROSTER-008, ROSTER-013, PREF-003 |
| `fixtures/session-format.json` | activity, relative times, host/project/schedule labels | ROSTER-004, ROSTER-010, BOARD-005, BOARD-006 |
| `fixtures/display-title.json` | name-stripped titles | CHAR-006 |
| `fixtures/resume-command.json` | /resume parsing, filtering, details | CMD-005, CMD-006 |
| `fixtures/composer.json` | drafts store, recent commands, `/` and `@skill` suggestions, prompt history, Mention quote, what Enter sends, key handling (inline logic of `AcpThread.tsx` transcribed in `tests/unit/composer.mjs`) | COMP-001, COMP-003, COMP-005…COMP-007, CMD-001…CMD-004, CHAT-021 |
| `fixtures/tool-cards.json` | tool card header/status/sections, LCS line diff and "+N −M" badge, tool output unfencing and system reminders, thinking label and the "Working…" row, plan entries, permission plan text/buttons/answered line, question form fields/values/answered line (inline logic of `AcpThread.tsx` transcribed in `tests/unit/tool-cards.mjs`) | CHAT-013, CHAT-014, TOOL-001…TOOL-006, PERM-001, PERM-002, PERM-003, PERM-005 |
| `fixtures/login-code.json` | sign-in code field | ACCT-003 |
| `fixtures/accounts.json` | usage key / target, short email, peak window, plan label, the usage button and popover texts, threshold toasts, polling targets, the sign-in dialog's texts and code hint, the "Add account…" field, account errors (`tests/unit/accounts.mjs`: `usage-store.ts` and `login-code.ts` directly, inline logic of `StatusBar.tsx`, `usage-warnings.ts`, `App.tsx`, `AccountPicker.tsx`, `acp-ipc.ts` transcribed) | ACCT-002…ACCT-007, STATUS-001, STATUS-004…STATUS-006 |
| `fixtures/pickers.json` | mode / model / effort toolbar: legacy models under "More models", labels, placeholders, the read-only model pill, and the store's `acp_mode`/`acp_model`/`acp_effort`/optimistic updates (inline logic of `AcpThread.tsx` transcribed in `tests/unit/pickers.mjs`; `acp/store.ts` driven directly) | MODEL-001…MODEL-005 |
| `fixtures/bookmarks.json` | bookmark labels, which stored bookmarks still show, the reading spot, "previous bookmark" stepping, and the persisted store (`tests/unit/bookmarks.mjs`; `acp/bookmarks-store.ts` driven directly) | CHAT-020 |
| `fixtures/new-session.json` | New Session picker targets (open folders, projects, live-session folders, Browse rows, host scope) and their fuzzy ranking (`tests/unit/new-session.mjs`, from `CommandPalette.tsx`) | SESS-001, SESS-002 |
| `fixtures/title-bar.json` | session pill status and lane, engine-status → connection banner, reconnect backoff (`tests/unit/title-bar.mjs`, from `TitleBar.tsx`, `App.tsx`, `AcpThread.tsx`, `acp-ipc.ts`) | WIN-005, CHAT-005 |
| `fixtures/board.json` | sessions board: host columns and summaries, card ordering and texts, idle collapse, filters and search (captures; tags dropped, D21), pinned strip fit and offline pins, capture badge fit, the board button's tooltip, pin metadata and the view-prefs store's pins / unread / prune (`tests/unit/board.mjs`, from `SessionsBoard.tsx`, `ActivityBar.tsx`, `App.tsx`; `view-prefs-store.ts` driven directly) | BOARD-002…BOARD-013, NAV-002, PREF-002 |
| `fixtures/navigation.json` | command palette commands, ranking, Escape / Backspace steps, placeholder and crumb; session switcher order and ranking (`tests/unit/navigation.mjs`, from `CommandPalette.tsx`, `SessionSwitcher.tsx`) | NAV-011, NAV-012, NAV-013 |
| `fixtures/theme.json` | VS Code colour resolution of both built-in themes (every registered colour; VS Code's registry serialised from monaco-editor into `app-rs/crates/core/data/themes.json`), `color.js` arithmetic, tokenColors → Monaco token rules, the stored-id fallback and the picker's items (`tests/unit/theme.mjs`: `theme/resolve.ts`, `theme/tokens.ts` directly; `theme/index.ts` transcribed) | THEME-001, THEME-002, THEME-003 |
| `fixtures/sign-in.json` | the Rust app's sign-in without a terminal and expired logins (PLAN D19; reference rules in `tests/unit/sign-in.mjs`, Electron has none): login-problem detection in errors / replies / the last turn, the dialog's phases and status line, the signed-out card, this machine's own login command | ACCT-003 |
| `fixtures/notifications.json` | the claudeStatus watcher (finished / waiting while unfocused, nothing while focused), notification texts, outstanding notifications (click / focus dismiss all), the badge count, the prune gate (`tests/unit/notify.mjs`, from `App.tsx`, `notify.ts`, `src/main/ipc.ts`) | NOTIF-001…NOTIF-005, SESS-014, ROSTER-014, PREF-004 |
| `fixtures/build-thread.json` | thread model from events | CHAT-002, CHAT-007, CHAT-013, CHAT-015, CHAT-016, CHAT-017, TOOL-001, TOOL-002, TOOL-006, PERM-002, PERM-005 |
| `fixtures/app-messages.json` | app system messages and task-update cards | CHAT-022, CHAT-023 |
| `fixtures/chat-media.json` | image source rules, placeholder text and caption (`ChatImage` inline logic transcribed in `tests/unit/chat-image.mjs`), lightbox paging, html fences, tool images | MEDIA-001…MEDIA-005, MEDIA-007 |
| `fixtures/file-refs.json` | file-path links in chat | CHAT-011, CHAT-012 |
| `fixtures/preview-links.json` | link rules inside HTML previews | MEDIA-009, EDIT-016 |
| `fixtures/media-url.json` | studio-media: URLs | EDIT-011…EDIT-015 |
| `fixtures/fuzzy.json` | Quick Open matching | NAV-010, FILE-015 |
| `fixtures/git-parse.json` | git status / log parsing; `parseWorktreeInfo` (worktree.ts) | GIT-001, GIT-002, GIT-007, GIT-010, GIT-011 |
| `fixtures/session-links.json` | link extraction, repo link, the links dialog and its target menu, ticket patterns (validity, capture group, hints), URL classification and captures, the capture store (load merge, edits, setCaptures, prune), pill badges, the worktree chip, capture sync (`tests/unit/session-links.mjs`; `session-links.ts`, `capture-store.ts`, `worktree.ts` driven directly) | LINK-001…LINK-005, TAG-005, TAG-006, GIT-011 |
| `scripts/check-*.mjs` (pre-existing, run by `npm test`) | scenario checks of the same modules + provider registry | as above, plus SSH-011 |
| `engine/scripts/check-*.mjs` (pre-existing, run by `npm test`) | agent home settings, ai-titles, daemon retirement, prompt status, task notices | AGENT-*, SSH-004/005 |

Everything else is manual-only (ACCEPTANCE.md): layout, keyboard shortcuts,
dialogs, menus, theming, notifications, editors/viewers, terminal, browser,
SSH provisioning against a real host, and anything needing real Claude.

## Not in the app (checked, so nobody ports a ghost)

- No host sandbox check / bwrap banner: added in PR #87, **removed** in PR #89 (70d10a2).
- No fork or archive of sessions; no model or account choice when starting a plain session
  (accounts apply to agents only); `accounts.remove` is in the preload but has no UI.
- No syntax highlighting in chat code blocks; no drag-drop or file picker in the composer
  (pasted images only); `@` suggests skills, not files; cost is never shown (only "N% context").
- The app itself handles only `/new`, `/clear` and `/resume`; every other slash command goes
  to the agent as text.
- No single-instance lock, URL protocol, tray icon or saved window bounds; no custom app menu
  (Electron's default menu).
- No UI closes a workspace (PROJ-006, dropped); the remote folder picker is only reachable from the
  command palette; `STUDIO_DEMO_SESSIONS` is read by no renderer code; SSH has no host-key
  verification (SSH-002).
- `codicon-root-folder` is missing from the trimmed codicon.css (empty icon in the palette's
  open-folder rows) — a current bug, not a feature.

# 1 — App shell, layout and global UI: feature inventory

Preload bridge is exposed as `window.studio` (`contextBridge.exposeInMainWorld('studio', …)` in `src/preload/index.ts`).
All `window.studio.*` calls that return `Result<T>` go through the `handle()` wrapper in `src/main/ipc.ts`.
Note: `App.tsx` has a compile-time flag `SESSIONS_SIDEBAR = false`. With it off, the old left
sessions sidebar is gone, the files/git panel docks on the left next to the activity bar, and the
title bar's own Board button and theme picker are hidden. Everything below describes the shipped
state (`SESSIONS_SIDEBAR = false`) unless it says otherwise.

## Window & title bar

### WIN-001 Main window
- **What:** One window, 1400×900 at start, minimum 800×500, frameless (`frame: false`), background `#f8f8f8`, title "Agent Studio", app icon set in the constructor and again with `setIcon` (for X11). The renderer is sandboxed (contextIsolation on, nodeIntegration off). `<webview>` and the Chromium PDF plugin are turned on. Size and position are not remembered across restarts.
- **Where:** `src/main/index.ts` (`createWindow`)
- **Uses:** main process only
- **GPUI:** hard in GPUI — `webviewTag` / Chromium PDF plugin are enabled at window level for the in-app browser, HTML preview and PDF preview (owned by other areas)

### WIN-002 Custom window controls
- **What:** Three buttons sit at the far right of the title bar in every title-bar mode, after a divider: minimize, maximize/restore (toggles; one icon for both states), close. Close closes the window (on macOS the app keeps running, see WIN-014). The buttons appear on every OS, macOS included (there are no native traffic lights).
- **Where:** `src/renderer/src/components/TitleBar.tsx` (`WindowControls`), `src/main/ipc.ts` (`window:control`)
- **Uses:** `window.studio.windowControl(action)` → `window:control` (returns `isMaximized`, which the renderer ignores)

### WIN-003 Title bar drag region
- **What:** The title bar is a 44px strip you can drag to move the window. Buttons, inputs, the command-center label, the session pill and the board filters are excluded from dragging so they can be clicked. The renderer does not add double-click-to-maximize; any such behaviour comes from the OS.
- **Where:** `src/renderer/src/styles.css` (`.titlebar`, `-webkit-app-region`), `src/renderer/src/components/TitleBar.tsx`
- **Uses:** renderer only
- **GPUI:** hard in GPUI — drag regions are CSS `-webkit-app-region`. Needs a native titlebar drag area / hit-test equivalent

### WIN-004 Title bar: workspace mode (no session on screen)
- **What:** With no active session, the centre shows a "command center" label: the active workspace name, prefixed with `host · ` and a remote icon for SSH workspaces, or "Agent Studio" when there is none. Its tooltip is the workspace root path. On the right: the roster toggle (WIN-007), then the window controls.
- **Where:** `src/renderer/src/components/TitleBar.tsx`
- **Uses:** renderer only

### WIN-005 Title bar: session pill
- **What:** When a session's tabs are on screen, the centre shows a pill with, in order: a lane-coloured dot, host label › project folder › avatar, the character name (muted) and session title, a controller badge, a mail icon when the session is marked unread, PR/ticket capture badges, and a status on the right. The status is the first that applies of: `exited`, `needs you` (waiting), `running`, `done`, `scheduled`, else `idle · <rel time>` (or `suspended · …`). While a session action is running it shows `<action>…`. A chevron ends the pill. Clicking it or pressing Enter opens the session switcher (NAV-013). Right-click opens the session context menu. "Rename" from that menu turns the title into an inline input (Enter or blur commits, Escape cancels). The tooltip is character title, session name, then `cwd — switch session (Ctrl+E)`.
- **Where:** `src/renderer/src/components/TitleBar.tsx` (`SessionPill`, `sessionStatus`, `SessionTitle`); menu from `components/session-actions.tsx` (sessions area)
- **Uses:** renderer only (session data from the sessions store; rename/menu actions belong to the sessions area)

### WIN-006 Title bar: session actions
- **What:** To the right of the pill, in order: session links button, tag button, Pin toggle (filled icon when pinned, tooltip Pin/Unpin), roster toggle (WIN-007), Maximize editor / Restore panels toggle (NAV-008), and "More actions" (…), which opens the same session menu as right-clicking the pill. (Rust app: no tag button — tags are dropped, PLAN D21, 2026-12-29.)
- **Where:** `src/renderer/src/components/TitleBar.tsx` (`SessionActions`); `SessionLinksButton.tsx`, `session-actions.tsx` (other areas)
- **Uses:** `agent-studio.view-prefs` (pin); renderer only

### WIN-007 Roster toggle with needs-you badge
- **What:** A panel-right icon button that shows or hides the sessions roster on the right. It is highlighted while the roster is visible. While the roster is hidden, a badge counts the *other* sessions that need you, and the tooltip says "Show the sessions roster — N need(s) you". The choice is remembered across restarts.
- **Where:** `src/renderer/src/components/TitleBar.tsx` (`ActiveBarToggle`), `src/renderer/src/view-prefs-store.ts`
- **Uses:** localStorage `agent-studio.view-prefs` (`activeBarVisible`)

### WIN-008 Title bar: sessions board mode
- **What:** While the sessions board is open, the title bar changes. On the left: the panel toggle and a breadcrumb "Agent Studio › Sessions". In the centre: the board search box. On the right: board filters, a primary "+ New" button (opens the command palette on the New Session target step, NAV-011), and the window controls.
- **Where:** `src/renderer/src/components/TitleBar.tsx`; `BoardSearch`/`BoardFilters` from `components/SessionsBoard.tsx` (sessions area)
- **Uses:** renderer only

### WIN-009 Side-panel toggle button
- **What:** The left-most title bar button (layout-sidebar-left icon, an "-off" variant when hidden, tooltip "Toggle Left Panel") shows or hides the docked files/git side panel. Not persisted: the panel is visible on every launch.
- **Where:** `src/renderer/src/components/TitleBar.tsx`, `src/renderer/src/App.tsx` (`rightVisible`)
- **Uses:** renderer only

### WIN-010 Running strip: lanes and visibility
- **What:** A strip under the title bar with up to three groups, each labelled before its cards: "Needs you N" (main chats only; an agent's task sessions are left out), "Running N", and on the right in grey "Recent". Recent holds up to 3 last-viewed sessions, leaving out the session on screen and any already on the strip, and filling from engine activity when there aren't enough viewed ones. The strip is amber while anything needs you, blue with only running sessions, and grey/quiet with only Recent. Outside the board it shows when any group is non-empty. On the board it shows only while something needs you, and never shows Recent there. The current session's card is highlighted.
- **Where:** `src/renderer/src/components/RunningBar.tsx`, `RunningBar.css`, `src/renderer/src/recent-sessions.ts`, `useActiveSessions` in `components/SessionRoster.tsx`, `src/renderer/src/needs-you.ts`
- **Uses:** localStorage `agent-studio.view-prefs` (`lastViewed`)

### WIN-011 Running strip: cards
- **What:** Each card shows a status dot (except Recent), the character avatar (animated: alert / done / busy, still for Recent), and on one line the character name (or the session title when unnamed) followed by a muted subtitle. For needs-you cards the subtitle is the reason (`Needs approval` / `Exited` / `Done` / `Needs you`), then `· title`. Agent task titles are shown as `Task · title`. The tooltip gives name, title, `host › project — reason / running / viewed|used N ago`. Click or Enter opens the session's chat and closes the board. Right-click opens the session menu, which also supports inline rename.
- **Where:** `src/renderer/src/components/RunningBar.tsx` (`Card`, `reasonOf`)
- **Uses:** renderer only

### WIN-012 Running strip: overflow
- **What:** A vertical mouse-wheel scroll over the lanes scrolls them sideways. Running and needs-you cards get space first. The Recent group shrinks and drops cards as it narrows: the third card hides below 432px of space, the second below 306px, and the whole Recent row below 180px (container queries).
- **Where:** `src/renderer/src/components/RunningBar.tsx`, `RunningBar.css`
- **Uses:** renderer only
- **GPUI:** hard in GPUI — CSS container queries; needs an explicit measured-width layout rule

### WIN-013 External links open outside the app
- **What:** Any `window.open` / `target=_blank` link, and any in-page navigation to a different origin (such as a markdown link in chat), is blocked in the app window and opened in a new system-browser window with a single tab. If that fails, it falls back to the OS default handler. Same-origin navigation (dev reload) is allowed.
- **Where:** `src/main/index.ts` (`setWindowOpenHandler`, `will-navigate`), `src/main/browsers.ts` (`openInWindow`)
- **Uses:** main process only (`shell.openExternal`)

### WIN-014 Native link context menu
- **What:** Right-clicking an actual hyperlink anywhere in the app shows a native menu: "Open in System Browser", "Open in New Window", "Copy Link". Right-clicks that aren't on a link fall through to the app's own menus. **Rust app (decided 2026-12-27, D9):** the menu is drawn by the app (same items), not a native menu; this is the intended behaviour, and the same holds for the app's other context menus.
- **Where:** `src/main/index.ts` (`context-menu` handler)
- **Uses:** main process only (`Menu.popup`, `clipboard`)

### WIN-015 App lifecycle
- **What:** When all windows close, the app disposes terminals, the ACP engine hub and the file providers/SSH connections. It then quits, except on macOS, where it keeps running and re-creates the window on dock activate. There is no single-instance lock, no custom URL protocol registration and no tray icon.
- **Where:** `src/main/index.ts`
- **Uses:** main process only

### WIN-016 App identity and data location
- **What:** On macOS the app is named "Agent Studio" (About/Hide/Quit menu items), but its userData and sessionData (localStorage) stay pinned to `<appData>/agent-studio`, so existing state is kept. On Linux the desktop name is `agent-studio.desktop`, so GNOME/Wayland can find the icon (WM_CLASS `agent-studio`). Packaged Linux builds launch with `--ozone-platform-hint=wayland`.
- **Where:** `src/main/index.ts`, `package.json` (`build.linux.executableArgs`, `StartupWMClass`), `electron.vite.config.ts`
- **Uses:** main process only

### WIN-017 Application menu
- **What:** The app never calls `Menu.setApplicationMenu`, so Electron's default application menu applies. On macOS that is the app menu (About/Hide/Quit Agent Studio) plus the standard Edit/View/Window menus and their accelerators. On Linux/Windows the menu bar is not visible in the frameless window.
- **Where:** `src/main/index.ts` (absence)
- **Uses:** main process only

### WIN-018 Open a folder at launch (`STUDIO_OPEN_PATH`)
- **What:** If the env var `STUDIO_OPEN_PATH` is set, that local folder is opened as a workspace at startup, without a dialog. If it fails, the error appears in the error banner (UI-001).
- **Where:** `src/preload/index.ts` (`initialProjectPath`), `src/renderer/src/App.tsx`, `src/main/ipc.ts` (`project:openLocalPath`)
- **Uses:** `window.studio.initialProjectPath`, `window.studio.openLocalPath` → `project:openLocalPath`

### WIN-019 Dev-only launch flags
- **What:** In unpackaged (dev) builds, `STUDIO_SCREENSHOT=/path.png` does this 4s after load: runs `STUDIO_EVAL` JavaScript if set, then clicks each selector in `STUDIO_CLICK` (`;;`-separated, 1s apart; a `context:` prefix sends a right-click), then saves a PNG of the window and quits. `STUDIO_DEMO_SESSIONS=1` is exposed to the renderer as `window.studio.demoSessions` but nothing reads it. `STUDIO_ENGINE_DIR` overrides the engine location (engine area).
- **Where:** `src/main/index.ts`, `src/preload/index.ts`, `src/main/engine.ts`
- **Uses:** main process only

## Navigation & layout

### NAV-001 Overall window layout
- **What:** From top to bottom: title bar, running strip, error banner (when set), the panels row, status bar. The panels row runs left to right: activity bar (48px), side panel, sash, editor area, sash, sessions roster. The sessions board is drawn over the panels row rather than replacing it, so editors and terminals underneath keep their state. The roster is hidden while the board is open, when toggled off, or when the editor is maximized.
- **Where:** `src/renderer/src/App.tsx`, `src/renderer/src/styles.css`
- **Uses:** renderer only

### NAV-002 Activity bar
- **What:** A thin icon strip on the far left. From the top: the Sessions Board button (tooltip "Open/Close Sessions Board (Ctrl+Space) — N need(s) you", with a count badge), a separator, then Explorer, Source Control, Skills and MCP Servers. A spacer follows, then at the bottom the theme picker (THEME-001) and the Manage gear (NAV-004). A view icon is highlighted only when its panel is visible and the board is closed. The whole bar is hidden while the editor is maximized.
- **Where:** `src/renderer/src/components/ActivityBar.tsx`
- **Uses:** renderer only

### NAV-003 Activity view click behaviour
- **What:** It works like VS Code. Clicking the icon of the view already shown hides the side panel. Clicking another view switches to it and shows the panel. If the board is open, any view click closes the board and shows that view. The selected view (default Explorer) is not remembered across restarts.
- **Where:** `src/renderer/src/App.tsx` (`ActivityBar onSelect`)
- **Uses:** renderer only

### NAV-004 Manage (gear) menu
- **What:** The gear opens a menu beside it, bottom-aligned with it: "New Agent…", a separator, "Skills", "Tags", "Characters", "Ticket Patterns", "Remote Hosts", a separator, "About". Each item opens its dialog: About is UI-006; the others belong to other areas. (Rust app: no "Tags" item — tags are dropped, PLAN D21.)
- **Where:** `src/renderer/src/components/ActivityBar.tsx`
- **Uses:** `window.studio.getVersion` → `app:version` (fetched once on mount for About)

### NAV-005 Side panel header and filter
- **What:** The docked panel shows the selected view's title (Explorer / Source Control / Skills / MCP Servers) and header buttons: Search (all views), Refresh (Explorer, Skills), Collapse All (Explorer, Source Control). Search opens a filter row whose placeholder depends on the view ("Filter files / changes / skills / servers"). It has a clear (×) button, and Escape closes it. The filter resets when you switch views. Without a workspace, the body shows "No project open" (MCP is the exception: it shows the active session's servers).
- **Where:** `src/renderer/src/components/RightPanel.tsx`
- **Uses:** renderer only (view bodies belong to the files/git/skills areas)

### NAV-006 Side panel follows the active tab's workspace
- **What:** For a chat tab, the panel shows the session's workspace: the most specific open folder containing its cwd on the same host. If no open folder contains it, the app roots a provider at the session cwd. For file/diff tabs it uses their own workspace. For browser/terminal tabs with none, it uses the active session's workspace. With no tab open, it uses the first open workspace.
- **Where:** `src/renderer/src/App.tsx` (`activeWorkspace`, `sessionWorkspace`), `src/renderer/src/workspace.ts`
- **Uses:** `window.studio.ensureProjectForSession` → `project:ensureForSession`

### NAV-007 Resizable panels (sashes)
- **What:** A 4px vertical drag handle sits between columns. It highlights on hover/drag and shows an ew-resize cursor while dragging. The side panel width defaults to 340px and is clamped to between 170px and 40% of the window; it is not persisted. The roster width defaults to 220px and is clamped to between 160px and a third of the window; it is persisted.
- **Where:** `src/renderer/src/components/Sash.tsx`, `src/renderer/src/App.tsx` (`clampWidth`, `clampRosterWidth`)
- **Uses:** localStorage `agent-studio.view-prefs` (`rosterWidth`)

### NAV-008 Maximize editor
- **What:** Hides the activity bar, side panel and roster so the editor area fills the row. Toggle it from the title bar session actions, by double-clicking any editor tab, or (when no session is active) with the editor toolbar's screen-full button. It can only turn on while tabs exist, and switches off automatically when the last tab closes. Not persisted.
- **Where:** `src/renderer/src/tabs-store.ts` (`toggleMaximize`), `src/renderer/src/App.tsx`, `components/TitleBar.tsx`, `components/EditorArea.tsx`
- **Uses:** renderer only

### NAV-009 Sessions board toggle
- **What:** Ctrl/Cmd+Space (or the activity bar board button, or the palette command) toggles the full-window sessions board over the panels. Opening any tab closes the board automatically. The board's own Escape handling and contents belong to the sessions area.
- **Where:** `src/renderer/src/App.tsx`, `components/SessionsBoard.tsx` (sessions area)
- **Uses:** renderer only

### NAV-010 Quick Open (files)
- **What:** Ctrl/Cmd+P toggles a centred picker that fuzzy-searches every file of the *active* workspace. It shows "Loading…" while the list arrives and "No matching files" when nothing matches. Each row has a file icon, the file name and the directory, with matched characters highlighted (plus the workspace name when there are several). Results are capped at 200. With an empty query it lists the first 200 files. Up/Down move, Enter opens the file as a kept (non-preview) tab, Escape or a click outside closes it.
- **Where:** `src/renderer/src/components/QuickOpen.tsx`, `src/renderer/src/fuzzy.ts`, `components/highlight.tsx`
- **Uses:** `window.studio.listFiles` → `fs:listFiles`

### NAV-011 Command palette
- **What:** Ctrl/Cmd+Shift+P toggles the palette on its command list: "New Session", "Go to Session" (only when sessions exist, opens the switcher), "Open Sessions Board". The New-session buttons (board title bar "New", board host column) open it directly on the target step. Typing fuzzy-filters the rows. Matches on the label rank above matches on detail/badge, and only label matches are highlighted. Results are capped at 200; "No matches" shows when nothing matches. Up/Down/Enter navigate, and a click outside closes it.
- **Where:** `src/renderer/src/components/CommandPalette.tsx`, `src/renderer/src/App.tsx`
- **Uses:** renderer only

### NAV-012 Command palette: New Session target picker
- **What:** A "New Session [on host]" breadcrumb heads the list. Targets come in this order: open workspaces, then discovered projects, then folders of live sessions (de-duplicated by host + normalised path, each with a host badge "Local"/host), then "Browse folder…" for Local, then one for each connected remote host. If opened for a host from the board, only that host's rows show. Choosing a folder starts a session there. Local Browse opens the native folder picker. Remote Browse opens the remote folder picker in place. Escape, or Backspace on an empty query, goes back to the command list and clears the host scope.
- **Where:** `src/renderer/src/components/CommandPalette.tsx`, `src/renderer/src/App.tsx` (`newSessionAt`, `browseLocalForSession`)
- **Uses:** `window.studio.openLocalProject` → `project:openLocal`; `window.studio.ensureProjectForSession` → `project:ensureForSession`; `window.studio.acp.createSession` → `acp:create`; RemoteFolderPicker (SSH area)

### NAV-013 Session switcher
- **What:** Ctrl/Cmd+E toggles a picker of live sessions, most recently active first. Placeholder: "Go to session by name, project, host, or #PR / ticket". Ranking: an exact PR/ticket capture id/label match first, then a partial capture match (substring), then a fuzzy title match, then a fuzzy match on project/host. Matching captures show as badges. Rows show avatar, character + title (highlighted), project and host. Empty states: "No open sessions" / "No matching sessions". Enter opens the chat.
- **Where:** `src/renderer/src/components/SessionSwitcher.tsx`
- **Uses:** renderer only

### NAV-014 Global keyboard shortcuts
- **What:** Window-level capture-phase shortcuts take precedence over Monaco and focused inputs, and are ignored when Alt is held: Ctrl/Cmd+P Quick Open, Ctrl/Cmd+Shift+P command palette, Ctrl/Cmd+E session switcher, Ctrl/Cmd+Space board (the event is stopped so the editor doesn't open suggestions), Ctrl/Cmd+N new untitled file, Ctrl/Cmd+S save (only when a file tab is active). Escape closes pickers, menus and dialogs. Shortcuts owned by other areas: terminal Ctrl+Shift+C/V and Ctrl+Insert; Ctrl/Cmd+wheel zoom in the git graph; Ctrl/Cmd+S in the Skills manager editor; Escape on the board clears search, then closes it.
- **Where:** `src/renderer/src/App.tsx`, `components/ContextMenu.tsx`, `TerminalView.tsx`, `editors.tsx`, `SkillsManager.tsx`, `SessionsBoard.tsx`
- **Uses:** renderer only

### NAV-015 New untitled file (Ctrl/Cmd+N)
- **What:** Opens an empty `Untitled-N` buffer tab in the active workspace, owned by the active session. N is one more than the highest Untitled number currently open. With no workspace, the error banner says "Open a folder before creating a new file."
- **Where:** `src/renderer/src/App.tsx` (`newFile`)
- **Uses:** renderer only (editors area renders the buffer)

### NAV-016 Save / Save As (Ctrl/Cmd+S)
- **What:** Saves the active file tab's edited buffer. A file that was only viewed is not written. An untitled buffer opens a "Save As" prompt for a path relative to the workspace (placeholder "e.g. notes/todo.md — relative to the workspace"). The app writes the file there, replaces the untitled tab with a normal file tab and refreshes the file tree. Errors go to the error banner.
- **Where:** `src/renderer/src/App.tsx` (`saveActiveFile`, `commitSaveAs`), `components/Dialogs.tsx`
- **Uses:** `window.studio.writeFile` → `fs:writeFile`

### NAV-017 Cross-component "open session" routes
- **What:** These all open a session's chat tab: an "Open task" button on a task-update card in chat (a window `studio:open-session` CustomEvent), an OS notification click (NOTIF-003), and a link in an HTML preview to another project file (opens that file as a kept tab via `preview:open-file`).
- **Where:** `src/renderer/src/App.tsx`, `components/AppMessageCard.tsx`
- **Uses:** `window.studio.onNotificationActivate` ← `app:notification-activate`; `window.studio.onPreviewOpenFile` ← `preview:open-file`

### NAV-018 "Seen" tracking for the session on screen
- **What:** A session counts as viewed when its chat tab is in front, the board is closed and the window has focus. Viewing it clears its "done" marker, and an exited session leaves Needs you. Coming back to the window counts as viewing. The session's `lastViewed` time is stamped both when its chat comes on screen and when it leaves, which feeds Recent.
- **Where:** `src/renderer/src/App.tsx`, `src/renderer/src/needs-you.ts`, `src/renderer/src/recent-sessions.ts`
- **Uses:** localStorage `agent-studio.view-prefs` (`lastViewed`)

## Global UI

### UI-001 Error banner
- **What:** A full-width red strip under the running strip showing the latest app-level error (a new error replaces the old one), with an × to dismiss. Errors come from opening folders, creating or killing sessions, SSH reconnects, saving files, and similar. The component also supports an orange "warning" tone and a clickable strip; App doesn't use these today.
- **Where:** `src/renderer/src/components/Banner.tsx`, `src/renderer/src/App.tsx` (`error` state)
- **Uses:** renderer only

### UI-002 Toasts
- **What:** Non-blocking notifications stacked bottom-right, just above the status bar, max width 360px. Kinds: info, warn, danger. Each auto-dismisses after 12s and has an × button. A toast with long details shows a "Details" button that opens a modal with the message as title, the full text in a scrollable monospace block, and Close. Toasts are not persisted. They are raised by the usage warnings, file tree, git branch switcher, skills, MCP and editor area.
- **Where:** `src/renderer/src/components/Toasts.tsx`, `Toasts.css`, `src/renderer/src/toast-store.ts`
- **Uses:** renderer only

### UI-003 Context menu
- **What:** A custom menu drawn at the pointer and nudged back inside the viewport. Rows can be actions (optional ✓ check and icon), disabled rows (greyed, not clickable), separators, or submenus. A submenu row has a › arrow and opens on hover or click, flipping left if it would run off-screen. The menu closes on an outside mousedown, another right-click, Escape, or choosing an item. A failing action is logged and does not crash the UI.
- **Where:** `src/renderer/src/components/ContextMenu.tsx`
- **Uses:** renderer only

### UI-004 Prompt dialog
- **What:** A small modal with a title, a text input (focused, with the file-name part before the extension preselected), and Cancel / submit buttons. Submit is disabled while the trimmed value is empty. Enter submits the trimmed value, Escape or a click outside cancels. Used by Save As and by other areas (rename, new file/folder).
- **Where:** `src/renderer/src/components/Dialogs.tsx` (`PromptDialog`)
- **Uses:** renderer only

### UI-005 Confirm and error dialogs
- **What:** The confirm dialog shows a message, an optional detail, Cancel, and a confirm button (focused, red when `danger`). The error dialog shows "Operation failed" with an error icon, the message, and OK. A click on the overlay outside either dialog cancels/closes it.
- **Where:** `src/renderer/src/components/Dialogs.tsx` (`ConfirmDialog`, `ErrorDialog`)
- **Uses:** renderer only

### UI-006 About dialog
- **What:** Opened from Manage → About. It shows "Agent Studio", "Version <app version>" ("—" if unknown), "Desktop workspace for Claude Code agents.", the Vecteezy animal-face attribution credit, and an OK button.
- **Where:** `src/renderer/src/components/Dialogs.tsx` (`AboutDialog`), `components/ActivityBar.tsx`
- **Uses:** `window.studio.getVersion` → `app:version`

### UI-007 Root error boundary
- **What:** If rendering throws anywhere in the app, the whole window shows a fallback instead of a blank screen: "Agent Studio hit an unexpected error.", the error message in monospace, "Try again" (re-render) and "Reload" (reload the window). The error is logged to the console.
- **Where:** `src/renderer/src/components/ErrorBoundary.tsx`, `src/renderer/src/main.tsx`
- **Uses:** renderer only

### UI-008 Inline error boundary for editor tabs
- **What:** Each editor tab's content, and the active tab view, is wrapped in an inline boundary. A crash there shows "This view failed to render." plus the message and "Try again" inside the pane only. It clears automatically when the active tab changes.
- **Where:** `src/renderer/src/components/ErrorBoundary.tsx`, `components/EditorArea.tsx`
- **Uses:** renderer only

### UI-009 Stray file drop guard
- **What:** Dropping files anywhere other than a registered drop zone (the Files tree) does nothing. Without this guard, the window would navigate to or open the dropped file.
- **Where:** `src/renderer/src/main.tsx`
- **Uses:** renderer only

## Theming

### THEME-001 Colour theme picker
- **What:** A sun/moon button in the activity bar (tooltip "Select Color Theme") opens a menu beside it listing the built-in themes, "Light Modern" and "Dark Modern", with a ✓ on the current one. Choosing one re-themes the whole app live, Monaco editors included, with no reload. (A title-bar variant exists but is only shown with the old sessions sidebar enabled.)
- **Where:** `src/renderer/src/components/ThemePicker.tsx`, `src/renderer/src/theme/index.ts`, `theme/themes/*.json`
- **Uses:** localStorage `studio.colorTheme`

### THEME-002 Theme persistence and startup
- **What:** The chosen theme id is saved and applied before first paint. The default is `light-modern`. An unknown stored id falls back to the first theme. If applying the theme throws, the app keeps its CSS defaults instead of white-screening.
- **Where:** `src/renderer/src/theme/index.ts` (`initTheme`, `getStoredThemeId`), `src/renderer/src/monaco.ts`
- **Uses:** localStorage `studio.colorTheme`

### THEME-003 VS Code colour resolution
- **What:** Themes are flattened VS Code theme JSONs. Every registered VS Code colour (base, list, menu, input, editor, misc, plus git-decoration and chat colours registered by the app) is resolved for the theme, following VS Code's defaults and derivations. Each colour becomes a `--vscode-*` CSS variable on the root, and the native colour-scheme is set to light or dark. Token colours are mapped from TextMate scopes to Monaco's Monarch token names to build the editor theme.
- **Where:** `src/renderer/src/theme/resolve.ts`, `theme/registry.ts`, `theme/extra-colors.ts`, `theme/tokens.ts`, `theme/types.ts`
- **Uses:** renderer only
- **GPUI:** hard in GPUI — depends on VS Code's colour registry and derivation functions shipped inside monaco-editor; the defaults table and transforms (transparent, lighten, ifDefinedThenElse…) must be ported, and the Monaco token mapping replaced

### THEME-004 Session tag colour palette per theme — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (dropped from the rewrite 2026-12-29, user doesn't use tags; PLAN D21). The Electron code stays. Keep the ID; do not reuse it.
- **What:** Nine tag colours (red, orange, amber, green, teal, blue, purple, pink, grey) are registered as theme colours `studio.tag.<name>`. Each has a dark value and a darker light value chosen for at least 4.3:1 contrast on light sidebars. High-contrast themes reuse their base's values.
- **Where:** `src/renderer/src/theme/tag-colors.ts` (consumed by `tags-store.ts`, sessions area)
- **Uses:** renderer only

## Persistence & view prefs

### PREF-001 View-preferences store
- **What:** Per-machine view state is kept in one localStorage entry (versioned, currently v2): `pinnedSessions`, `pinnedMeta`, `unreadSessions`, `sessionTag`, `focusMode`, `changesViewMode` (list/tree), `activeBarVisible` (default true), `rosterWidth` (default 220), `lastViewed`. Migrating from v1 drops the legacy `hiddenSessions`, `hiddenProjects` and `showHidden` keys.
- **Where:** `src/renderer/src/view-prefs-store.ts`
- **Uses:** localStorage `agent-studio.view-prefs`

### PREF-002 Pinned-session metadata cache
- **What:** For each pinned session, the last known name, cwd and host are copied from the live session list. A pinned remote session can then still be shown (dimmed, reconnectable) after a restart or while its host is offline. Unpinning drops the cached entry.
- **Where:** `src/renderer/src/App.tsx` (rememberPinned effect), `view-prefs-store.ts`
- **Uses:** localStorage `agent-studio.view-prefs` (`pinnedMeta`)

### PREF-003 Last-viewed recency list
- **What:** Stores a timestamp per session, set each time its chat comes on screen or leaves it. Only the newest 30 are kept. This drives the Recent cards.
- **Where:** `src/renderer/src/recent-sessions.ts` (`stampViewed`, `LAST_VIEWED_KEEP`), `view-prefs-store.ts`
- **Uses:** localStorage `agent-studio.view-prefs` (`lastViewed`)

### PREF-004 Safe pruning of stale per-session state
- **What:** When sessions disappear, the app drops their pins, pin metadata, unread flags, tags, lastViewed entries, drafts, captures, character assignments, bookmarks, attention markers and chat tabs. This runs only after three conditions hold: the engine has reported its sessions at least once, saved SSH hosts have finished reconnecting, and every remembered remote host is connected. This stops an offline host's sessions from being wiped on restart.
- **Where:** `src/renderer/src/App.tsx` (prune effect), `view-prefs-store.ts` (`pruneSessions`)
- **Uses:** all the persisted stores listed in PREF-005

### PREF-005 What persists across restarts
- **What:** Persisted in localStorage: `studio.colorTheme` (theme), `agent-studio.view-prefs`, `agent-studio.tags`, `agent-studio.characters`, `agent-studio.captures`, `agent-studio.recent-commands`, `agent-studio.bookmarks` (the last five belong to other areas). Saved SSH hosts are reconnected on startup (SSH area). Not persisted: window size/position, open tabs, open workspaces, side-panel width/visibility, selected activity view, board open state, maximize state, composer drafts, toasts.
- **Where:** `src/renderer/src/view-prefs-store.ts`, `theme/index.ts`, `tags-store.ts`, `characters-store.ts`, `capture-store.ts`, `acp/command-history.ts`, `acp/bookmarks-store.ts`, `tabs-store.ts`, `acp/drafts-store.ts`
- **Uses:** localStorage (Electron sessionData = `<appData>/agent-studio` on macOS)

## Notifications & badge

### NOTIF-001 "Finished" OS notification
- **What:** When a session goes from working to idle (a finished turn) while the app window is *not* focused, a native notification appears. Title: the session name (or "Claude Code"). Body: "Finished responding." This applies to every session, including background ones. Nothing is sent while the window is focused. Nothing appears if the OS doesn't support notifications.
- **Where:** `src/renderer/src/App.tsx` (claudeStatus watcher), `src/renderer/src/notify.ts`, `src/main/ipc.ts` (`app:notify`)
- **Uses:** `window.studio.notify` → `app:notify`

### NOTIF-002 "Waiting" OS notification
- **What:** When a session moves into waiting (e.g. a permission prompt) from a known, different prior status while the window is unfocused, a notification says "Waiting for your input." Sessions that are already waiting when the app starts don't notify.
- **Where:** `src/renderer/src/App.tsx`, `src/renderer/src/notify.ts`
- **Uses:** `window.studio.notify` → `app:notify`

### NOTIF-003 Notification click
- **What:** Clicking a notification dismisses all outstanding ones, restores the window if minimized, shows and focuses it, and opens that session's chat.
- **Where:** `src/main/ipc.ts` (`app:notify` click), `src/renderer/src/App.tsx`
- **Uses:** `app:notification-activate` → `window.studio.onNotificationActivate`

### NOTIF-004 Auto-dismiss on return
- **What:** Whenever the window gains focus by any route (alt-tab, dock, click), every outstanding session notification is closed.
- **Where:** `src/main/index.ts` (`focus` handler), `src/main/ipc.ts` (`dismissAllNotifications`)
- **Uses:** main process only

### NOTIF-005 Dock / launcher badge
- **What:** The app icon badge shows the number of sessions that need you (the board's count; snoozed prompts excluded). 0 clears it. It works on the macOS dock, and on the Linux Unity launcher where supported.
- **Where:** `src/renderer/src/App.tsx`, `src/main/ipc.ts` (`app:badge`), `useBoardNeedsCount` in `components/SessionsBoard.tsx`
- **Uses:** `window.studio.setBadgeCount` → `app:badge`

## Status bar

### STATUS-001 Status bar layout and plan label
- **What:** A bottom bar split into three segments. The left segment matches the activity bar plus the side panel's width (zero when maximized) and shows the plan label, e.g. "Claude Pro" / "Claude Max", from the account's subscription type. The centre segment starts at the editor column. The right segment holds transfers.
- **Where:** `src/renderer/src/components/StatusBar.tsx`
- **Uses:** usage detail via `window.studio.acp.getUsage` → `acp:getUsage`

### STATUS-002 Branch indicator
- **What:** When the active workspace is a git repo, shows a branch icon and the current branch name. It refetches when the workspace changes, on window focus, on becoming visible, and every 5s while visible. The tooltip is "On branch X — click to switch or pull". A click opens the branch switcher (git area).
- **Where:** `src/renderer/src/components/StatusBar.tsx`, `components/BranchSwitcher.tsx` (git area)
- **Uses:** `window.studio.gitStatus` → `git:status`

### STATUS-003 Graph and Terminal buttons — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (dropped from the rewrite 2026-12-28, user rarely uses it; PLAN D18). The Electron code stays. Keep the ID; do not reuse it.
- **What:** Shown when there is an active workspace. "Graph" opens (or focuses) that workspace's Git Graph tab. "Terminal" opens a new terminal tab in the workspace root each time, numbered per session and workspace ("Terminal", "Terminal 2", …). Both tabs are owned by the active session.
- **Where:** `src/renderer/src/components/StatusBar.tsx` (terminal/git-graph tabs: other areas)
- **Uses:** renderer only

### STATUS-004 Usage summary button
- **What:** Shows the active session's Claude login: the email (shortened to 24 chars, keeping the domain) · a coloured dot (warn at ≥75%, danger at ≥90%, by the highest window) · `5h N% · 7d M%`. Before data arrives it reads "Usage…", or "Usage —" when no data is available. The login comes from the active session's host and account, falling back to the active workspace's host. Usage for the local login, each connected host, and each account a session uses is polled once at start and then every 5 minutes.
- **Where:** `src/renderer/src/components/StatusBar.tsx`, `src/renderer/src/acp/usage-store.ts`, `src/renderer/src/App.tsx` (polling)
- **Uses:** `window.studio.acp.getUsage` → `acp:getUsage`

### STATUS-005 Usage popover
- **What:** Clicking the usage button refreshes the numbers and opens a popover above it: "Subscription usage" + email, then a bar for each window present: "Session (5h)", "Weekly (7d)", "Weekly Opus", "Weekly Sonnet". Each bar shows its percentage, a meter coloured at the 75/90 thresholds, and "Resets in Nm/Nh/Nd" (or "Resets now"). If extra usage credits are above zero, an "Extra usage" row shows them. With no data: "Usage data unavailable." It closes on an outside click or a second click.
- **Where:** `src/renderer/src/components/StatusBar.tsx` (`UsageBar`, `fmtResets`)
- **Uses:** `window.studio.acp.getUsage` → `acp:getUsage`

### STATUS-006 Usage threshold toasts
- **What:** When any polled login's peak utilisation first reaches 50% or 75%, a toast says "Claude usage [for email] [on host] has reached N% of the <window> limit." It is a warn toast at 50 and a danger toast at 75. Each band warns only once, and warns again only after usage drops back below it.
- **Where:** `src/renderer/src/acp/usage-warnings.ts`
- **Uses:** renderer only (reads usage store)

### STATUS-007 Transfer indicator
- **What:** While uploads or downloads run, the right segment shows a cloud up/down icon and `name NN%` for the latest transfer. When the total size is unknown it shows the bytes moved instead (B/KB/MB…). A `(+N)` suffix counts the other transfers. The tooltip is "Uploading/Downloading name".
- **Where:** `src/renderer/src/components/StatusBar.tsx` (`TransferIndicator`), `src/renderer/src/transfer-store.ts`, `src/renderer/src/App.tsx`
- **Uses:** `window.studio.onTransferProgress` ← `fs:progress`
# Sessions, roster, board, agents, accounts — feature inventory

Scope: session lifecycle, the right-hand roster, the sessions board, pins, tags,
ticket patterns, characters, agents, Claude accounts / usage, session links.
Preload API is exposed as `window.studio` (`contextBridge.exposeInMainWorld('studio', …)`).
Engine commands are the `ISessionManagerClient` methods called from `src/main/acp-ipc.ts`
(`e.sm.<method>`), on the engine of the session's host (`local` or `ssh:<user@host>`).

Cross-links (inventoried elsewhere): title bar / session pill / RunningBar strip / command
palette / session switcher (Ctrl/Cmd+E) → app-shell inventory; chat thread, composer,
stop/cancel turn, permission prompts, task-update cards, reading bookmarks UI → chat
inventory; SSH connect / remote hosts dialog / host reconnect backoff, terminal, in-app
browser tabs, worktree chip git probe → files/git/terminal/SSH inventory.

## Session lifecycle

### SESS-001 Start a new session from the New Session picker
- **What:** "New session" (title bar button, palette "New Session", board column actions) opens the command palette on its *targets* step listing, in order: open folders, then discovered on-disk projects (all hosts), then folders of live sessions not already listed (deduped by host+path), then a "Browse folder…" entry for Local and one per connected remote host; each shows a host badge ("local" or hostname). Picking a target reuses a matching open workspace or registers a provider for the folder (`ensureProjectForSession`), creates the live session on that host, and opens its chat tab. When opened from a board column the list is filtered to that host only. There is no model or account choice at creation (model is changed later in the composer; accounts apply only to agents).
- **Where:** `src/renderer/src/App.tsx` (`newSession`, `newSessionAt`), `src/renderer/src/components/CommandPalette.tsx` (targets), `src/renderer/src/components/SessionsBoard.tsx`
- **Uses:** `window.studio.acp.createSession` → `acp:create` → engine `create({cwd,name})`; `window.studio.ensureProjectForSession`; `window.studio.acp.listProjects` → `acp:listProjects` → engine `listProjects`

### SESS-002 Browse a folder to start a session
- **What:** "Browse folder… (Local)" opens the native folder picker; the chosen folder is added as an open workspace and a session is started in it. "Browse folder…" for a remote host opens the remote folder picker overlay; the chosen folder starts a session on that host. Cancel creates nothing.
- **Where:** `src/renderer/src/App.tsx` (`browseLocalForSession`), `src/renderer/src/components/CommandPalette.tsx`, `src/renderer/src/components/RemoteFolderPicker.tsx`
- **Uses:** `window.studio.openLocalProject`; then `acp:create` → engine `create`

### SESS-003 New-session pane with first prompt (dormant) — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (decision 2026-12-25). It is unreachable in the Electron app today; its code stays there. Keep the ID; do not reuse it.
- **What:** A "New session in <folder> with Agent" pane with a "Pitch your idea" textarea; Enter (without Shift) or Send creates a session in the workspace, opens its chat, closes the pane and sends the text as the first prompt. Disabled ("Open a folder to start") with no folder; a "Folder" button opens the local folder picker. The Agent/Auto/Approvals/Branch chips are static. No current code path opens a `new-chat` tab, so the pane is unreachable in the shipped UI.
- **Where:** `src/renderer/src/components/ChatCard.tsx`, `src/renderer/src/components/EditorArea.tsx`, `src/renderer/src/App.tsx` (`createSession`), `src/renderer/src/tabs-store.ts` (`newChatTabId`)
- **Uses:** `acp:create` → engine `create`; `window.studio.acp.prompt` → `acp:prompt` → engine `prompt`

### SESS-004 Open a session's chat
- **What:** Selecting a session anywhere (roster row, board card/pin, RunningBar card, switcher, OS notification click, "Open task" on a task card) opens (or focuses) its chat tab `chatTabId(sid)`; the tab is tagged with the open workspace containing the session's cwd, else `''`. Opening any tab closes the board. If no open folder contains the session, a provider is rooted at the session's cwd so the side panel follows it.
- **Where:** `src/renderer/src/App.tsx` (`openChat`, `OPEN_SESSION_EVENT` listener, `onNotificationActivate`), `src/renderer/src/components/AppMessageCard.tsx`
- **Uses:** `window.studio.onNotificationActivate` ← `app:notification-activate`; `window.studio.ensureProjectForSession`; attach happens in the chat view (`acp:attach` → engine `snapshot`)

### SESS-005 Resume a past conversation from disk history — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (decision 2026-12-25). It is unreachable in the Electron app today; its code stays there. Keep the ID; do not reuse it.
- **What:** A history row ("Resume this conversation") creates a new live session in the project's folder named after the conversation title, then resumes that Claude conversation into it and opens the chat. History = conversations under `~/.claude/projects` on each connected host that no live session is backing (matched by `acpSessionId`), newest `mtime` first. Only reachable from the legacy sessions sidebar (ROSTER-015), which is switched off.
- **Where:** `src/renderer/src/App.tsx` (`openConversation`), `src/renderer/src/components/SessionsPanel.tsx` (`ConvRow`)
- **Uses:** `acp:create` → engine `create({cwd,name})`; `window.studio.acp.resumeConversation` → `acp:resumeConversation` → engine `resumeConversation`

### SESS-006 Session context menu
- **What:** Right-click on a roster row, board card or pin tile (and the title bar "…" button, opening below it) shows, in order: Pin/Unpin; Mark as unread/Mark as read; Tag ▸; Character ▸; Agent settings… (agent sessions only); Delete agent… (agent front chat only, not tasks); —; Rename; Regenerate title; Restart session; Make Controller Session / Remove Controller Role (local sessions only); —; Delete Session. Regenerate/Restart/Controller are disabled while one of those is running, and the row's status line shows "restarting…" / "generating title…". Menu clicks don't open the session underneath. (Rust app: the menu is drawn by the app — D9, 2026-12-27; it has no Tag ▸ — tags are dropped, D21, 2026-12-29.)
- **Where:** `src/renderer/src/components/session-actions.tsx` (`useSessionMenu`), `src/renderer/src/components/SessionRoster.tsx`, `src/renderer/src/components/SessionsBoard.tsx`, `src/renderer/src/components/TitleBar.tsx`
- **Uses:** renderer only (items call the IPCs in SESS-007..011, BOARD-012, BOARD-013, TAG-001, CHAR-003, AGENT-004/005)

### SESS-007 Rename a session inline
- **What:** "Rename" swaps the title for an input prefilled with the name (roster row, board card, or title bar pill). Enter or blur commits the trimmed value; Escape cancels; an empty or unchanged value does nothing. A manual rename locks the title (`titleLocked`) so Claude's generated title no longer overrides it.
- **Where:** `src/renderer/src/components/session-actions.tsx` (`commitRename`), `src/renderer/src/components/SessionRoster.tsx`, `src/renderer/src/components/SessionsBoard.tsx`, `src/renderer/src/components/TitleBar.tsx`
- **Uses:** `window.studio.acp.rename` → `acp:rename` → engine `rename`

### SESS-008 Regenerate a session title
- **What:** "Regenerate title" asks the engine to produce a new title from the conversation; while pending the row/card status reads "generating title…" and the item is disabled. **Rust app (decided 2026-12-27, D9):** when the engine returns no title, a warning toast "Couldn't generate a title" shows (Electron is silent); intended behaviour.
- **Where:** `src/renderer/src/components/session-actions.tsx`
- **Uses:** `window.studio.acp.regenerateTitle` → `acp:regenerateTitle` → engine `regenerateTitle`

### SESS-009 Restart a session
- **What:** "Restart session" re-spawns the session's adapter so it re-reads host-side config (e.g. new MCP servers); an in-flight turn is dropped and the conversation reloads (main re-binds the event forwarder and pushes a resync snapshot). Status reads "restarting…" meanwhile.
- **Where:** `src/renderer/src/components/session-actions.tsx`, `src/main/acp-ipc.ts` (`restartSid`)
- **Uses:** `window.studio.acp.restart` → `acp:restart` → engine `restart` + `snapshot`; push `acp:resync`

### SESS-010 Controller session role
- **What:** One local session at a time can be the "controller", which gets the agent-studio MCP tools to see and drive other sessions. "Make Controller Session" sets it (any previous controller loses it), "Remove Controller Role" clears it; live sessions whose role changed are restarted. Remote sessions don't offer the item (main also rejects with "Only a session on this machine can be the controller"). Controller sessions show a network badge ("Controller session: can see and drive other sessions") on cards, pins, the title pill and legacy rows.
- **Where:** `src/renderer/src/components/session-actions.tsx`, `src/renderer/src/components/SessionsPanel.tsx` (`ControllerBadge`), `src/main/acp-ipc.ts`
- **Uses:** `window.studio.acp.setController` → `acp:setController` → engine `setController`, then `restart` per changed live session

### SESS-011 Delete (kill) a session
- **What:** "Delete Session" asks "Delete this session?" / "This permanently ends the agent for “<name>”." with a danger "Delete" button. Confirming ends the session on its engine; when it drops out of the pushed list its chat tab closes and its local state is pruned (SESS-013). Errors show in the app's error banner. There is no separate archive or fork action in the app.
- **Where:** `src/renderer/src/components/session-actions.tsx`, `src/renderer/src/App.tsx` (`deleteSession`), `src/main/acp-ipc.ts`
- **Uses:** `window.studio.acp.kill` → `acp:kill` → engine `kill`

### SESS-012 Live session list across hosts
- **What:** On startup the app seeds the list with `listSessions` (connects every known host first) and then follows `acp:sessions` pushes; main merges every connected host's list, decorating each session with `host`. A session carries status `running | suspended | exited`, `claudeStatus` `idle | working | waiting`, optional `schedule` (loop/crons), `agentId`/`agentTask`, `accountId`, `controller`, timestamps. Suspended sessions are shown as "Suspended" and resume when attached.
- **Where:** `src/renderer/src/App.tsx`, `src/renderer/src/acp/sessions-store.ts`, `src/main/acp-ipc.ts`, `src/shared/acp.ts`
- **Uses:** `window.studio.acp.listSessions` → `acp:list` → engine `list` (all hosts); `window.studio.acp.onSessions` ← `acp:sessions`; `onEngineStatus` ← `acp:engine-status`

### SESS-013 Prune local state for gone sessions
- **What:** When the list changes, chat tabs, view prefs (pins, pin metadata, unread, tags, last-viewed), drafts, cached captures, character assignments, bookmarks and attention markers are dropped for session ids no longer live. Pruning only runs after the engine has reported at least once, saved hosts have finished reconnecting, and every remembered remote host is `connected` — so a host that's still offline doesn't lose its pins.
- **Where:** `src/renderer/src/App.tsx`, `src/renderer/src/view-prefs-store.ts`, `src/renderer/src/capture-store.ts`, `src/renderer/src/characters-store.ts`, `src/renderer/src/acp/bookmarks-store.ts`, `src/renderer/src/acp/sessions-store.ts`
- **Uses:** localStorage `agent-studio.view-prefs`, `agent-studio.captures`, `agent-studio.characters`, `agent-studio.bookmarks` (+ drafts/tabs stores)

### SESS-014 OS notifications for background sessions
- **What:** While the window is not focused, a session going working→idle raises a native notification "<name>" / "Finished responding."; one going to waiting (from a known non-waiting status) raises "Waiting for your input.". Clicking restores/focuses the window and opens that session; all outstanding notifications are dismissed on click or when the window regains focus. Nothing is sent while the window is focused.
- **Where:** `src/renderer/src/App.tsx`, `src/renderer/src/notify.ts`, `src/main/ipc.ts`
- **Uses:** `window.studio.notify` → `app:notify`; `app:notification-activate`

## Roster and needs-you

### ROSTER-001 Roster panel: show/hide and width
- **What:** A "Sessions" roster sits at the right of the window (outside the board and when the editor isn't maximized). The title bar toggle shows/hides it; while hidden the toggle shows a badge with the number of *other* sessions that need you. Its width is dragged by a sash, clamped to 160px..max(160, window/3), default 220. Visibility and width persist.
- **Where:** `src/renderer/src/components/SessionRoster.tsx`, `src/renderer/src/components/TitleBar.tsx` (`ActiveBarToggle`), `src/renderer/src/App.tsx` (`clampRosterWidth`), `src/renderer/src/view-prefs-store.ts`
- **Uses:** localStorage `agent-studio.view-prefs` (`activeBarVisible`, `rosterWidth`)

### ROSTER-002 "Open the board" shortcut
- **What:** The first roster row "Open the board · Every session at a glance" opens the sessions board.
- **Where:** `src/renderer/src/components/SessionRoster.tsx`
- **Uses:** renderer only

### ROSTER-003 Needs you section
- **What:** Lists every session that needs you (ROSTER-011), excluding board-snoozed prompts, in session-list order (not re-sorted, so rows don't jump), with a count. When neither Needs you nor Scheduled has rows it shows "Nothing waiting on you.". The current session is included and highlighted.
- **Where:** `src/renderer/src/components/SessionRoster.tsx` (`useActiveSessions`), `src/renderer/src/needs-you.ts`
- **Uses:** renderer only

### ROSTER-004 Scheduled section
- **What:** Sessions not needing you and not working but with a loop or cron armed are listed under "Scheduled" with a count. Their status reads e.g. "Looping · next in 5m" / "Scheduled · next in 2h" (soonest known fire time); the row tooltip adds full lines like "Looping — next check in 5m: <reason>", "Scheduled <cron>: <prompt>", "Reminder in 3h: <prompt>".
- **Where:** `src/renderer/src/components/SessionRoster.tsx`, `src/renderer/src/session-format.ts` (`scheduleShort`, `scheduleLabel`, `untilLabel`)
- **Uses:** renderer only

### ROSTER-005 Team section grouped by character
- **What:** "Team" lists every session with a character that isn't already in Needs you/Scheduled, grouped per character; running sessions stay here (marked running). Groups are ordered by their most recent activity (head sessions + tasks), ties and inactive groups in character-list order; within a group, newest activity first. Every agent gets a group even with nothing listed, unless its front chat is in an active section and it has no tasks. The header count = listed session rows + not-running agents. A "+" button on the header starts New agent.
- **Where:** `src/renderer/src/components/SessionRoster.tsx`, `src/renderer/src/roster-groups.ts` (`buildTeamGroups`, `teamCount`)
- **Uses:** localStorage `agent-studio.characters` (characters, assignments)

### ROSTER-006 Agent tasks nested under their agent
- **What:** An agent's task sessions are indented under the agent's group with smaller (24px) avatars and the task title (agent-name prefix stripped). If the agent's front chat is listed above, a compact header "<Agent> · ↑ Needs you · listed above" (or "Scheduled · listed above") stands in and opens the front chat on click; a character with only tasks and no agent gets a static "Tasks" header. A named non-task row shows its sub-line as the title; a task row shown flat shows "Task · <title>".
- **Where:** `src/renderer/src/components/SessionRoster.tsx` (`AgentHeader`, `Row`), `src/renderer/src/roster-groups.ts`
- **Uses:** renderer only

### ROSTER-007 Not-running agent row
- **What:** An agent with no front chat on this machine shows its avatar and name with "Not running · click to start"; clicking (or Enter) opens/starts its front chat (AGENT-006). Right-click offers "Agent settings…", "Export…" (AGENT-008), "Copy to host…" (AGENT-010) and "Delete agent…".
- **Where:** `src/renderer/src/components/SessionRoster.tsx` (`AgentRow`), `src/renderer/src/App.tsx` (`openAgentChat`)
- **Uses:** `window.studio.agents.open` → `agents:open` → engine `openAgent`

### ROSTER-008 Recent section
- **What:** Below Team, up to 12 sessions not shown anywhere above, newest activity (`lastAttachedAt || createdAt`) first, with a still avatar and status "Idle · 5m" / "Suspended · 2h" (or "Done · not viewed" for a finished unopened agent task).
- **Where:** `src/renderer/src/components/SessionRoster.tsx` (`RECENT_LIMIT`), `src/renderer/src/session-format.ts`
- **Uses:** renderer only

### ROSTER-009 Roster row status, dot and avatar motion
- **What:** Active rows (needs you / running / scheduled) show a status line and an animated avatar: waiting → "Needs your approval" (alert), exited → "Exited" (alert), done marker → "Done · not viewed" (hop once), scheduled & not working → schedule text (idle breathe), else "Running" (bob). A coloured dot on the avatar matches (running dot pulses). Avatars are 36px (24px for nested tasks). Enter or click opens; the current session is highlighted.
- **Where:** `src/renderer/src/components/SessionRoster.tsx` (`statusOf`, `Row`), `src/renderer/src/components/SessionRoster.css`
- **Uses:** renderer only
- **GPUI:** hard in GPUI — pulsing dot is a CSS keyframe animation (`acp-dot-pulse`); needs a native animation

### ROSTER-010 Roster row naming and tooltip
- **What:** A row's name is the character's name (if named) with the session title as sub-line, else the title; `#123` in titles renders in a mono face. The tooltip is "<character> — <full session name>\n<host> › <project folder>" plus schedule lines when armed. Host label is the part after `@` for remote, "local" otherwise.
- **Where:** `src/renderer/src/components/SessionRoster.tsx`, `src/renderer/src/components/SessionsPanel.tsx` (`renderTitle`), `src/renderer/src/session-format.ts` (`hostLabel`, `projectLabel`)
- **Uses:** renderer only

### ROSTER-011 Needs-you rules (attention model)
- **What:** A session needs you when it is waiting for an approval/form (unless snoozed with "Later" on the board, which lasts only until it stops waiting); when it finished a turn (working→idle) while not being watched, until viewed; or when it exited, until viewed. An agent's task sessions need you only while waiting — finished/exited tasks get a quiet "done" marker but aren't listed or counted. A new turn clears the done marker; leaving exited forgets "seen exited". Markers are per window, not persisted (lost on restart). The same definition drives roster, board, title-bar badge, RunningBar, activity-bar and dock badges. Lanes: needs > running (working) > scheduled > idle.
- **Where:** `src/renderer/src/needs-you.ts`, `src/renderer/src/acp/sessions-store.ts`, `src/renderer/src/App.tsx`
- **Uses:** renderer only (in-memory)

### ROSTER-012 Viewing a session marks it seen
- **What:** A session counts as watched only while its chat tab is the active tab, the board isn't covering it, and the window has focus. Watching clears its done marker and marks an exited session as seen; returning focus to the window while its chat is in front also counts. A turn finishing while watched never gets a done marker.
- **Where:** `src/renderer/src/App.tsx` (`viewedSid`, `windowFocused`), `src/renderer/src/needs-you.ts` (`markViewed`, `applySessions`)
- **Uses:** renderer only

### ROSTER-013 Recently-viewed ranking
- **What:** The renderer stamps a "last viewed" time for a session when its chat comes on screen and again when it leaves (keeping the 30 newest). The RunningBar's Recent cards show up to 3 live sessions by last-viewed (newest first), excluding the one on screen and ones already on the strip; never-viewed sessions fill remaining slots by engine activity.
- **Where:** `src/renderer/src/recent-sessions.ts`, `src/renderer/src/view-prefs-store.ts` (`stampViewed`), `src/renderer/src/App.tsx`, `src/renderer/src/components/RunningBar.tsx`
- **Uses:** localStorage `agent-studio.view-prefs` (`lastViewed`)

### ROSTER-014 Needs-you badges (activity bar and dock)
- **What:** The number of sessions needing you (excluding snoozed) is shown as a badge on the activity bar's board icon (tooltip "… — N need(s) you") and mirrored to the OS dock/launcher badge (0 clears it).
- **Where:** `src/renderer/src/App.tsx`, `src/renderer/src/components/ActivityBar.tsx`, `src/renderer/src/components/SessionsBoard.tsx` (`useBoardNeedsCount`), `src/main/ipc.ts`
- **Uses:** `window.studio.setBadgeCount` → `app:badge` (`app.setBadgeCount`)

### ROSTER-015 Legacy sessions sidebar (disabled) — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (decision 2026-12-25). It is unreachable in the Electron app today; its code stays there. Keep the ID; do not reuse it.
- **What:** A left sidebar (behind `SESSIONS_SIDEBAR = false`, currently off) with header buttons Search / New Session / Manage remote hosts and sections Needs you, Working, Pinned, Later, Recent (shown in that order, each with a count, collapsible by clicking the header). Needs you sorts waiting, then exited, then done, then by activity; Later = manually marked unread idle sessions; Recent merges idle + suspended sessions and on-disk history by time. Sections show 4 rows (Recent 10) then "Show N more"/"Show less". Rows show title, controller badge, up to 2 capture badges (+N), alarm icon, working green dot or blue unread dot, tag icon, folder, worktree chip, host, relative time. Offline pinned remote sessions appear dimmed ("reconnect"); empty state offers Open Folder / Connect SSH…; a collapsible Customizations list (Skills, Tags, Ticket Patterns, About).
- **Where:** `src/renderer/src/components/SessionsPanel.tsx`, `src/renderer/src/App.tsx` (`SESSIONS_SIDEBAR`)
- **Uses:** same as board/tags; `window.studio.getVersion`

### ROSTER-016 Legacy sidebar search — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (decision 2026-12-25). It is unreachable in the Electron app today; its code stays there. Keep the ID; do not reuse it.
- **What:** In the legacy sidebar the search box filters all sections by title, full cwd, host label, captured PR/ticket id or badge label, and tag name (history rows by title/cwd/host). Searching opens all sections and lifts row limits; "No matching sessions" when empty; Escape clears, then closes the box.
- **Where:** `src/renderer/src/components/SessionsPanel.tsx`
- **Uses:** renderer only

## Board

### BOARD-001 Open and close the sessions board
- **What:** A full-window board drawn over the panels (editors/terminals keep state). Toggled by Ctrl/Cmd+Space (captured before the editor), the activity bar's board icon, the roster's "Open the board" row and the palette's "Open Sessions Board". Escape clears the board search first, then closes (ignored while a menu or modal is open). Opening any tab or selecting a session closes it. While it's open the roster is hidden and the title bar shows board search and filters.
- **Where:** `src/renderer/src/components/SessionsBoard.tsx`, `src/renderer/src/App.tsx`, `src/renderer/src/components/ActivityBar.tsx`
- **Uses:** renderer only

### BOARD-002 Host columns
- **What:** One column for this machine first, then one per connected/remembered SSH host sorted by host label. The header shows a desktop/server icon, the label (tooltip host or "This machine"), a connection dot (Connected / Reconnecting… / Disconnected), the session count, and a summary like "1 running · 1 needs you · 5 idle" (non-zero lanes; "no sessions"), or "offline" / "reconnecting…".
- **Where:** `src/renderer/src/components/SessionsBoard.tsx` (`BoardColumn`, `countsLabel`)
- **Uses:** `acp:engine-status` → per-host status in `useSessionsStore.engineStatus`

### BOARD-003 Card ordering
- **What:** Within a column, cards sort by lane (needs you, running, scheduled, idle), snoozed waiting cards below ones still asking, then newest activity first.
- **Where:** `src/renderer/src/components/SessionsBoard.tsx` (`byUrgency`, `LANE_RANK`)
- **Uses:** renderer only

### BOARD-004 Idle cards collapse
- **What:** Active cards are never hidden; idle cards show up to max(3, 5 − active cards), with "Show N more idle" to expand and "Show less" to collapse again. While searching all idle cards are shown.
- **Where:** `src/renderer/src/components/SessionsBoard.tsx` (`CARD_CAP`, `MIN_IDLE`)
- **Uses:** renderer only

### BOARD-005 Board card content
- **What:** A card shows avatar, a mail icon if marked unread, a pin icon if pinned, the title (agent-name prefix stripped, `#123` mono, full name in tooltip), controller badge, alarm icon with schedule tooltip; a badge row with the character name chip and as many PR/ticket badges as fit then "+N"; a project line with tag icon, folder name (cwd tooltip) and worktree chip; and a status line with relative time (done cards use the completion time). Idle cards show "idle · 5m" / "suspended · 2h" instead. The current session's card is highlighted; waiting cards are styled "asking". Relative times re-render every 30s; worktree info refreshes every 60s. (Rust app: no tag icon — tags are dropped, PLAN D21.)
- **Where:** `src/renderer/src/components/SessionsBoard.tsx` (`BoardCard`), `src/renderer/src/components/SessionsBoard.css`
- **Uses:** renderer only (worktree probe via git-info store)
- **GPUI:** hard in GPUI — running status dots pulse with CSS keyframes; badge "fit" counting measures DOM widths with ResizeObserver

### BOARD-006 Card status texts
- **What:** Exited → "Exited — needs a restart" (agent task: "Exited", idle colour); waiting → "Waiting for your approval" or "Waiting — snoozed"; working → "Running · turn in progress"; done → "Done · not yet viewed"; armed schedule → "Scheduled"; while a menu action runs → "restarting…"/"generating title…".
- **Where:** `src/renderer/src/components/SessionsBoard.tsx` (`cardStatus`)
- **Uses:** renderer only

### BOARD-007 Review / Later on waiting cards
- **What:** A card waiting for approval (not snoozed) shows "Review" (opens the session) and "Later" (snooze: drops it from Needs me / Needs you counts until it stops waiting; kept for the app's lifetime only).
- **Where:** `src/renderer/src/components/SessionsBoard.tsx`, `src/renderer/src/acp/sessions-store.ts` (`snooze`)
- **Uses:** renderer only

### BOARD-008 Board filters
- **What:** Title-bar tabs "All", "Active only" (lane ≠ idle) and "Needs me" (needs lane, not snoozed); Active only and Needs me show live counts when non-zero. The filter persists while the app runs. Column empty texts: "No sessions yet", "Nothing needs you here", "No matches", "Nothing active".
- **Where:** `src/renderer/src/components/SessionsBoard.tsx` (`BoardFilters`, `useBoardStore`), `src/renderer/src/components/TitleBar.tsx`
- **Uses:** renderer only

### BOARD-009 Board search
- **What:** The title bar search ("Search sessions, projects, hosts", autofocus, clear ×) filters cards and pins case-insensitively by session name, full cwd, host label, captured PR/ticket id or label, or tag name (Rust app: not by tag name — tags are dropped, PLAN D21). Offline pins match by cached name/cwd/host. The query persists while the app runs.
- **Where:** `src/renderer/src/components/SessionsBoard.tsx` (`BoardSearch`)
- **Uses:** renderer only

### BOARD-010 Column host actions
- **What:** Each column ends with "+ New session on <label>" (disabled unless connected; opens the New Session picker scoped to that host) or, when offline, "Reconnect host". The "…" header menu offers "New session here" (enabled only when connected) and for remotes "Disconnect", or "Reconnect" + "Forget host" when offline. A trailing "Connect host…" button opens the SSH dialog.
- **Where:** `src/renderer/src/components/SessionsBoard.tsx`, `src/renderer/src/App.tsx` (`disconnectRemote`, `reconnectRemote`)
- **Uses:** `window.studio.sshDisconnect`, `window.studio.reconnectSsh` (SSH inventory)

### BOARD-011 Pinned strip
- **What:** Shown when any pinned session is live or cached on a known host: a "Pinned <total>" row of 212px tiles across all hosts (urgency order) with avatar, character name/role, title, status dot, controller badge, host, one-word status (Needs you / Snoozed / Running / Done / Scheduled / Exited / Idle / Suspended) and time. Tiles that don't fit collapse into "+N more"; "Show all pinned" wraps all, "Show less" collapses. Filter/search apply ("No pinned sessions match"). Tiles have the session context menu.
- **Where:** `src/renderer/src/components/SessionsBoard.tsx` (`PinnedStrip`, `PinTile`, `pinStatus`)
- **Uses:** localStorage `agent-studio.view-prefs` (`pinnedSessions`, `pinnedMeta`)

### BOARD-012 Pin / unpin a session
- **What:** "Pin"/"Unpin" in the session menu and the title bar pin button toggle a persisted pin. For pinned live sessions the app caches name/cwd/host so they can still be shown while their host is offline; unpinning drops the cache. Offline pinned tiles (only with filter All) are dimmed, labelled "Offline", click to reconnect the host, right-click → "Unpin".
- **Where:** `src/renderer/src/view-prefs-store.ts` (`togglePin`, `rememberPinned`), `src/renderer/src/components/SessionsBoard.tsx` (`OfflinePinTile`), `src/renderer/src/components/TitleBar.tsx`, `src/renderer/src/App.tsx`
- **Uses:** localStorage `agent-studio.view-prefs`

### BOARD-013 Mark as unread / read
- **What:** A manual, persisted "follow up" marker toggled from the session menu; viewing does not clear it. Marked sessions show a mail icon on board cards and the title pill (and in the legacy sidebar go to "Later" with a blue dot).
- **Where:** `src/renderer/src/view-prefs-store.ts` (`toggleUnread`), `src/renderer/src/components/SessionsBoard.tsx`, `src/renderer/src/components/session-actions.tsx`
- **Uses:** localStorage `agent-studio.view-prefs` (`unreadSessions`)

## Tags and ticket patterns

### TAG-001 Tag a session — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (dropped from the rewrite 2026-12-29, user doesn't use tags; PLAN D21). The Electron code stays. Keep the ID; do not reuse it.
- **What:** The Tag submenu (session menu, or the title bar tag button which drops it below) lists every tag with its coloured icon as a radio group, then "No tag" and "Manage tags…". Picking a tag replaces the current one; picking the current tag or "No tag" clears it. One tag per session, persisted. The title bar button shows the current tag's icon/colour (tooltip "Tag: <name>" or "Tag this session").
- **Where:** `src/renderer/src/components/session-actions.tsx` (`tagMenuItems`, `TagButton`), `src/renderer/src/view-prefs-store.ts` (`setSessionTag`)
- **Uses:** localStorage `agent-studio.view-prefs` (`sessionTag`)

### TAG-002 Built-in tags — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (dropped from the rewrite 2026-12-29, user doesn't use tags; PLAN D21). The Electron code stays. Keep the ID; do not reuse it.
- **What:** Six fixed tags always listed first: Bug (red), Feature (blue), In review (purple), Blocked (amber), Experiment (teal), Urgent (orange), each with its own glyph. They can't be renamed, recoloured or deleted (shown locked in the manager).
- **Where:** `src/renderer/src/tags-store.ts` (`BUILTIN_TAGS`)
- **Uses:** renderer only

### TAG-003 Manage custom tags — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (dropped from the rewrite 2026-12-29, user doesn't use tags; PLAN D21). The Electron code stays. Keep the ID; do not reuse it.
- **What:** The Tags dialog (gear menu → Tags, or "Manage tags…") lists built-ins read-only and "Your tags" ("None yet — …" when empty). "Add tag" appends a tag with an empty name (focused) and the first colour no tag uses (cycling once all 9 are used); each row has a name field (max 24, placeholder "Name (e.g. Refactor)"), 9 swatches (Red, Orange, Amber, Green, Teal, Blue, Purple, Pink, Grey) and delete, which also clears it from every session. Edits apply immediately. Unnamed tags display as "Untitled". Escape, backdrop or Done closes.
- **Where:** `src/renderer/src/components/TagsDialog.tsx`, `src/renderer/src/tags-store.ts`, `src/renderer/src/components/ActivityBar.tsx`
- **Uses:** localStorage `agent-studio.tags` (custom tags only; legacy hex colours mapped to ids on load)

### TAG-004 Tag display on sessions — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (dropped from the rewrite 2026-12-29, user doesn't use tags; PLAN D21). The Electron code stays. Keep the ID; do not reuse it.
- **What:** A tagged session shows the tag as a bare coloured icon (name in tooltip) leading the project line on board cards (and legacy rows/offline rows). Custom tags use a generic tag glyph. Colours are theme colours with per-theme values. A tag id whose definition was deleted renders nothing.
- **Where:** `src/renderer/src/components/SessionsPanel.tsx` (`SessionTagIcon`), `src/renderer/src/tags-store.ts` (`tagColorVar`)
- **Uses:** renderer only

### TAG-005 Ticket patterns (capture patterns) dialog
- **What:** "Ticket Patterns" (gear menu) lists URL patterns that turn conversation links into badges. The built-in "GitHub PR" (`^https?://github\.com/[^/]+/[^/]+/pull/(\d+)`, label `#$1`, kind PR) is read-only and locked. "Add pattern" adds name '', kind Ticket, regex '', label `$1`; rows edit name, kind (PR/Ticket), label template and regex inline; an invalid regex shows "Invalid regular expression."; a regex without a capture group warns "Add a ( ) capture group for the id — $1 uses group 1."; trash removes. Escape/backdrop/Done closes.
- **Where:** `src/renderer/src/components/CapturePatternsDialog.tsx`, `src/renderer/src/capture-store.ts`, `src/renderer/src/session-links.ts` (`isValidRegex`, `hasCaptureGroup`)
- **Uses:** localStorage `agent-studio.captures` (`patterns`; built-in always re-inserted first on load)

### TAG-006 PR / ticket capture badges
- **What:** Links found in a session's conversation (LINK-004) are classified against the patterns (first match wins; id = group 1, else whole match; label = template with `$1` replaced), deduped by pattern+id. Results are cached per session and persisted, so badges show for previously opened sessions after restart; recomputed when the thread changes (not mid-turn) or patterns change. Badges appear on board cards (fit to width, then "+N" with tooltip listing the rest), the title pill and legacy rows (max 2 + "+N"); clicking a badge opens its URL in a new system-browser window.
- **Where:** `src/renderer/src/session-links.ts` (`classifyUrl`, `extractCaptures`), `src/renderer/src/capture-store.ts`, `src/renderer/src/App.tsx` (`useCaptureSync`), `src/renderer/src/components/SessionsPanel.tsx` (`CaptureBadges`)
- **Uses:** localStorage `agent-studio.captures` (`capturesBySid`); `window.studio.links.openInWindow` → `links:openWindow`

## Agents

### AGENT-001 Create an agent
- **What:** "New agent" (roster Team "+", gear menu "New Agent…") opens a dialog: face preview with "Shuffle", Name (required; Enter submits, Escape cancels), "What it's for (optional)", "Lives on" (This computer or a configured SSH host; changing host clears folders and account), Allowed folders, Allow GitHub CLI, Claude account. "Create and set up" (shows "Creating…", inputs disabled) creates the agent's home and front chat on that host, creates a character with the name/role/face linked to the agent, assigns it to the front chat, closes the board and opens the chat, where the agent interviews you to write its ROLE.md. Errors (e.g. older engine: "This host is running an older Agent Studio engine without agents…") show inline.
- **Where:** `src/renderer/src/components/NewAgentDialog.tsx`, `src/renderer/src/App.tsx`, `src/main/acp-ipc.ts`
- **Uses:** `window.studio.agents.create` → `agents:create` → engine `createAgent`; localStorage `agent-studio.characters`

### AGENT-002 Allowed folders editor
- **What:** Lists folders the agent's sessions may use besides its home ("No folders yet: it can only use its own home."), each removable. Local host: "Add folder…" opens a native picker ("Allow a folder" / "Allow"). Remote host: type an absolute path and press Enter or Add. Trailing slashes are trimmed and duplicates ignored.
- **Where:** `src/renderer/src/components/AgentSettingsDialog.tsx` (`AllowedFoldersEditor`, `FOLDERS_HELP`)
- **Uses:** `window.studio.agents.pickFolder` → `agents:pickFolder` (Electron `dialog.showOpenDialog`)

### AGENT-003 Allow GitHub CLI
- **What:** A checkbox "Allow GitHub CLI (gh) — uses your gh login on its host…" stored as the agent's `allowGh` setting.
- **Where:** `src/renderer/src/components/AgentSettingsDialog.tsx` (`GhToggle`)
- **Uses:** part of `agents:create` / `agents:update`

### AGENT-004 Agent settings dialog
- **What:** Opened from "Agent settings…" on an agent session's menu or a not-running agent row. Title "<name>: settings", "Lives on <host> · home <path>", allowed folders, Claude account, Tools (gh) and a note about permission files in `<home>/.claude/settings.json`/`CLAUDE.md`. Save is enabled only when something changed; when changed it notes "Saving restarts its idle sessions…". Saving updates the agent and restarts its live idle sessions. If the agent isn't found: "This agent was not found. Is its host connected?". Escape/backdrop/Cancel closes (not while saving). A danger zone offers "Delete agent…".
- **Where:** `src/renderer/src/components/AgentSettingsDialog.tsx` (`AgentSettingsDialog`, `useAgentSettingsStore`), `src/main/acp-ipc.ts`
- **Uses:** `window.studio.agents.list` → `agents:list` → engine `listAgents` (all hosts); `window.studio.agents.update` → `agents:update` → engine `updateAgent` + `restart` per returned sid

### AGENT-005 Delete an agent
- **What:** Confirmation "Delete agent “<name>”?" explains its sessions are stopped (incl. N open tasks), its home (ROLE.md, MEMORY.md, state, repos, task worktrees) moves to `<agents dir>/.trash` (on <host>), not erased, and branches are kept. "Delete agent" deletes it on the engine and removes its character(s) from the team; its sessions vanish from the list, closing their tabs. If its host answers without it: "It no longer exists on <host>. Remove it from the Team list?" with "Remove from team".
- **Where:** `src/renderer/src/components/AgentSettingsDialog.tsx` (`DeleteAgentDialog`), `src/renderer/src/characters-store.ts`
- **Uses:** `agents:list` → engine `listAgents`; `window.studio.agents.remove` → `agents:delete` → engine `deleteAgent`

### AGENT-006 Open an agent's front chat
- **What:** Opening a not-running agent asks its host for the front chat (starting a new one when none exists), assigns the agent's character to it and opens the chat tab (no workspace). Failures show in the error banner.
- **Where:** `src/renderer/src/App.tsx` (`openAgentChat`)
- **Uses:** `window.studio.agents.open` → `agents:open` → engine `openAgent`

### AGENT-007 Agent task sessions
- **What:** Sessions an agent starts itself carry `agentId` (and `agentTask` for tasks); any such session without a character is automatically given the agent's character (matched by agent id and host). Tasks appear nested under the agent (ROSTER-006), need you only while waiting, and on the board an exited task reads "Exited" without needing you. "Open task" on a task-update card in the agent's chat opens the task's session.
- **Where:** `src/renderer/src/characters-store.ts` (`adoptAgentSessions`), `src/renderer/src/needs-you.ts` (`isAgentTask`), `src/renderer/src/App.tsx`, `src/renderer/src/components/AppMessageCard.tsx`
- **Uses:** renderer only (session meta from `acp:sessions`)

### AGENT-008 Export an agent
- **What:** "Export…" (not-running agent row menu, the Agent settings dialog's "Move to another host" row, or "Export agent…" on an agent front chat's session menu) opens "Export “<name>”": what moves (role, memory, state/, skills, CLAUDE.md) and what stays (repos/ — cloned again on the first task —, task worktrees, open tasks, caches, credentials, chat history), and "Include history" (ticked: the home's git history goes along; unticked: the import starts a fresh history). Disabled with "<name> is busy (…)" while one of its sessions is working or waiting. "Export…" asks where to save (`<name>.agent-studio-agent`), then the agent's host writes the archive and it streams to the file; shows "Saved to <path> (<size>)" and a collapsible "Left out (N)" list (`<path> — <why>`). The archive is a gzipped tar: `manifest.json` (format version 1, source hostname/label/home, export time, engine id, the agent's name, role, allowed folders, allowGh, account id + name, setupDone, its own ask/deny rules, and the app's character {name, role, look}) and `home/…` without repos/, work/, agent.json, tasks.json, the settings files, node_modules/caches, credential files (.env, *.pem, *.key, .netrc, …), symlinks, and in .git: hooks, config, worktrees, locks. The home is committed first when history is included. Refused by the engine while the agent is busy.
- **Where:** `src/renderer/src/components/AgentTransferDialog.tsx` (`ExportDialog`, `useAgentTransferStore`), `src/main/acp-ipc.ts` (`agents:export`), `engine/src/acp/agent-transfer.ts`, `engine/src/acp/agent-archive.ts`, `engine/src/acp/tar.ts`
- **Uses:** `window.studio.agents.transfer.exportToFile` → `agents:export` (Electron `dialog.showSaveDialog`) → engine `exportAgent` + `readTransfer` (1 MB base64 chunks) + `closeTransfer`; localStorage `agent-studio.characters` (read)

### AGENT-009 Import an agent
- **What:** Team header "…" → "Import agent…" (or the gear menu "Import Agent…") picks a `.agent-studio-agent` file, then a dialog: face from the archive, "<file> · from <source> · exported <time> · with/without history · N files", "Import to" (This computer or an SSH host; changing it re-checks on that host), Name (pre-filled with the archive's name, or "<name> (2)", "(3)"… when taken there, with a note that the existing agent is left alone), Claude account on that host (pre-selected when it has an account with the source account's name; otherwise a note), each allowed folder as "source path → editable target path" with remove/keep (pre-filled with the same path; flagged "Not a folder on <host>." when it doesn't exist there), Allow GitHub CLI (from the archive), and the what-moves note plus "Its permission files are made fresh … keeping its own deny and ask rules". "Import" is disabled with a reason while the name is empty or taken, or a kept folder is flagged. Import creates a new agent id (never overwrites), re-creates the character linked to it, then shows "Imported" with "Open its chat" / "Done". The engine refuses archives with `..`/absolute/out-of-`home/` paths, links, special files, duplicate entries, no manifest, a newer format version, or over 512 MB / 200k entries; it ignores .git hooks/config and settings files inside the archive, regenerates `.claude/settings.json` as for a new agent (write block, self-edit and credential denies) plus the archive's ask/deny rules, runs `git init` and commits "Import from <source>".
- **Where:** `src/renderer/src/components/AgentTransferDialog.tsx` (`ImportDialog`), `src/renderer/src/agent-transfer.ts`, `src/renderer/src/components/SessionRoster.tsx` (Team menu), `src/renderer/src/components/ActivityBar.tsx`, `src/main/acp-ipc.ts`, `engine/src/acp/agent-transfer.ts`
- **Uses:** `window.studio.agents.transfer.pickFile` → `agents:importPick` (Electron `dialog.showOpenDialog`); `.stage` → `agents:stageImport` → engine `beginImport` + `writeImport` (1 MB chunks) + `inspectImport` + `listAgents`; `.commit` → `agents:importCommit` → engine `importAgent`; `.discard` → `agents:discardSource` → engine `closeTransfer`; `agents:open` (Open its chat); localStorage `agent-studio.characters`

### AGENT-010 Copy an agent to another host
- **What:** "Copy to host…" (not-running agent row menu, Agent settings, or "Copy agent to host…" on its front chat's menu) is export + import in one step through the engine connections: refused up front with "<name> is busy (…)" while its chat or a task is working/waiting, or "There is no other host…" when none is configured; otherwise "Exporting <name>…" (history always included, to a temp file deleted when the dialog closes), then the import dialog (AGENT-009) titled "Copy “<name>” to another host" with "Copy to" listing every host but the agent's own, and a "Copy" button. After success: "Copied", and an unticked "Delete the original on <host>" checkbox; with it ticked, Done/Open opens the usual delete confirmation (AGENT-005) for the original. Session history is not copied.
- **Where:** `src/renderer/src/components/AgentTransferDialog.tsx` (`ImportDialog` with `copyFrom`), `src/renderer/src/agent-transfer.ts` (`copyTargets`, `busyReason`), `src/main/acp-ipc.ts` (`agents:copySource`)
- **Uses:** `window.studio.agents.transfer.fromAgent` → `agents:copySource` → engine `exportAgent` + `readTransfer` + `closeTransfer` on the source host; then as AGENT-009 on the target host

## Characters

### CHAR-001 Character avatar
- **What:** A character is drawn as its kawaii animal face (one of 54 PNGs) on a round white disc at the given size; if the image is missing only the disc shows. Tooltip: "<Name> · <role>" or "No character assigned" for the generic one.
- **Where:** `src/renderer/src/components/CharacterAvatar.tsx`, `src/renderer/src/characters/animals.ts`, `src/renderer/src/assets/animals/`
- **Uses:** renderer only (bundled assets)

### CHAR-002 Avatar motion
- **What:** Avatars can animate: idle breathes (3.2s), busy bobs (0.9s), alert wiggles (1.6s), done hops once (0.7s). Animations are disabled under reduced-motion.
- **Where:** `src/renderer/src/components/CharacterAvatar.tsx` (`AvatarMotion`), `src/renderer/src/styles.css` (`char-motion-*`)
- **Uses:** renderer only
- **GPUI:** hard in GPUI — CSS keyframe animations + `prefers-reduced-motion`; needs native animation

### CHAR-003 Assign a character to a session
- **What:** The Character submenu lists the user's characters as a radio group ("<name> · <role>" with avatar), then "Generic" (clears the assignment), "New character…" (creates one with a random face, assigns it to the session and opens the Characters dialog on it) and "Manage characters…". Assignments persist per session id.
- **Where:** `src/renderer/src/components/session-actions.tsx` (`characterMenuItems`), `src/renderer/src/characters-store.ts` (`assign`)
- **Uses:** localStorage `agent-studio.characters` (`assignments`)

### CHAR-004 Characters dialog
- **What:** Left: the Generic character ("Unassigned sessions") and "Your characters" with an assigned-session count badge, plus "New character". Right: a large idle-animated face and, for user characters, Name (max 24), Role (max 32), a face picker of all animals, "Randomize", "Duplicate" (copy named "<name> 2"), "Delete" (its sessions revert to Generic) and "Assigned to N session(s)." / "Not assigned yet…". Edits apply immediately. Opened from gear menu → Characters or the session's Character submenu.
- **Where:** `src/renderer/src/components/CharactersDialog.tsx`, `src/renderer/src/characters-store.ts`
- **Uses:** localStorage `agent-studio.characters`

### CHAR-005 Generic character
- **What:** Every session without a character shows the generic owl, labelled "Generic", whose name is empty so session titles show alone. New random faces never pick the owl.
- **Where:** `src/renderer/src/characters-store.ts` (`GENERIC_CHARACTER`, `randomLook`, `characterLabel`)
- **Uses:** renderer only

### CHAR-006 Character name and shortened titles
- **What:** Agent sessions are named after the agent ("Mia", "Mia · Fix the build"). Displays drop a leading "<name> " + separator (" · ", " - ", " – ", " — " or ": ", case-insensitive, whitespace-tolerant) and show the name separately (muted text + "·", or a chip on board cards); a title equal to the name shows once. Tooltips keep the full name. "Mia · Release" (name · role) shows on pin tiles.
- **Where:** `src/renderer/src/components/CharacterAvatar.tsx` (`displayTitle`, `CharacterTitle`, `SessionCharacterName`)
- **Uses:** renderer only

### CHAR-007 Character persistence and migration
- **What:** Characters and assignments persist (version 3). Older saved 3D looks `{body, head}` and unknown values are mapped deterministically (FNV-1a hash) to an animal so a character keeps the same face everywhere; an old accent colour is dropped.
- **Where:** `src/renderer/src/characters-store.ts`, `src/renderer/src/characters/animals.ts` (`toAnimal`)
- **Uses:** localStorage `agent-studio.characters`

## Accounts and usage

### ACCT-001 Claude account picker
- **What:** In New agent and Agent settings, a select lists "Your own Claude login (on <host>)", each Claude account on that host ("<name> — <email>" or "<name> — not signed in"), "(missing account)" if the saved id isn't found, and "Add account…". Below a selected account: "Signed in as <email>." or "Not signed in: the agent can't work until it is." with "Sign in again"/"Sign in".
- **Where:** `src/renderer/src/components/AccountPicker.tsx`
- **Uses:** `window.studio.agents.accounts.list` → `accounts:list` → engine `listAccounts` (empty list on older engines)

### ACCT-002 Add a Claude account
- **What:** "Add account…" shows a name field ("Account name, e.g. Work"); Enter or "Add and sign in" creates the account on the host, reloads the list, selects it and opens its sign-in dialog. Escape/Cancel closes the field. Errors show inline (older engine: "…too old for Claude accounts…").
- **Where:** `src/renderer/src/components/AccountPicker.tsx`
- **Uses:** `window.studio.agents.accounts.create` → `accounts:create` → engine `createAccount`

### ACCT-003 Account sign-in dialog
- **What:** "Sign in: <account>" runs the engine-supplied login command (Claude's `claude auth login`) in an embedded terminal on the account's host with cwd = its config folder. A field "Paste the code from the sign-in page" + "Send code" (or Enter) types the cleaned code plus Enter into the terminal (the CLI hides pasted input); after sending: "Sent. The terminal says whether it worked."; a code without exactly one `#` warns "That doesn't look like the whole code…". "Start again" reruns the login in a fresh terminal; "Done" closes and reloads the account list. Keys inside don't reach the parent dialog.
- **Where:** `src/renderer/src/components/AccountPicker.tsx` (`LoginDialog`), `src/renderer/src/login-code.ts`, `src/renderer/src/components/TerminalView.tsx`
- **Uses:** `window.studio.agents.accounts.loginCommand` → `accounts:loginCommand` → engine `accountLoginCommand`; `window.studio.terminal.input` (terminal inventory)

### ACCT-004 Usage summary in the status bar
- **What:** The status bar shows the usage of the active session's Claude login (its host + account; else the active workspace's host's own login): "<short email> · ● 5h N% · 7d M%". The dot is warn at ≥75% and danger at ≥90% of the peak window. Before the first fetch "Usage…", with no data "Usage —". Emails longer than 24 chars are shortened keeping the domain ("averylo…@example.com"). The plan ("Claude Max") shows at the left. Switching to a login not yet fetched fetches it immediately.
- **Where:** `src/renderer/src/components/StatusBar.tsx`, `src/renderer/src/acp/usage-store.ts` (`shortEmail`, `peakUtil`, `usageTargetOf`)
- **Uses:** `window.studio.acp.getUsage` → `acp:getUsage` → engine `getUsage(accountId)` (returns nulls if the host is unreachable)

### ACCT-005 Usage popover
- **What:** Clicking the usage item refreshes and opens "Subscription usage" (with email): bars for Session (5h), Weekly (7d), Weekly Opus, Weekly Sonnet (only windows present), each with percent (clamped 0–100), warn/danger colour and "Resets in 3h"/"Resets now"; "Extra usage <credits> <currency>" when credits > 0; "Usage data unavailable." without data. Clicking outside closes it.
- **Where:** `src/renderer/src/components/StatusBar.tsx` (`UsageBar`, `fmtResets`)
- **Uses:** `acp:getUsage` → engine `getUsage`

### ACCT-006 Usage polling
- **What:** Usage is fetched on start and every 5 minutes for: the local login, each remote host's own login, and every (host, account) used by a live session. A failed fetch keeps the previous value.
- **Where:** `src/renderer/src/App.tsx`, `src/renderer/src/acp/usage-store.ts` (`usageKey`, `refresh`)
- **Uses:** `acp:getUsage` → engine `getUsage`

### ACCT-007 Usage warnings
- **What:** When a login's peak utilisation (rounded) first reaches 50% a warning toast appears, and at 75% a danger toast: "Claude usage[ for <email>][ on <host>] has reached N% of the <5-hour|7-day|…> limit." Each band warns once; falling below a band re-arms it. Email is named only for extra accounts; host only for remotes.
- **Where:** `src/renderer/src/acp/usage-warnings.ts`, `src/renderer/src/acp/usage-store.ts` (`peakWindowLabel`)
- **Uses:** renderer only (toast store)

## Session links

### LINK-001 Session links button
- **What:** A link button in the title bar's session actions shows a badge with the number of distinct links in the session (tooltip "Session links (N)"); clicking toggles the Links dialog.
- **Where:** `src/renderer/src/components/SessionLinksButton.tsx`, `src/renderer/src/components/TitleBar.tsx`
- **Uses:** renderer only

### LINK-002 Links dialog
- **What:** A centred "Links <count>" dialog lists the repo link first (if any), then every link in first-seen order, each with a source badge (You / Claude / Repo, tooltip "Sent by you" / "Sent by Claude" / "This session's git repository") and the URL as host (no `www.`) plus dimmed path. Clicking a row opens it in a new system-browser window and closes the dialog. Empty: "No links in this session yet". Escape, × or backdrop closes.
- **Where:** `src/renderer/src/components/SessionLinksButton.tsx`
- **Uses:** `window.studio.links.openInWindow` → `links:openWindow`

### LINK-003 Open a link elsewhere
- **What:** Right-click on a row or its chevron shows: "Open in app" (in-app browser tab owned by the session), "Open in new window", one "Open in <browser>" per installed browser (first is "Open in system default"; list fetched once), and "Copy link".
- **Where:** `src/renderer/src/components/SessionLinksButton.tsx`
- **Uses:** `window.studio.links.listBrowsers` → `links:listBrowsers`; `links.openIn` → `links:openIn`; in-app tab via tabs store (browser inventory)
- **GPUI:** hard in GPUI — "Open in app" targets the in-app browser tab (webview)

### LINK-004 Link extraction rules
- **What:** Links are derived (not stored) from the thread: user prompts are scanned whole; streamed assistant/user chunks from the same speaker are joined before scanning; any other event ends a run. URLs are `http(s)://…` up to whitespace/`<>()[]"'\``; trailing `*_~.,;:!?…` are stripped; fragments are dropped except hash routes (`#/`, `#!`); only hosts that are localhost, IPv4 or a dotted domain with a ≥2-letter TLD count. Duplicates keep the first occurrence and its source.
- **Where:** `src/renderer/src/session-links.ts` (`extractLinks`, `useSessionLinks`)
- **Uses:** renderer only (thread events in the ACP store)

### LINK-005 Repository link
- **What:** The workspace's git remote is turned into a browsable `https://host/owner/repo` (scp-style and ssh/git transports converted, credentials and `.git` dropped, port kept only for http(s)) and listed first as a "Repo" link; a chat-mentioned copy of the same URL isn't listed twice. Fetched once per workspace.
- **Where:** `src/renderer/src/session-links.ts` (`repoWebUrl`, `useRepoLink`)
- **Uses:** `window.studio.gitRemoteUrl` (git inventory)
# 3 — Chat thread & composer: feature inventory

Scope: the chat of one agent session (thread rendering, media, tool calls,
permission prompts, composer, slash commands, mode/model/effort pickers, the
session's MCP and Skills side-panel tabs) and the agent-studio MCP tools the app
answers. Derived from the code at the time of writing.

Conventions used below:
- The preload bridge is `window.studio` (not `window.api`). `window.studio.acp.X`
  → IPC channel `acp:X` (handled in `src/main/acp-ipc.ts`) → engine
  session-manager channel command (`engine/src/channels/session-manager.ts`).
- Push events: engine `onSessionEvent(sid)` → main sends `acp:event {sid, event}`
  → renderer `window.studio.acp.onEvent` (`src/renderer/src/App.tsx`), batched
  per animation frame into `useAcpStore.appendEvents`.
- Cross-links: shell/title bar/palette (area 1), sessions/roster/agents/accounts
  (area 2), files/editors/git/terminal/browser/SSH/Skills Manager (area 4).

## Thread data & lifecycle

### CHAT-001 Attach to a session and stream its thread live
- **What:** Opening a chat tab attaches to the session: main starts forwarding the session's events (subscribe-before-snapshot), returns a snapshot, and the renderer seats it as the thread; closing/unmounting detaches. Live events arriving between subscribe and snapshot are kept (merge by `seq`, drop `seq <= lastSeq` duplicates, drop pre-restart events below `seqBase`); events are coalesced per animation frame so a replayed history renders once per frame, and each event is stamped with its arrival time (`rxAt`).
- **Where:** `src/renderer/src/components/AcpThread.tsx` (attach effect), `src/renderer/src/acp/store.ts` (`setHistory`, `reduceEvent`, `appendEvents`), `src/renderer/src/App.tsx` (onEvent batching), `src/main/acp-ipc.ts`
- **Uses:** `window.studio.acp.attach` → `acp:attach` → engine `onSessionEvent(sid)` + `snapshot`; `window.studio.acp.detach` → `acp:detach` (disposes forwarder); push `acp:event` (← `onSessionEvent`)

### CHAT-002 Thread rebuilt from the event stream (item model)
- **What:** The raw ACP event list is reduced into thread items: user message, assistant text, thought, tool card, plan, permission, question (elicitation), notice, interrupted, error. Consecutive message/thought/user chunks coalesce into the trailing item; `tool_call_update` patches the matching tool card (or creates one if unseen); one plan card per thread updates in place. Item ids derive from the daemon event `seq` (`firstSeq` for merged history events) so a live and a reloaded thread get the same ids.
- **Where:** `src/renderer/src/acp/buildThread.ts`, `src/renderer/src/acp/protocol.ts`
- **Uses:** renderer only (consumes `acp:event` / snapshot events)

### CHAT-003 Resync after reconnect or adapter restart
- **What:** When a host's engine reconnects (or a session's adapter is restarted, e.g. after controller/agent-settings changes), main re-binds the event forwarder and pushes a fresh snapshot which wholesale re-seats the thread (bumping its history epoch).
- **Where:** `src/main/acp-ipc.ts` (`connectHost`, `restartSid`), `src/renderer/src/App.tsx` (`onResync`), `src/renderer/src/acp/store.ts`
- **Uses:** push `acp:resync {sid, snapshot}` ← engine `snapshot`; `acp:restart` → `restart`

### CHAT-004 Loading overlay while history streams in
- **What:** When a snapshot reports `loading` (resumed / reconnected conversation replaying), a spinner overlay covers the thread; it lifts after the item count has been stable for 500 ms, or after a 12 s hard cap. **Rust app (decided 2026-12-27, D9):** the overlay also covers a `/resume` replay, and the 12 s cap counts from when the overlay appeared (Electron restarts it with every change); both are the intended behaviour.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`resuming` state, `.acp-overlay`)
- **Uses:** renderer only (snapshot `loading` flag)

### CHAT-005 Connection-lost banner
- **What:** If the transport to the session's host (local daemon or `ssh:<host>`) is down, a banner shows at the top of the thread: "Connection lost — reconnecting…" while retrying (backoff 0.5–8 s, 10 attempts) or "Connection lost." once main gives up.
- **Where:** `src/renderer/src/components/AcpThread.tsx`, `src/main/acp-ipc.ts` (`handleDrop`, `reconnect`), `src/renderer/src/App.tsx`
- **Uses:** push `acp:engine-status {hostKey, connected, permanent}`

## Thread rendering

### CHAT-006 Empty-thread placeholder
- **What:** A thread with no items shows "Ask Claude anything in this repo" and the sub-line "Edits, commands, and explanations. Tool calls and permission requests appear inline."
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`MessageList`)
- **Uses:** renderer only

### CHAT-007 User message bubbles
- **What:** A user prompt renders as a bubble with its plain text (not markdown) and any attached images as thumbnails above it (each clickable into the gallery, alt "Pasted image"). Prompts the app sent (see CHAT-021/022) are drawn differently.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`case 'user'`), `src/renderer/src/acp/buildThread.ts` (`imagesOf`)
- **Uses:** renderer only

### CHAT-008 Assistant markdown (GFM)
- **What:** Assistant text renders as GitHub-flavoured markdown (headings, lists, task lists, tables, strikethrough, autolinks, blockquotes, inline code) and re-renders as it streams. Raw HTML in markdown is not rendered. URL sanitising is react-markdown's default for links; image `src` is passed through unchanged and classified by the image component (MEDIA-001).
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`Markdown`, `chatUrlTransform`, `MARKDOWN_COMPONENTS`), `src/renderer/src/components/AcpThread.css`
- **Uses:** renderer only
- **GPUI:** hard in GPUI — rich markdown rendering via react-markdown + remark-gfm (tables, nested lists, selectable rich text) needs a native markdown renderer.

### CHAT-009 Fenced code blocks with Copy
- **What:** Fenced code blocks render as monospace `<pre>` with a Copy button (copies the block text; icon flips to a check for 1.2 s). There is no syntax highlighting in the chat. **Rust app (decided 2026-12-27):** code blocks are syntax-highlighted (syntect); this deliberate improvement is the intended behaviour. ```` ```mermaid ```` and ```` ```html ```` fences are special-cased (MEDIA-007, MEDIA-010).
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`CodeBlock`), `src/renderer/src/components/ChatMedia.tsx` (`CopyButton`)
- **Uses:** renderer only (clipboard)

### CHAT-010 Web links in chat
- **What:** Markdown links are normal anchors; clicking one never navigates the app — main intercepts and opens http(s) links in a new window of the system default browser (`--new-window`), falling back to the OS handler. Right-clicking a link shows "Open in System Browser", "Open in New Window", "Copy Link".
- **Where:** `src/main/index.ts` (`setWindowOpenHandler`, `will-navigate`, `context-menu`), `src/main/browsers.ts` (`openInWindow`)
- **Uses:** Electron main-window navigation hooks (no IPC)

### CHAT-011 Clickable file paths in assistant text
- **What:** Path-like tokens in assistant prose and inline code (and a fenced block whose whole content is one path) become clickable links when they name a real project file: absolute under the root, relative to the session cwd, relative to the root, or a basename unique in the project; a trailing `:line[:col]` is stripped; text inside existing links and multi-line code is left alone. Clicking (or Enter/Space) opens the file as a transient preview tab in the session's group; tooltip "Open <rel path>".
- **Where:** `src/renderer/src/acp/file-refs.ts` (`pathTokens`, `makeMatcher`), `src/renderer/src/components/AcpThread.tsx` (`rehypeFileRefs`, `CodeText`, `openProjectFile`)
- **Uses:** `window.studio.listFiles` → `fs:listFiles` (project file index, loaded per workspace); opens an editor tab (area 4)
- **GPUI:** hard in GPUI — inline link spans inside rich markdown text.

### CHAT-012 File links for gitignored / new files
- **What:** A file-shaped path (has a `/`, no empty segments, last segment has a letter-led extension, not `~`-relative) that is not in the index is probed on demand by listing its directory through the workspace provider (works over SSH); confirmed files then linkify on re-render. Directory listings are cached 5 s; a miss can be re-probed after that.
- **Where:** `src/renderer/src/acp/file-refs.ts` (`isFileShaped`), `src/renderer/src/components/AcpThread.tsx` (`probeFile`, `DIR_PROBE_TTL_MS`)
- **Uses:** `window.studio.readDir` → `fs:readDir`

### CHAT-013 Thinking blocks
- **What:** Reasoning chunks render as a collapsible "Thinking" block (expanded by default) with a brain icon. The latest thought pulses and reads "Thinking…" while the session is working; once settled it reads "Thought for Ns" (from first to last chunk arrival, min 1 s), or just "Thinking" when loaded from history (no timing). Empty thoughts can't be expanded.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`ThoughtBlock`)
- **Uses:** renderer only

### CHAT-014 Working indicator
- **What:** While the session status is `working`, a "Working…" row with a sparkle icon trails the thread — except when the last item is the live thought (its "Thinking…" already signals activity).
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`MessageList`)
- **Uses:** `acp:event` `acp_status {claudeStatus}`

### CHAT-015 Interrupted marker
- **What:** A turn that stopped with a cancel stop-reason adds a small "Interrupted by user" row; any tool cards still running are settled to cancelled.
- **Where:** `src/renderer/src/acp/buildThread.ts` (`acp_stop`), `src/renderer/src/components/AcpThread.tsx`
- **Uses:** `acp:event` `acp_stop`

### CHAT-016 Error rows
- **What:** An engine/adapter error (e.g. "Failed to set model: …") shows inline as a warning row with the message; running tool cards are settled to cancelled.
- **Where:** `src/renderer/src/acp/buildThread.ts`, `src/renderer/src/components/AcpThread.tsx`
- **Uses:** `acp:event` `acp_error`

### CHAT-017 Model / effort switch notices
- **What:** When the model or effort actually changes, the engine records a notice in the thread history: "Switched to <model name>" (CPU icon) or "Effort set to <name>" (gauge icon), rendered as a quiet inline row that survives re-attach.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`case 'notice'`), `engine/src/acp/acp-session.cjs` (`setModel`, `setEffort`)
- **Uses:** `acp:event` `acp_notice {notice:'model'|'effort', text}`

### CHAT-018 Thread timeline styling
- **What:** Each row has a timeline dot in a left gutter (tool rows green, failed/cancelled tool rows red; notices and interrupted rows have none); a bookmarked row shows a bookmark glyph in the gutter. Running tool cards show a scanning shimmer; spinners/pulses are CSS animations.
- **Where:** `src/renderer/src/components/AcpThread.css`, `src/renderer/src/components/AcpThread.tsx`
- **Uses:** renderer only

### CHAT-019 Auto-scroll and jump to bottom
- **What:** The thread sticks to the bottom while new items arrive as long as the view is within 80 px of the bottom; scrolling up releases it and shows a round "Scroll to bottom" arrow button above the composer. Sending a prompt or resuming re-sticks.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`onScroll`, `stickRef`, `scrollToBottom`)
- **Uses:** renderer only

### CHAT-020 Reading bookmarks
- **What:** After pausing 0.9 s while scrolled up, a pill offers "Bookmark this spot" (or "Bookmarked" to remove it) for the item at the top of the viewport (plus pixel offset). With bookmarks, a split pill shows the count: clicking steps to the previous bookmark above the reading position (wrapping to the last); the chevron opens a list (label = first ~70 chars of the message, relative time, remove ×; Esc/outside click closes). Bookmarks persist per session in local storage, are hidden if the item's label no longer matches (e.g. conversation reset/resumed with new seqs), and are pruned with the session.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`readingSpot`, `addBookmark`, `jumpToPrevious`, `bookmarkLabel`), `src/renderer/src/acp/bookmarks-store.ts`
- **Uses:** renderer only (persisted `agent-studio.bookmarks`)

### CHAT-021 Selection popover: Copy / Mention
- **What:** Selecting text inside the thread shows a floating popover (above the selection, or below if within 40 px of the top) with "Copy" (copies as rich text like Cmd+C, plain-text fallback) and "Mention" (appends the selection to the draft as a `> ` blockquote followed by a blank line, caret at end). Scrolling, collapsing the selection or Esc hides it.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`updateSelPop`, `copySelection`, `mentionSelection`)
- **Uses:** renderer only

### CHAT-022 App system messages
- **What:** A user-role prompt whose text starts with `[Agent Studio]` (and isn't a task update) renders as a quiet system line "ⓘ Agent Studio <text>" instead of a user bubble, and is excluded from prompt history (intended behaviour, agreed 2026-12-26: the Electron app's `promptHistory` only skipped `<…` texts until its fix; the `composer.json` fixture pins the exclusion).
- **Where:** `src/renderer/src/acp/app-messages.ts` (`parseAppMessage`), `src/renderer/src/components/AppMessageCard.tsx`
- **Uses:** renderer only

### CHAT-023 Task-update cards
- **What:** Task-update notices the engine injects into an agent's front chat render as cards, one per task: title (tooltip "Task <id>"), status chip (Finished its turn / Needs you / Session ended / Failed), "Open task" button (only if the task's session is known for the same agent; opens its chat), the task's reply as markdown folded at 220 px behind "Show more/Show less", "Reply cut here (N more characters…)" and leading "…" notes, interrupted/error/waiting-on lines, and a collapsed "N steps" list with per-step status icons and "N earlier steps". Data comes from the text block's `_meta.agentStudio.notices`, else is parsed from the text (current and legacy formats).
- **Where:** `src/renderer/src/acp/app-messages.ts`, `src/renderer/src/components/AppMessageCard.tsx` (+ `.css`), `engine/src/acp/task-notice.ts`
- **Uses:** renderer only; "Open task" dispatches window event `studio:open-session` (handled in `App.tsx`, area 2)

## Media in chat

### MEDIA-001 Inline images in assistant markdown
- **What:** Markdown images render inline (lazy). Sources: `data:image/*` URIs (raster/SVG only), `https:` URLs, and files — absolute, `file:///` (empty/localhost host), or relative to the session cwd (else root), percent-decoded, `?#` stripped — that lie under the project root or an extra root. Files load via the `studio-media://stream` protocol through the workspace provider (so SSH projects work, confinement applies). Blocked: `http:`, protocol-relative `//`, other schemes, `~` paths, paths outside the folders, no project open.
- **Where:** `src/renderer/src/acp/chat-media.ts` (`classifyImageSrc`), `src/renderer/src/components/ChatMedia.tsx` (`ChatImage`), `src/shared/mediaUrl.ts` (`mediaStreamUrl`), `src/main/media-protocol.ts`
- **Uses:** protocol `studio-media://stream/?ws=<wsId>&p=<abs>` (range-capable, MIME from image/video/pdf/web tables)

### MEDIA-002 Image placeholder with reason
- **What:** An image that can't show renders a placeholder with an image-off icon, its alt text, and a reason: the classifier's reason (e.g. "Only https images can load", "Outside the project folder", "Home-relative paths are not supported"), "No project folder is open", or "Couldn't load the image (<status> <body>)" — for a `studio-media:` failure the app re-requests one byte (`Range: bytes=0-0`) to learn the protocol's answer (e.g. "404 Project is not open"). Data URIs are never echoed as the source.
- **Where:** `src/renderer/src/components/ChatMedia.tsx` (`ChatImage`)
- **Uses:** protocol `studio-media:` (fetch with Range)

### MEDIA-003 Images from an agent's home and allowed folders
- **What:** In an agent's session, images may also come from the agent's home folder and its allowed folders (those not already under the workspace root); each is opened as its own workspace so it's read through that folder's provider. The most specific matching root wins.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`agentRoots`, `agentRootCovered`), `src/renderer/src/acp/chat-media.ts`
- **Uses:** `window.studio.agents.list` → `agents:list` (engine `listAgents`); `window.studio.ensureProjectForSession` → `project:ensureForSession`

### MEDIA-004 Images returned by tools
- **What:** Image blocks in a tool call's content (e.g. screenshots; `{type:'content', content:{type:'image'}}` or bare image blocks with an `image/*` MIME) render as thumbnails under the tool card header, visible even while the card is collapsed, and join the gallery.
- **Where:** `src/renderer/src/acp/chat-media.ts` (`toolImageUrls`), `src/renderer/src/components/AcpThread.tsx` (`ToolCard`)
- **Uses:** renderer only

### MEDIA-005 Image lightbox gallery
- **What:** Clicking any loaded chat image (assistant, tool, or user-pasted) opens a full-window viewer over the app containing every loaded image in the thread in chat order. ←/→ (and on-screen arrows) page with wrap-around when there is more than one image; Esc, the × button, or a backdrop click closes; keys are captured so the composer doesn't see them. A bar shows "i / n", the caption (alt/title/path) and the file path.
- **Where:** `src/renderer/src/components/ChatMedia.tsx` (`ImageLightbox`, `collectGallery`), `src/renderer/src/components/AcpThread.tsx`
- **Uses:** renderer only

### MEDIA-006 Lightbox "Open file" and "Reveal"
- **What:** For file-backed images, the lightbox offers "Open file" (closes the lightbox and opens the file in the editor's image viewer via the workspace it was read through) and, for local projects only, "Reveal" in the OS file manager.
- **Where:** `src/renderer/src/components/ChatMedia.tsx`, `src/renderer/src/components/AcpThread.tsx`
- **Uses:** `window.studio.revealInFileManager` → `app:reveal`; editor tab open (area 4)

### MEDIA-007 Live preview of ```html blocks
- **What:** A ```` ```html ```` (or `htm`) fence renders as a live page in an isolated guest, loaded from a `data:text/html` URL (fragments are wrapped in a minimal UTF-8 document with system font and 12 px margin; full documents used as-is). While the message is still streaming (closing fence not yet arrived) it shows the code with "Preview shows when the block is complete…"; the page loads once. Inline height follows the page (24–480 px) via a console-reported height probe; guests mount only when within 400 px of the viewport; sources over 1,500,000 chars show "Too large to preview."
- **Where:** `src/renderer/src/components/ChatMedia.tsx` (`HtmlBlock`, `HtmlGuest`), `src/renderer/src/acp/chat-media.ts` (`isFenceClosed`, `htmlDocument`, `htmlDataUrl`, `MAX_HTML_PREVIEW_CHARS`)
- **Uses:** `<webview partition="chat-html">`
- **GPUI:** hard in GPUI — needs an embedded, sandboxed web engine (webview) to run arbitrary HTML/JS.

### MEDIA-008 HTML block toolbar: Code / Open in panel / Copy
- **What:** The html block's bar has "Code"/"Preview" toggle (shows the source; disabled until complete), "Open in panel" (opens a full-size "HTML preview" editor tab, deduplicated per session by a hash of the source; disabled until complete), and Copy (source).
- **Where:** `src/renderer/src/components/ChatMedia.tsx` (`HtmlBlock`), `src/renderer/src/components/AcpThread.tsx` (`openHtml`), `src/renderer/src/components/EditorArea.tsx` (`case 'html'`), `src/renderer/src/tabs-store.ts` (`htmlTabId`)
- **Uses:** renderer only (tab store)
- **GPUI:** hard in GPUI — the panel tab hosts the same webview guest filling the tab.

### MEDIA-009 HTML guest sandbox and link rules
- **What:** Chat html guests run in an ephemeral `chat-html` partition with no preload, no Node, context isolation, sandboxed renderer, no `studio-media:` handler (no file access), all permission requests/checks denied and downloads cancelled. Scripts run and may reach the network. Links/`window.open`/script navigation never navigate the guest: http/https/mailto open in the OS handler; same-document `#fragment` scrolls; everything else is dropped.
- **Where:** `src/main/index.ts` (`will-attach-webview`, `did-attach-webview`), `src/main/preview-links.ts` (`guardPreviewGuest`, `hardenChatHtmlSession`), `src/shared/previewLinks.ts` (`classifyPreviewNav`), `src/shared/webTypes.ts` (`CHAT_HTML_PARTITION`)
- **Uses:** Electron session/webview hooks; `shell.openExternal`
- **GPUI:** hard in GPUI — depends on webview isolation primitives.

### MEDIA-010 Mermaid diagrams
- **What:** A ```` ```mermaid ```` fence renders as an SVG diagram; the Mermaid library loads lazily on first use. Rendering is debounced 150 ms (streaming), uses `securityLevel: 'strict'`, follows the app's light/dark scheme and re-renders when the theme changes. While incomplete or unparseable the raw source is shown instead. The Copy button copies the source.
- **Where:** `src/renderer/src/components/Mermaid.tsx`, `src/renderer/src/components/AcpThread.tsx` (`CodeBlock`)
- **Uses:** renderer only
- **GPUI:** hard in GPUI — Mermaid is a JS/DOM library producing SVG; needs a native renderer or an offscreen JS engine + SVG rasteriser.

## Tool calls & plans

### TOOL-001 Tool call card header
- **What:** Each tool call is a compact card: an icon + kind (read=file, edit=pencil, delete=trash, move=folder tree, search, execute=terminal, fetch=globe, think=brain, else wrench) and the title. For read/edit/delete/move, path tokens in the title collapse to basenames ("Edit AcpThread.tsx"); shell commands are left intact; the full title is the tooltip.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`ToolCard`, `TOOL_KIND`, `displayTitle`)
- **Uses:** `acp:event` `acp_update` `tool_call` / `tool_call_update`

### TOOL-002 Tool status and live updates
- **What:** A status glyph shows check (completed), × (failed/cancelled) or a spinner (pending/in progress); running cards shimmer and failed cards are tinted. Updates patch title, kind, status and content in place. When a turn is interrupted or errors, any card still running is settled to "cancelled" (a later real update still wins).
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`ToolStatus`), `src/renderer/src/acp/buildThread.ts` (`isToolRunning`, `settleOpenTools`)
- **Uses:** `acp:event` `tool_call_update`, `acp_stop`, `acp_error`

### TOOL-003 Expand / collapse tool output
- **What:** Cards start collapsed; clicking the header toggles the body (chevron rotates). The header is disabled (no chevron) when the call has no diff or text content.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`ToolCard`)
- **Uses:** renderer only

### TOOL-004 Inline diffs for edits
- **What:** Diff content renders with its file path header and a line-level diff (LCS) with +/−/space gutters and add/remove colouring; a missing old text shows all lines added, missing new text all removed. The collapsed header shows a "+N −M" badge summed over all diff blocks (zero sides hidden).
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`DiffView`, `diffLines`, `diffStat`)
- **Uses:** renderer only

### TOOL-005 Tool text / terminal output
- **What:** Text content renders as a monospace block with a Copy button. If the output is a single fenced block, the fence is unwrapped and its language shown as a small header; `<system-reminder>…</system-reminder>` segments are kept but dimmed.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`ToolOutput`)
- **Uses:** renderer only

### TOOL-006 Plan / todo card
- **What:** The agent's plan (TodoWrite) shows as a single "Plan" card with entries marked ✓ (completed, struck through) or ○ (others); each new plan update replaces the entries of the same card in place (the card stays where it first appeared).
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`case 'plan'`), `src/renderer/src/acp/buildThread.ts`
- **Uses:** `acp:event` `acp_update` `plan`

## Permissions & questions

### PERM-001 Permission request card
- **What:** A tool permission request shows "Permission required" with the tool call title, any text content rendered as markdown, and one button per option the agent offers (e.g. Allow once / Always allow / Reject). If no option is a reject kind, an extra "Reject" button is added (answers with no option → cancelled).
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`case 'permission'`, `answerPermission`)
- **Uses:** `acp:event` `acp_permission`; `window.studio.acp.permissionResponse` → `acp:permissionResponse` → `permissionResponse` (engine `resolvePermission`)

### PERM-002 Answered state of permission cards
- **What:** Answering resolves the card immediately (optimistic local stamp) to "Answered: <option name>" or "Cancelled"; the card stays in the thread. Answered state persists in history so reloaded threads show it.
- **Where:** `src/renderer/src/acp/store.ts` (`resolvePermissionLocal`), `src/renderer/src/components/AcpThread.tsx`
- **Uses:** renderer state + `acp:permissionResponse`

### PERM-003 Plan approval ("Ready to code?") with Open in tab
- **What:** A permission whose tool call carries text (ExitPlanMode plan) shows the plan inline as markdown plus an "Open in tab" button that opens the joined plan markdown as a full-width session-scoped "Plan" tab (one per request); the action buttons stay in the thread.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`openPlan`), `src/renderer/src/components/EditorArea.tsx` (`case 'plan'` → `MarkdownTextView`), `src/renderer/src/tabs-store.ts` (`planTabId`)
- **Uses:** renderer only (tab store)
- **GPUI:** hard in GPUI — rich markdown rendering of the plan (react-markdown).

### PERM-004 "Waiting for your permission" hint
- **What:** While the session status is `waiting`, the composer shows "Claude is waiting for your permission above."
- **Where:** `src/renderer/src/components/AcpThread.tsx`
- **Uses:** `acp:event` `acp_status {claudeStatus:'waiting'}`

### PERM-005 Question forms (AskUserQuestion / MCP elicitation)
- **What:** A form elicitation shows "Question" with its message and one field per schema property: single-select (`oneOf`) as radio buttons, multi-select (array `anyOf`) as checkboxes, anything else as a text input; options show their label plus " — description" (from `_meta['_claude/askUserQuestionOption']` or a "label — description" title). "Submit" sends accept with the collected values; "Skip" declines (the turn continues). The card then reads "Answered", "Skipped" or "Cancelled".
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`ElicitationForm`, `optionDescription`), `src/renderer/src/acp/store.ts` (`resolveElicitationLocal`)
- **Uses:** `acp:event` `acp_elicitation`; `window.studio.acp.elicitationResponse` → `acp:elicitationResponse` → `elicitationResponse`

### PERM-006 Agent sessions forced into Auto mode
- **What:** An agent's sessions are switched to the `auto` permission mode after every new/loaded conversation. If `auto` isn't in the session's mode list it stays as started; if the model doesn't support it (adapter falls back to acceptEdits) it is switched to `default` (Manual). Other sessions keep the adapter's choice (settings/transcript).
- **Where:** `engine/src/acp/acp-session.cjs` (`_applyInitialMode`)
- **Uses:** engine-internal (ACP `setSessionMode`); surfaces as `acp_mode`

## Composer

### COMP-001 Multiline input
- **What:** A textarea ("Reply to Claude…") that auto-grows with content up to 200 px; Enter sends, Shift+Enter inserts a newline. Leading/trailing whitespace is trimmed on send; an empty message with no attachments isn't sent. It takes focus when the chat becomes visible.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`autoGrow`, `onKeyDown`, `runText`)
- **Uses:** `window.studio.acp.prompt` → `acp:prompt` → `prompt` (blocks: images then `{type:'text'}`)

### COMP-002 Send / Stop button
- **What:** The round button at the right of the toolbar sends (disabled when the draft is blank and no attachments) and turns into a Stop square while the session is working.
- **Where:** `src/renderer/src/components/AcpThread.tsx`
- **Uses:** `acp:prompt`; `window.studio.acp.cancel` → `acp:cancel` → `cancel`

### COMP-003 Esc to stop a running turn
- **What:** Pressing Esc in the composer while the session is working (and no suggestion popup is open) cancels the turn.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`onKeyDown`)
- **Uses:** `acp:cancel` → `cancel`

### COMP-004 Pasted image attachments
- **What:** Pasting images from the clipboard adds them as attachments (base64, MIME from the file, default `image/png`) shown as thumbnails with a remove × above the input; text pastes are untouched. On send they go first as ACP image blocks, followed by the text. Attachments are local to the mounted composer (not part of the per-session draft). There is no drag-and-drop or file picker for attachments.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`onPaste`, `attachments`)
- **Uses:** `acp:prompt` (image blocks)

### COMP-005 Per-session drafts
- **What:** Unsent text is kept per session in memory, so switching to another chat and back restores it; it clears on send, on app restart, and when the session disappears (pruned).
- **Where:** `src/renderer/src/acp/drafts-store.ts`, `src/renderer/src/components/AcpThread.tsx`, `src/renderer/src/App.tsx` (prune)
- **Uses:** renderer only

### COMP-006 Prompt history with Up / Down
- **What:** Up on the first line (collapsed caret) recalls older prompts sent in this thread; Down on the last line steps newer and finally restores the in-progress draft. History is the thread's user messages (excluding ones starting with `<` or `[Agent Studio]` — the latter is intended behaviour agreed 2026-12-26, see CHAT-022); at the oldest entry Up is swallowed; typing resets the position.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`promptHistory`, `recallHistory`, `caretOnFirstLine`, `caretOnLastLine`)
- **Uses:** renderer only

### COMP-007 @skill mention autosuggest
- **What:** Typing `@` at the start of a word opens up to 8 suggestions from the skills the session can load (project `.claude/skills` under the cwd first, then the host's personal skills marked "personal"), matched on name or description. ↑/↓ move, Enter or Tab inserts `@<name> ` over the token, Esc closes, mouse click picks. The list is fetched once per typing run, not per keystroke. (There are no @file references in the composer.)
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`mentionQuery`, `applyMention`)
- **Uses:** `window.studio.skills.forProject` → `skills:forProject` → engine `listSkills(cwd)`

### COMP-008 Sending clears the "follow up" flag
- **What:** Sending a prompt from the composer removes the session's manual unread/"follow up later" mark.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`runText`), `src/renderer/src/view-prefs-store.ts`
- **Uses:** renderer only (see area 2 for the flag itself)

### COMP-009 Context-window meter
- **What:** Once the adapter reports usage, the toolbar shows "N% context" (used/size, capped at 100), tinted warning at ≥75% and danger at ≥90%. Cost information in the usage payload is not displayed anywhere.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`contextPct`), `src/renderer/src/acp/store.ts`
- **Uses:** `acp:event` `acp_usage {used, size, cost?}`

## Slash commands

### CMD-001 Slash-command autosuggest
- **What:** While the draft is a single `/token` (no space yet), a popup lists up to 8 commands whose name contains the typed text: built-ins (`/new`, `/clear`, `/resume`) plus the commands the agent advertises (deduped by name). Recently used commands rank first (with a clock icon), the rest alphabetically. ↑/↓ wrap, Enter applies, Tab completes, Esc closes, mouse click applies; blurring the input closes it.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`commands`, `cmdSuggestions`, `BUILTIN_COMMANDS`)
- **Uses:** `acp:event` `acp_commands` (from adapter `available_commands_update`)

### CMD-002 Recent commands memory
- **What:** Each slash command sent (first word after `/`) is recorded most-recent-first, max 12, persisted in local storage across sessions and restarts.
- **Where:** `src/renderer/src/acp/command-history.ts`
- **Uses:** renderer only (persisted `agent-studio.recent-commands`)

### CMD-003 Apply vs complete a command
- **What:** Choosing a command with Enter/click: if it takes input (`input` hint), the draft becomes `/<name> ` for the user to finish; otherwise it runs immediately. Tab always just completes `/<name> ` without sending.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`applyCommand`, `completeCommand`)
- **Uses:** `acp:prompt` for immediate commands

### CMD-004 /new and /clear
- **What:** Sending exactly `/new` or `/clear` (no attachments) starts a fresh conversation in the same session instead of prompting; the thread resets.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`runText`)
- **Uses:** `window.studio.acp.newConversation` → `acp:newConversation` → `newConversation` (thread reset arrives as `acp_reset`)

### CMD-005 /resume picker
- **What:** Typing `/resume ` (or choosing it) opens a picker of past conversations in the session's folder (from the session's own host and Claude config dir): header with key hints, "Loading conversations…", empty states ("No past conversations in this folder." / "No conversation matches."), rows with title (or "Untitled conversation"), a "current" tag, and "3h ago · 12 prompts · 1.4 MB"; up to 100 rows, newest first, filtered by every word after `/resume` against title+id. ↑/↓ wrap (row kept in view), Enter or click resumes, Esc closes and clears the draft. Resuming replaces the thread with that conversation's history; picking the current one is a no-op.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`openResume`, `resumeInto`, `submitResume`), `src/renderer/src/resume-command.ts`
- **Uses:** `window.studio.acp.listConversations` → `acp:listConversations` → `listConversations`; `window.studio.acp.resumeConversation` → `acp:resumeConversation` → `resumeConversation`

### CMD-006 /resume with an id
- **What:** `/resume <arg>` + Enter resumes directly when `<arg>` is an exact session id or an id prefix unique in the list, or any full UUID-shaped id even if not listed; otherwise the highlighted picker row is used (opening the picker first if needed).
- **Where:** `src/renderer/src/resume-command.ts` (`parseResume`, `resolveResumeId`, `isSessionId`), `src/renderer/src/components/AcpThread.tsx`
- **Uses:** `acp:resumeConversation`

### CMD-007 Agent-provided slash commands
- **What:** Any other `/command [args]` is sent to the agent as plain prompt text; the agent (Claude Code adapter) handles it — e.g. its built-ins such as `/compact`, `/mcp`, `/init`, skills and plugin commands (`/<skill>`, `/<plugin>:<skill>`), whatever its `available_commands_update` advertises. Their output appears in the thread like any reply.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`runText`), `engine/src/acp/acp-session.cjs` (`available_commands_update`)
- **Uses:** `acp:prompt` → `prompt`

## Mode, model & effort

### MODEL-001 Permission-mode picker
- **What:** A dropdown (lightning icon) labelled with the current mode name lists the adapter's modes under "Permission mode", each with description and a check on the current one. Selecting updates the label optimistically and tells the engine; failures show as an error row.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`ModeMenu`, `selectMode`), `src/renderer/src/acp/store.ts` (`setModeLocal`)
- **Uses:** `window.studio.acp.setMode` → `acp:setMode` → `setMode`; `acp_mode` event

### MODEL-002 Model picker with "More models"
- **What:** A dropdown (CPU icon) lists the adapter's models under "Model" with descriptions and a check. Version-pinned ids (`claude-(opus|sonnet|haiku)-<digit>…` not ending in `[1m]`) are tucked into a "More models" flyout (opens on hover or click; starts open if the current model is in it). Selecting sends the change; the label updates when the engine confirms (and a "Switched to…" notice is added).
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`ModelMenu`, `isLegacyModel`, `selectModel`), `src/renderer/src/acp/store.ts` (`setModelLocal`)
- **Uses:** `window.studio.acp.setModel` → `acp:setModel` → `setModel`; `acp_model`, `acp_effort`, `acp_notice` events

### MODEL-003 Model pill fallback
- **What:** When the adapter gives a model id but no model list, a read-only pill shows a friendly label ("Opus 4.6" from `claude-opus-4-6…`, family-only if no version, raw id if unknown family).
- **Where:** `src/renderer/src/components/AcpThread.tsx`, `src/renderer/src/acp/buildThread.ts` (`modelLabel`)
- **Uses:** `acp_model` event

### MODEL-004 Thinking-effort picker
- **What:** For models that support effort levels, a dropdown (gauge icon) "Thinking effort" lists the levels with descriptions and a check; hidden otherwise. Available levels refresh when the model changes.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`EffortMenu`, `selectEffort`)
- **Uses:** `window.studio.acp.setEffort` → `acp:setEffort` → `setEffort`; `acp_effort` event

### MODEL-005 Toolbar loading placeholders
- **What:** Until the adapter reports mode/model info, dimmed pulsing "Mode" and "Model" placeholders hold the toolbar layout. Dropdown menus close on outside click.
- **Where:** `src/renderer/src/components/AcpThread.tsx` (`Dropdown`, `useOutsideClose`)
- **Uses:** renderer only

## Session MCP & Skills panels

### MCP-001 MCP servers tab
- **What:** The right panel's MCP tab lists the active session's MCP servers grouped by status in the order Failed, Needs authentication, Connecting, Connected, Disabled (unknown statuses last), each header with a count, rows sorted by name with a status dot and source label (User, Project, Local, Plugin, Session, SDK, Managed, Enterprise, claude.ai, Agent). A summary line reads e.g. "1 failed · 3 connected". Before the first turn: "Not reported yet" / "The list shows after the session's first turn."; none: "This session has no MCP servers"; no session: "No session open".
- **Where:** `src/renderer/src/components/McpPanel.tsx`, `src/renderer/src/components/RightPanel.tsx`
- **Uses:** `acp:event` `acp_mcp {mcpServers}` (engine reads them off each turn's init)

### MCP-002 MCP sections collapse and filter
- **What:** Status sections toggle open/closed; "Needs authentication" starts collapsed, the rest open. The panel filter ("Filter servers") matches names and forces every section open; the header's collapse action resets to defaults.
- **Where:** `src/renderer/src/components/McpPanel.tsx`
- **Uses:** renderer only

### MCP-003 MCP "Check now"
- **What:** "Check now" (and the panel's refresh button) sends `/mcp` to the session for a live read: the adapter answers in the chat and that turn's init refreshes the list. Disabled while the session is working; errors become a toast.
- **Where:** `src/renderer/src/components/McpPanel.tsx` (`checkNow`)
- **Uses:** `window.studio.acp.prompt` → `acp:prompt` → `prompt` (text `/mcp`)

### MCP-004 Copy MCP server name
- **What:** Right-clicking a server row offers "Copy Name" (toast "Copied name").
- **Where:** `src/renderer/src/components/McpPanel.tsx`
- **Uses:** renderer only (clipboard)

### MCP-005 Session Skills tab — available skills
- **What:** The right panel's Skills tab for the active project lists "In this project" (project `.claude/skills` under the project root; "No project skills yet") and "Personal" (host `~/.claude/skills`, only if any), each row with name and description; filterable by name/description; refreshable.
- **Where:** `src/renderer/src/components/SessionSkillsPanel.tsx`, `src/main/acp-ipc.ts` (`skills:forProject`)
- **Uses:** `window.studio.skills.forProject` → `skills:forProject` → engine `listSkills(cwd)`

### MCP-006 Library skills: Active set and Show all
- **What:** Below, the library section shows only skills marked Active ("Active skills"); when some are inactive a "Show all (N)"/"Show active only" toggle widens it to the whole library ("Library"). Empty states: "Library is empty — collect skills in Customizations → Skills", "No active skills — mark some active in Customizations → Skills", "No matching skills".
- **Where:** `src/renderer/src/components/SessionSkillsPanel.tsx`
- **Uses:** `window.studio.skills.list` → `skills:list` (local library, no host round-trip)

### MCP-007 Inject / update skills into the project
- **What:** Each library row has "Inject" (or "Update" when a same-named folder already exists in the project) which copies the skill folder into `<project>/.claude/skills/<name>`, replacing any existing copy; rows can be ticked (with Select all / indeterminate state) and "Inject selected (N)" injects the ticked, visible ones in one pass. Toasts report "Injected …" and each failure; controls are disabled while injecting.
- **Where:** `src/renderer/src/components/SessionSkillsPanel.tsx` (`inject`, `injectMany`), `src/main/ipc.ts` (`skills:inject`)
- **Uses:** `window.studio.skills.inject` → `skills:inject` (main, via project provider; library-confined)

### MCP-008 Skill row context menu
- **What:** Right-click any skill row: "Copy Name", "Copy as @mention", "Copy Path"; library rows add an "Active" check toggle and "Inject into This Project"/"Update in This Project".
- **Where:** `src/renderer/src/components/SessionSkillsPanel.tsx` (`rowMenu`)
- **Uses:** `window.studio.skills.setActive` → `skills:setActive`; `skills:inject`

## Studio MCP tools (answered by the app)

### STUDIO-001 Controller-only tool relay
- **What:** Only the controller session (a local session marked "Make Controller Session", area 2) gets the `agent-studio` MCP server. Its tool calls are relayed by the engine to the app; the app claims each request (first app wins, so multiple windows/machines don't double-act), re-checks the caller is the local controller, runs the tool against every connected host and replies. Errors: not controller → instructions to make one; unknown tool; exceptions → "Agent Studio couldn't do that: …"; no app connected → engine replies the app isn't connected; no answer in 35 min → timeout.
- **Where:** `src/main/studio-tools.ts` (`createStudioTools`), `src/main/acp-ipc.ts` (`wire`, `runStudioTool`), `engine/src/acp/session-manager.ts` (`studioRequest`, `_mcpServers`), `engine/src/studio-mcp.ts`
- **Uses:** engine event `onStudioRequest` → `studioClaim` → `studioRespond`

### STUDIO-002 list_sessions
- **What:** Lists every session on every connected host as `"name" — id · status · host · folder`, the caller marked "(this session, the controller)"; status lanes needs_you (exited or waiting) / running / scheduled / idle. Optional filters: `status[]`, `host` ("local" or "user@host"). Reports connected hosts; "No matching sessions…" when empty.
- **Where:** `src/main/studio-tools.ts` (`list_sessions`, `laneOf`, `describe`)
- **Uses:** `acp:list`-equivalent (`list` on each host)

### STUDIO-003 read_session
- **What:** Returns a session's last N turns (default 3, 1–20): per turn the user message, assistant text (each clipped to 4000 chars with a middle cut), tool calls as "• title (status)", errors, "(turn interrupted)", and pending approvals/questions ("Waiting for the user to approve: …").
- **Where:** `src/main/studio-tools.ts` (`read_session`, `turnsOf`, `formatTurns`)
- **Uses:** engine `snapshot`

### STUDIO-004 send_prompt
- **What:** Sends a message to another session, prefixed "[Message from session "<caller>" (<sid>) via Agent Studio]". Refuses the caller's own session, an empty message, a session mid-turn or waiting on the user, and a second concurrent delivery to the same session. Confirms delivery only when the session's own user event for the message appears (within 60 s, else "didn't take the message"). With `wait`, waits (default 300 s, max 1800 s) for the turn to finish/wait/exit and returns the latest turn.
- **Where:** `src/main/studio-tools.ts` (`send_prompt`, `deliver`, `tracker`)
- **Uses:** engine `prompt`, `onSessionEvent`, `list` (status polling every 3 s)

### STUDIO-005 wait_for_session
- **What:** Waits for another session's current turn to end (finished / waiting for the user / session ended / still working after timeout) and returns its latest turn; refuses waiting on itself.
- **Where:** `src/main/studio-tools.ts` (`wait_for_session`, `waitForTurn`, `outcomeText`)
- **Uses:** engine `onSessionEvent`, `snapshot`, `list`

### STUDIO-006 create_session
- **What:** Starts a new session on a connected host (`host` default local) in an absolute `cwd` (`/`, `~`, or drive-letter path), optional `name`, optional first `message` (delivered labelled as in send_prompt, optionally waited for).
- **Where:** `src/main/studio-tools.ts` (`create_session`), `src/main/acp-ipc.ts` (`create` op)
- **Uses:** engine `create`, then `prompt`

### STUDIO-007 cancel_turn
- **What:** Stops another session's current turn (as if the user pressed Stop); no-op message when it isn't running; refuses the caller's own session.
- **Where:** `src/main/studio-tools.ts` (`cancel_turn`)
- **Uses:** engine `cancel`

### STUDIO-008 Messages from other sessions in the target chat
- **What:** A message delivered by send_prompt/create_session appears in the target session's thread as a normal user bubble starting with "[Message from session …via Agent Studio]" (not styled as an app message). Agent task tools (`start_task`, `list_tasks`, `read_task`, `message_task`, …) are answered by the engine, not the app — see area 2.
- **Where:** `src/main/studio-tools.ts` (`labelled`), `src/renderer/src/components/AcpThread.tsx`
- **Uses:** `acp:event` `acp_user`
# 4 — Workspace: projects, files, editors, git, terminal, browser, SSH, skills

Feature inventory derived from the Electron code. The preload bridge is exposed as
`window.studio` (not `window.api`); file/git calls return a `Result<T>`
envelope (`{ok, data}` / `{ok:false, error}`), while `window.studio.skills.*` and
`acp.*` reject on error. Cross-links: shell / title bar / command palette /
status bar layout → area 1; sessions / roster / agents / accounts → area 2;
chat / composer → area 3.

## Projects & workspaces

### PROJ-001 Open a local folder
- **What:** A native folder dialog titled "Open Project Folder" (with a "New Folder" affordance) adds the chosen folder as a workspace; cancel does nothing. Reachable from the new-session card's folder button and from the command palette's "Browse folder… (Local)" (which also starts a session there). Re-opening an already open folder returns the existing workspace (deduped by id in main and in the renderer list). The sidebar "Open Folder" button in `SessionsPanel` is currently unreachable because `SESSIONS_SIDEBAR = false`.
- **Where:** `src/main/ipc.ts`, `src/main/providers/local.ts`, `src/renderer/src/App.tsx` (`openLocal`, `browseLocalForSession`), `src/renderer/src/components/ChatCard.tsx`, `src/renderer/src/components/CommandPalette.tsx`
- **Uses:** `window.studio.openLocalProject` → `project:openLocal`

### PROJ-002 Open a folder on launch (STUDIO_OPEN_PATH)
- **What:** If the `STUDIO_OPEN_PATH` environment variable is set, that folder is opened as a workspace on startup with no dialog; failure shows the app error banner.
- **Where:** `src/preload/index.ts` (`initialProjectPath`), `src/renderer/src/App.tsx`, `src/main/ipc.ts`
- **Uses:** `window.studio.openLocalPath` → `project:openLocalPath`

### PROJ-003 Several workspaces open at once
- **What:** Any number of local folders and SSH folders can be open together. Each has a stable id `kind:host|local:/root` (trailing slashes stripped, so `/foo` and `/foo/` are the same workspace), a display name (the folder's basename) and, for SSH, a host. Every file/git call carries the workspace id and is routed to that workspace's provider; a call for a closed workspace fails with "Project is not open".
- **Where:** `src/shared/types.ts` (`workspaceId`, `engineHostKey`), `src/main/provider-registry.ts`, `src/main/ipc.ts`
- **Uses:** all `fs:*` / `git:*` channels take `wsId` as the first argument

### PROJ-004 Panels follow the selected session's folder
- **What:** When the active chat's cwd isn't inside any open workspace, the app opens a hidden "session workspace" rooted at that cwd so the Files/Changes/Skills panels and the status bar show that folder. For a remote session the host must already be connected ("Not connected to <host>"). Starting a session on a discovered project with no open folder does the same.
- **Where:** `src/renderer/src/App.tsx` (`sessionWorkspaces`, `newSession`), `src/main/ipc.ts`, `src/renderer/src/workspace.ts`
- **Uses:** `window.studio.ensureProjectForSession(cwd, host)` → `project:ensureForSession`

### PROJ-005 Active workspace (project switching)
- **What:** There is no explicit project switcher: the right panel, status bar (branch, Graph, Terminal) and quick open all follow the active tab's workspace. Chat tab → the most specific (longest root) open workspace containing the session cwd on the same host, else its session workspace; file/diff/graph/terminal tab → the tab's own workspace, falling back to the active session's; no tab → the first open workspace. With no workspace the panel shows "No project open". The panel's tree remounts when the workspace changes.
- **Where:** `src/renderer/src/App.tsx` (`activeWorkspace`), `src/renderer/src/workspace.ts` (`sessionInWorkspace`, `workspaceForSession`), `src/renderer/src/components/RightPanel.tsx`
- **Uses:** renderer only

### PROJ-006 Close a workspace — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (decision 2026-12-25). It is unreachable in the Electron app today; its code stays there. Keep the ID; do not reuse it.
- **What:** Main can close one workspace (drops its provider; an SSH host's connection stays up), and the renderer then drops every tab belonging to that workspace. No UI currently calls it: `closeWorkspace` in `App.tsx` is defined but never wired to a control.
- **Where:** `src/main/ipc.ts`, `src/main/provider-registry.ts` (`close`), `src/renderer/src/App.tsx`, `src/renderer/src/tabs-store.ts` (`pruneWorkspace`)
- **Uses:** `window.studio.closeProject` → `project:close`

### PROJ-007 Paths are confined to the project root
- **What:** Every read, write, rename, delete, upload, download and media stream checks that the path lies at or under the workspace root and fails with "Path is outside the project folder" otherwise. Git paths must be repo-relative with no `..` ("Path is outside the repository"); branch names may not start with `-` or contain whitespace, control chars or `~^:?*[\`.
- **Where:** `src/main/providers/local.ts` (`confine`, `assertRepoRelative`, `assertBranchName`), `src/main/providers/ssh.ts` (`confine`), `src/main/media-protocol.ts` (`joinUnderRoot`)
- **Uses:** main-side guard on all `fs:*`, `git:*`, `studio-media://` requests

## Files

### FILE-001 Explorer file tree
- **What:** The Explorer panel shows the project as a single root node, loading folders lazily when expanded. Entries are sorted folders first, then by name (`localeCompare`); `.git` is hidden. Chains of single-child folders collapse into one row ("a / b / c"). Rows are 22 px, single-click expands, indent guides show on hover, and expanding a folder whose only child is a folder expands that too. Files get Seti font icons by name or extension; symlinks get a "⤷" mark (a broken link shows as a file). Hovering a row shows its absolute path.
- **Where:** `src/renderer/src/components/FileTree.tsx`, `src/renderer/src/components/FileIcon.tsx`, `src/main/providers/local.ts` / `ssh.ts` (`readDir`)
- **Uses:** `window.studio.readDir` → `fs:readDir`; SSH: SFTP `readdir` + `stat` for symlinks
- **GPUI:** hard in GPUI — reuses VS Code's `CompressibleAsyncDataTree` from monaco-editor's DOM widgets; needs a native virtualized tree with chain compression.

### FILE-002 Open a file from the tree
- **What:** A single click on a file opens it in the session's transient preview tab (see EDIT-002); the context menu's "Open" opens it as a permanent tab. Clicking a folder only expands it.
- **Where:** `src/renderer/src/components/FileTree.tsx`, `src/renderer/src/App.tsx` (`onSelect`)
- **Uses:** renderer only

### FILE-003 Reveal the active file in the tree
- **What:** When the active editor tab is a file in this workspace (opened from anywhere: tree, quick open, links), the tree expands its ancestor folders level by level, then selects, focuses and scrolls to it. It gives up quietly if a level isn't loaded or is filtered out, and doesn't re-reveal the same path twice in a row.
- **Where:** `src/renderer/src/components/FileTree.tsx` (`revealPath`)
- **Uses:** `fs:readDir` (via tree expansion)

### FILE-004 Filter the tree
- **What:** The panel header's Search button shows a filter box ("Filter files"). Matching is a case-insensitive substring on file names among entries already loaded; folders stay visible only while something below them matches. Escape or toggling Search off clears it, and the filter resets when switching panel tabs. A clear (×) button empties the box.
- **Where:** `src/renderer/src/components/RightPanel.tsx`, `src/renderer/src/components/FileTree.tsx`
- **Uses:** renderer only

### FILE-005 Refresh and Collapse All
- **What:** The header's Refresh button (and the context menu "Refresh") reloads the tree's children. Collapse All collapses every top-level folder recursively but leaves the project root expanded.
- **Where:** `src/renderer/src/components/RightPanel.tsx`, `src/renderer/src/components/FileTree.tsx`
- **Uses:** `fs:readDir`

### FILE-006 New File / New Folder
- **What:** From the context menu (on a folder: inside it; on a file: in its parent; on empty space or the root: in the root), "New File…" / "New Folder…" open a name prompt (Create). Empty or whitespace names do nothing. Creating a file that already exists fails (exclusive create); errors show in an error dialog, and the tree refreshes afterwards.
- **Where:** `src/renderer/src/components/FileTree.tsx`, `src/renderer/src/components/Dialogs.tsx`, providers
- **Uses:** `window.studio.createFile` → `fs:createFile`, `window.studio.createDir` → `fs:createDir`; SSH: SFTP `open(wx)` / `mkdir`

### FILE-007 Rename
- **What:** "Rename…" (not on the root) opens a prompt titled "Rename '<name>'" pre-filled with the current name; submitting an unchanged name does nothing. The entry is renamed within its parent folder.
- **Where:** `src/renderer/src/components/FileTree.tsx`, providers (`rename`)
- **Uses:** `window.studio.renamePath` → `fs:rename`; SSH: SFTP `rename`

### FILE-008 Delete
- **What:** "Delete" (not on the root) asks "Are you sure you want to delete '<name>'?". In a local project the button reads "Move to Trash" (detail "You can restore it from the trash.") and the entry goes to the OS trash, falling back to a permanent recursive delete if trashing fails. In an SSH project the button reads "Delete" (detail "This permanently deletes it on the remote host.") and the entry is removed with `rm -rf`.
- **Where:** `src/renderer/src/components/FileTree.tsx`, `src/main/ipc.ts` (`fs:delete`), providers (`deleteEntry`)
- **Uses:** `window.studio.deletePath` → `fs:delete` (Electron `shell.trashItem`); SSH: `ssh exec rm -rf -- '<path>'`

### FILE-009 Copy Path / Copy Relative Path
- **What:** "Copy Path" copies the absolute host path; "Copy Relative Path" (not on the root) copies the path relative to the project root.
- **Where:** `src/renderer/src/components/FileTree.tsx`
- **Uses:** renderer only (clipboard)

### FILE-010 Reveal in File Manager
- **What:** Local projects only: "Reveal in File Manager" opens the OS file manager with the entry selected. SSH projects don't show this item.
- **Where:** `src/renderer/src/components/FileTree.tsx`, `src/main/ipc.ts`
- **Uses:** `window.studio.revealInFileManager` → `app:reveal` (Electron `shell.showItemInFolder`)

### FILE-011 Upload via picker
- **What:** "Upload…" on a folder (or the root) opens a native multi-select file dialog (files only, button "Upload") and copies the chosen files into that folder, overwriting same-named files. On success it shows the toast "Uploaded N item(s)" and refreshes the tree; cancel does nothing; errors show an error dialog. Works for local folders (stream copy) and SSH (SFTP `fastPut`).
- **Where:** `src/renderer/src/components/FileTree.tsx` (`runUpload`), `src/main/ipc.ts` (`fs:upload`), providers (`uploadFile`)
- **Uses:** `window.studio.uploadFiles(wsId, destDir)` → `fs:upload`; progress on `fs:progress`

### FILE-012 Drag-and-drop upload from the OS
- **What:** Dropping files or folders from the desktop onto the tree uploads them: onto a folder row → into that folder, onto a file row → into its parent, onto empty space → into the project root. While dragging, the tree gets a drag-over highlight. Folders are copied recursively, merging into an existing folder of the same name. Same toast and refresh as FILE-011.
- **Where:** `src/renderer/src/components/FileTree.tsx`, `src/main/ipc.ts`, providers (`uploadDir`)
- **Uses:** `window.studio.getPathForFile` (Electron `webUtils`), `window.studio.uploadFiles(wsId, destDir, paths)` → `fs:upload`

### FILE-013 Download a file or folder
- **What:** "Download…" (not on the root) saves an entry to this machine: for a file, a native Save dialog pre-filled with its name; for a folder, a directory picker ("Download Here") that creates `<chosen>/<name>` and copies recursively (broken remote symlinks are skipped). Success shows the toast "Downloaded to <path>"; cancel does nothing. A saved file tab also has a Download (cloud) button in the tab strip.
- **Where:** `src/renderer/src/components/FileTree.tsx`, `src/renderer/src/components/EditorArea.tsx` (`downloadFile`), `src/main/ipc.ts` (`fs:download`), providers
- **Uses:** `window.studio.downloadPath(wsId, path, 'file'|'dir')` → `fs:download`; SSH: SFTP `fastGet`

### FILE-014 Transfer progress in the status bar
- **What:** While an upload or download runs, the status bar shows a cloud up/down icon, the item name (or "N items" for a multi-item upload) and a percentage, or the bytes moved when the total is unknown, plus "(+N)" when several run at once. Updates are throttled to about 12 per second; the item disappears when the transfer ends, fails or is cancelled.
- **Where:** `src/main/ipc.ts` (`beginTransfer`, `localTreeSize`), `src/renderer/src/transfer-store.ts`, `src/renderer/src/components/StatusBar.tsx` (`TransferIndicator`)
- **Uses:** `window.studio.onTransferProgress` ← `fs:progress` (`start` / `progress` / `end`)

### FILE-015 Quick Open (Ctrl/Cmd+P)
- **What:** Ctrl/Cmd+P toggles a "Search files by name" palette over the active workspace's files. In a git repo the list is `git ls-files --cached --others --exclude-standard` (tracked plus untracked, honouring .gitignore). Otherwise it walks the tree (or runs `find` over SSH), skipping `node_modules`, `dist`, `.git`, `target`, `.venv` and similar folders. The list is deduped and capped at 50,000 files. Matching is fuzzy: a query without "/" scores the filename first. Results sort by score, then by shorter path, show up to 200 rows with matched characters highlighted, and support ↑/↓, Enter (opens a permanent tab), Escape and clicking outside. "Loading…" and "No matching files" states.
- **Where:** `src/renderer/src/components/QuickOpen.tsx`, `src/renderer/src/fuzzy.ts`, `src/renderer/src/components/highlight.tsx`, `src/main/fileList.ts`, providers (`listFiles`), `src/renderer/src/App.tsx`
- **Uses:** `window.studio.listFiles` → `fs:listFiles`; `git -C <root> ls-files --cached --others --exclude-standard -z`; SSH fallback `find <root> \( -name … \) -prune -o -type f -print0`

## Editors & viewers

### EDIT-001 Editor tab strip
- **What:** The centre area is one editor group with an ordered tab strip: chat, new-session card, file, diff, git graph, plan, chat-HTML, browser and terminal tabs, each with its own icon. Agent tabs (chat / new-session) stay left of the others. The strip is hidden when the only tab is a single chat. Clicking a tab activates it, its × closes it, and its tooltip is the title. With no tabs the area shows the letterpress watermark. Plan and chat-HTML tabs are opened from chat (area 3).
- **Where:** `src/renderer/src/components/EditorArea.tsx`, `src/renderer/src/tabs-store.ts`
- **Uses:** renderer only

### EDIT-002 Preview (transient) tabs and Keep Open
- **What:** File and diff tabs opened with a single click are preview tabs (italic). Each session has one preview slot, so the next single-click open replaces it in place. Re-opening a permanent tab with a single click keeps it permanent; opening explicitly (quick open, context "Open", preview-page links, "Open File" from a diff) promotes it. Right-click → "Keep Open" makes a preview tab permanent.
- **Where:** `src/renderer/src/tabs-store.ts` (`open`, `keep`), `src/renderer/src/components/EditorArea.tsx`
- **Uses:** renderer only

### EDIT-003 Per-session tab sets
- **What:** File, diff, graph, browser and terminal tabs belong to the session that was active when they opened (none if no session). The strip shows only the active session's tabs, so switching sessions swaps the set and the same file can be open separately under two sessions. When a session goes away its tabs are dropped; tabs with no owning session are kept. Live chats share one tab slot: opening another session's chat replaces the chat tab in place.
- **Where:** `src/renderer/src/tabs-store.ts` (`tabInSession`, `visibleTabs`, `pruneChats`, `fileTabId`…)
- **Uses:** renderer only

### EDIT-004 Tab context menu and close behaviour
- **What:** Right-clicking a tab offers "Keep Open" (preview tabs only), "Close", "Close Others" (enabled with more than one visible tab) and "Close All". Close Others and Close All only affect the active session's file/diff tabs. Closing the active tab activates its right neighbour, else its left one. Closing the last tab clears maximize.
- **Where:** `src/renderer/src/components/EditorArea.tsx`, `src/renderer/src/tabs-store.ts`
- **Uses:** renderer only

### EDIT-005 Maximize the editor
- **What:** Double-clicking a tab toggles maximize, which hides the activity bar, side panel and roster. When no session is active, the strip also shows a Maximize/Restore button; for session tabs that button lives in the title bar (area 1).
- **Where:** `src/renderer/src/components/EditorArea.tsx`, `src/renderer/src/tabs-store.ts` (`toggleMaximize`)
- **Uses:** renderer only

### EDIT-006 Text editor (Monaco)
- **What:** Other text files open in an editable Monaco editor (font 13, no scrolling past the last line, language from the file extension, language workers for JSON/CSS/HTML/TS/JS). Edits live in a per-tab buffer, so they survive tab switches. Files over 5 MB show "File is too large to display (X MB)"; files with a NUL byte in the first 8000 bytes show "File appears to be binary"; "Loading…" shows while reading. Opening an existing file doesn't steal focus from the tree.
- **Where:** `src/renderer/src/components/editors.tsx` (`FileView`, `TextFileView`, `MonacoEditor`), `src/renderer/src/monaco.ts`, `src/renderer/src/editor-buffer-store.ts`, `src/main/textFile.ts`
- **Uses:** `window.studio.readFile` → `fs:readFile`
- **GPUI:** hard in GPUI — Monaco is a web editor; needs a native code editor with syntax highlighting, language services and model/undo per buffer.

### EDIT-007 Dirty indicator and discard-on-close
- **What:** A tab whose buffer differs from its last saved content shows a filled-circle dirty dot. Closing a dirty tab asks "Discard unsaved changes?" (detail: the tab title; button "Discard"). Closing a tab, by any path, drops its buffer, so reopening the file loads fresh from disk.
- **Where:** `src/renderer/src/components/EditorArea.tsx`, `src/renderer/src/editor-buffer-store.ts`
- **Uses:** renderer only

### EDIT-008 Save (Ctrl/Cmd+S)
- **What:** Ctrl/Cmd+S on an active file tab writes its buffer to disk (overwrite or create) and clears the dirty state. A file that was only viewed, never edited, isn't written (so a markdown file left in preview isn't truncated). Write errors show in the app error banner. Over SSH the write goes through SFTP.
- **Where:** `src/renderer/src/App.tsx` (`saveActiveFile`), `src/renderer/src/editor-buffer-store.ts` (`bufferContent`, `markSaved`)
- **Uses:** `window.studio.writeFile` → `fs:writeFile`

### EDIT-009 New untitled file and Save As
- **What:** Ctrl/Cmd+N opens an empty, focused scratch tab "Untitled-N" (N = 1 + the highest open Untitled number) in the active workspace. With no workspace it shows "Open a folder before creating a new file." Ctrl/Cmd+S on it opens a "Save As" prompt for a path relative to the workspace root (placeholder "e.g. notes/todo.md"). Saving writes the file, replaces the scratch tab with a normal file tab, and refreshes the Explorer so the new file shows.
- **Where:** `src/renderer/src/App.tsx` (`newFile`, `commitSaveAs`), `src/renderer/src/files-refresh-store.ts`, `src/renderer/src/components/FileTree.tsx`
- **Uses:** `window.studio.writeFile` → `fs:writeFile`

### EDIT-010 Breadcrumbs
- **What:** File, diff and HTML-preview tabs show a breadcrumb bar above the content: repo-relative path segments separated by chevrons, a folder icon for each directory and the file-type icon for the last segment. It is hidden when the path has no segments.
- **Where:** `src/renderer/src/components/editors.tsx` (`Breadcrumbs`, `relativeToRoot`)
- **Uses:** renderer only

### EDIT-011 Image viewer
- **What:** png/jpg/jpeg/gif/svg/webp/bmp/ico/avif files open in a viewer that starts in Fit mode (fits the pane with 16 px padding, never above 100%, re-fits on resize). A toolbar shows the pixel size, zoom −/+ (×1.2 steps, 10%–3200%), the zoom %, "1:1" and "Fit". Ctrl/Cmd+wheel or pinch zooms toward the cursor; wheel or drag pans (Shift+wheel pans sideways). Double-click toggles between Fit and 100% at the cursor. Pixels render sharp at 300% and above. Images over 25 MB show "File is too large to display".
- **Where:** `src/renderer/src/components/editors.tsx` (`ImageView`), `src/shared/imageTypes.ts`
- **Uses:** `window.studio.readFileBase64` → `fs:readFileBase64`

### EDIT-012 Video viewer
- **What:** mp4/m4v/webm/ogv/ogg/mov files play in a native `<video controls>` streamed with HTTP Range support, so large files can seek without loading whole. Works for local and SSH projects (SFTP read streams).
- **Where:** `src/renderer/src/components/editors.tsx` (`VideoView`), `src/main/media-protocol.ts`, `src/shared/mediaUrl.ts`, `src/shared/videoTypes.ts`
- **Uses:** `studio-media://stream/?ws=<wsId>&p=<abs path>` (206 partial responses, 416 for unsatisfiable ranges)
- **GPUI:** hard in GPUI — relies on Chromium's `<video>` decoder and custom-protocol streaming; needs a native media player.

### EDIT-013 PDF viewer
- **What:** `.pdf` files open in Chromium's built-in PDF viewer (zoom, page navigation, print) inside an iframe, streamed through the same ranged protocol.
- **Where:** `src/renderer/src/components/editors.tsx` (`PdfView`), `src/main/media-protocol.ts`, `src/shared/pdfTypes.ts`
- **Uses:** `studio-media://stream/…`
- **GPUI:** hard in GPUI — uses Chromium's PDF viewer; needs a native PDF renderer (e.g. pdfium).

### EDIT-014 Markdown preview
- **What:** .md/.markdown/.mdx/.mkd files open rendered (GitHub-flavoured markdown). A tab-strip button toggles "Show source" (Monaco, editable) and "Show preview". The preview shows the unsaved buffer once edited. Links are inert: they show the href as a tooltip and don't navigate. Relative or absolute repo image paths load through the media protocol; remote, data and blob URLs pass through. Fenced code blocks get a hover Copy button (briefly turns into a check); ```mermaid blocks render as diagrams.
- **Where:** `src/renderer/src/components/editors.tsx` (`MarkdownFileView`, `markdownComponents`, `resolveMarkdownImageSrc`, `MarkdownCodeBlock`), `src/renderer/src/components/Mermaid.tsx`, `src/renderer/src/preview-view-store.ts`
- **Uses:** `fs:readFile`; `studio-media://stream/…` for images
- **GPUI:** hard in GPUI — react-markdown HTML/CSS rendering and Mermaid (browser SVG) need a native markdown layout engine and a diagram renderer.

### EDIT-015 HTML live preview
- **What:** .html/.htm/.xhtml files open as a live page in an isolated webview (its own throwaway session, no Node, permission requests always denied), served from the project root so `./x.js` and `/x.js` both resolve to project files. Folder URLs serve their `index.html`, and requests that climb above the root get 403. The page keeps its state across tab switches (it stays mounted). It shows the file as saved on disk: a tab-strip Reload button refreshes it, and a toggle switches to editable source. A file outside the project shows "Preview needs the file to be inside an open project folder."
- **Where:** `src/renderer/src/components/editors.tsx` (`HtmlPreviewView`), `src/renderer/src/components/EditorArea.tsx` (persistent layer), `src/main/media-protocol.ts` (`resolveSite`, `withIndexFallback`), `src/shared/mediaUrl.ts` (`mediaSiteUrl`, `wsHostId`), `src/shared/webTypes.ts`
- **Uses:** `<webview partition="html-preview">` → `studio-media://<wsHostId>/<rel path>`
- **GPUI:** hard in GPUI — needs an embedded browser engine (webview/CEF) to run arbitrary project HTML/JS.

### EDIT-016 Links inside the HTML preview
- **What:** Links in a previewed page never navigate the preview or open a window: http/https/mailto links open in the OS default handler; links to other files of the same project open in a new permanent file tab; same-document `#anchor` links scroll; anything else is ignored.
- **Where:** `src/main/preview-links.ts` (`guardPreviewGuest`), `src/shared/previewLinks.ts` (`classifyPreviewNav`), `src/renderer/src/App.tsx`
- **Uses:** `window.studio.onPreviewOpenFile` ← `preview:open-file`; Electron `shell.openExternal`
- **GPUI:** hard in GPUI — depends on webview navigation interception.

### EDIT-017 Diff view
- **What:** Opening a change from Source Control shows a read-only Monaco diff: HEAD (from the rename's original path when renamed) against the working-tree file. A deleted file shows empty on the right; a file new since HEAD shows empty on the left. It starts side by side and scrolls to the first change. The tab strip has Previous/Next Change buttons (disabled with no changes), a Side-by-side/Inline toggle, and "Open File" (hidden for deleted files), which keeps the diff tab and opens the file in a new permanent tab. HEAD blobs over 5 MB show the "too large" message.
- **Where:** `src/renderer/src/components/editors.tsx` (`DiffView`, `MonacoDiffViewer`), `src/renderer/src/components/EditorArea.tsx`, `src/renderer/src/diff-view-store.ts`
- **Uses:** `window.studio.gitShowHead` → `git:showHead` (`git -C <root> show HEAD:<rel>`), `fs:readFile`
- **GPUI:** hard in GPUI — Monaco diff editor; needs a native diff renderer with hunk navigation.

### EDIT-018 File-type icons
- **What:** Files in the tree, Source Control and breadcrumbs (not quick open, which uses a generic file codicon) use VS Code Seti glyphs and colours chosen by exact lowercase filename (tsconfig.json, readme, license, makefile, dockerfile, .gitignore…) then by extension, with a grey default glyph.
- **Where:** `src/renderer/src/components/FileIcon.tsx` (`fileIconStyle`), `src/renderer/src/assets/seti.woff`
- **Uses:** renderer only

## Git

### GIT-001 Source Control panel — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (dropped from the rewrite 2026-12-28, user rarely uses it; PLAN D18). The Electron code stays. Keep the ID; do not reuse it.
- **What:** The Changes panel shows a branch row (branch name, upstream tooltip, "N↑" ahead and "N↓" behind) and change groups in this order: "Merge Conflicts" (letter !), "Staged Changes" (index letter), "Changes" (worktree letter), "Untracked" (U), each with a count badge. A file staged and also modified appears in both Staged and Changes. Untracked folders are listed file by file. Rows show the file icon, name, a dimmed folder suffix and a coloured status letter; a renamed row's tooltip is "orig → new". "Not a git repository" and "No changes" messages. The status loads when the panel opens and on Refresh (disabled while loading); it doesn't auto-refresh.
- **Where:** `src/renderer/src/components/GitPanel.tsx` (`buildGroups`), `src/main/git/parseStatus.ts`, providers (`gitStatus`)
- **Uses:** `window.studio.gitStatus` → `git:status` (`git -C <root> status --porcelain=v2 --branch -z --untracked-files=all`)
- **GPUI:** hard in GPUI — uses monaco's DOM `ObjectTree` widget; needs a native tree.

### GIT-002 List / tree view of changes — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (dropped from the rewrite 2026-12-28, user rarely uses it; PLAN D18). The Electron code stays. Keep the ID; do not reuse it.
- **What:** A header toggle switches between a flat list (folder shown as a suffix) and a nested folder tree that folds single-child folder chains into one row ("src/a/b") and hides the suffix. The choice is saved across restarts.
- **Where:** `src/renderer/src/components/GitPanel.tsx` (`buildFlat`, `buildTree`, `emitDir`), `src/renderer/src/view-prefs-store.ts` (`changesViewMode`, persisted as `agent-studio.view-prefs`)
- **Uses:** renderer only

### GIT-003 Filter and Collapse All in Source Control — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (dropped from the rewrite 2026-12-28, user rarely uses it; PLAN D18). The Electron code stays. Keep the ID; do not reuse it.
- **What:** The panel Search box ("Filter changes") keeps change rows whose repo-relative path contains the query (case-insensitive); groups and folders stay while a descendant matches. Collapse All collapses every folder but keeps the groups expanded.
- **Where:** `src/renderer/src/components/GitPanel.tsx`, `src/renderer/src/components/RightPanel.tsx`
- **Uses:** renderer only

### GIT-004 Open a change as a diff — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (dropped from the rewrite 2026-12-28, user rarely uses it; PLAN D18). The Electron code stays. Keep the ID; do not reuse it.
- **What:** A single click on a change row opens its diff (EDIT-017) in the preview tab. The tab title is the file name.
- **Where:** `src/renderer/src/components/GitPanel.tsx`, `src/renderer/src/App.tsx` (`onSelect`, `diffTabId`)
- **Uses:** renderer only

### GIT-005 Discard changes — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (dropped from the rewrite 2026-12-28, user rarely uses it; PLAN D18). The Electron code stays. Keep the ID; do not reuse it.
- **What:** Right-clicking a change offers "Discard Changes"; right-clicking a folder or group offers "Discard All Changes" for every change under it. A confirm dialog follows ("Discard changes in <file>?" / "Discard all N changes?", "Your changes will be lost — this cannot be undone."). Each path, both sides for a rename, is restored with `git checkout HEAD -- <p>`. Paths not in HEAD are unstaged and deleted from disk. Errors show a dialog and the panel refreshes.
- **Where:** `src/renderer/src/components/GitPanel.tsx`, providers (`gitDiscard`)
- **Uses:** `window.studio.gitDiscard` → `git:discard`; `git checkout HEAD -- <p>`, `git reset -q -- <p>`, then `fs.rm` locally or `rm -rf --` over SSH

### GIT-006 Copy path of a change — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (dropped from the rewrite 2026-12-28, user rarely uses it; PLAN D18). The Electron code stays. Keep the ID; do not reuse it.
- **What:** The change context menu's "Copy Path" copies the repo-relative path.
- **Where:** `src/renderer/src/components/GitPanel.tsx`
- **Uses:** renderer only

### GIT-007 Branch indicator in the status bar
- **What:** When the active workspace is a git repo, the status bar shows a branch icon and the branch name ("detached HEAD" when detached). It refreshes every 5 s while the window is visible, and on window focus or visibility change. Clicking it opens the branch switcher. Hidden for non-repos.
- **Where:** `src/renderer/src/components/StatusBar.tsx`
- **Uses:** `git:status` (branch header only)

### GIT-008 Branch switcher (checkout) — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (dropped from the rewrite 2026-12-28, user rarely uses it; PLAN D18). The Electron code stays. Keep the ID; do not reuse it.
- **What:** A centred popup with the header "On branch <x>" (or "Detached HEAD") and a fuzzy search box ("Search branches to switch"). It lists local branches, then remote-only branches labelled with their remote and a "remote" tag (`origin/HEAD` is excluded). Icons: check for the current branch, cloud for remote, branch otherwise. Two checkboxes: "Pull latest" (on by default) and "Ignore local changes" (off). One click or Enter switches (a remote-only branch creates a local tracking branch; "Ignore local changes" adds `--force`), then pulls if ticked. While busy it shows "Switching to X…" / "Pulling…" / "Resetting to upstream…" and the controls are disabled. Results arrive as toasts: short git output inline, long output behind "Details". A failed pull after a successful switch still updates the branch.
- **Where:** `src/renderer/src/components/BranchSwitcher.tsx`, providers (`gitBranches`, `gitCheckout`)
- **Uses:** `window.studio.gitBranches` → `git:branches` (`git symbolic-ref --short -q HEAD`, `git for-each-ref --format=%(refname:short) refs/heads|refs/remotes`); `window.studio.gitCheckout` → `git:checkout` (`git checkout [--force] <branch>`)

### GIT-009 Pull latest / reset to upstream — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (dropped from the rewrite 2026-12-28, user rarely uses it; PLAN D18). The Electron code stays. Keep the ID; do not reuse it.
- **What:** Clicking the current branch with "Pull latest" ticked pulls in place (with it unticked the popup just closes). A normal pull is fast-forward only, so a diverged branch fails with git's message, and it reports git's output or "Already up to date.". With "Ignore local changes" it runs `fetch --prune` and then hard-resets to the upstream, reporting the output or "Reset to upstream." Untracked files are kept.
- **Where:** `src/renderer/src/components/BranchSwitcher.tsx`, providers (`gitPull`)
- **Uses:** `window.studio.gitPull` → `git:pull` (`git pull --ff-only` | `git fetch --prune` + `git reset --hard @{u}`)

### GIT-010 Git Graph — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (dropped from the rewrite 2026-12-28, user rarely uses it; PLAN D18). The Electron code stays. Keep the ID; do not reuse it.
- **What:** The status bar "Graph" button opens a "Git Graph" tab (one per session and workspace) showing the latest 300 commits in topological order as an SVG lane graph (rounded lines, 12-colour palette, 24 px rows). Each row shows ref badges (HEAD, local branch, remote, tag), subject, 7-char hash, author and relative time ("just now", "5m ago", "3h ago", "2d ago", then a locale date). A segmented toggle switches "All branches" (default) and "Current branch". Messages: "Loading history…", "No commits yet.", "This folder is not a git repository.".
- **Where:** `src/renderer/src/components/GitGraphView.tsx`, `src/renderer/src/gitgraph/graph.ts`, `src/renderer/src/gitgraph/types.ts`, `src/main/git/parseLog.ts`, `src/renderer/src/components/StatusBar.tsx` (`openGraph`)
- **Uses:** `window.studio.gitLog(wsId, 300, allBranches)` → `git:log` (`git log [--all] --topo-order --max-count=300 --format=%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%D%x1f%s%x1e`)
- **GPUI:** hard in GPUI — the vendored graph renderer draws DOM SVG; needs native path drawing for lanes and curves.

### GIT-011 Branch and worktree info per session folder
- **What:** For any session cwd (local, or on a connected host, with no workspace needed) the app finds the repo root, repo name, main repo root, branch (null when detached), short HEAD sha, and whether the folder is a linked `git worktree`. Results are cached per host+cwd and refreshed periodically; the sessions list and roster show them (area 2). A non-repo or disconnected host gives null.
- **Where:** `src/main/git/worktree.ts`, `src/main/ipc.ts`, `src/renderer/src/git-info-store.ts`
- **Uses:** `window.studio.gitWorktreeInfo(cwd, host)` → `git:worktreeInfo` (`git -C <cwd> rev-parse --path-format=absolute --show-toplevel --git-common-dir --git-dir --abbrev-ref HEAD` + `rev-parse --short HEAD`; over SSH in one `sh -lc` exec)

### GIT-012 Repository remote URL
- **What:** The URL of the `origin` remote, or the first listed remote, of a workspace root, or null. It feeds the session links popover (area 2/3).
- **Where:** providers (`gitRemoteUrl`), `src/main/ipc.ts`
- **Uses:** `window.studio.gitRemoteUrl` → `git:remoteUrl` (`git remote get-url origin`, `git remote`)

## Terminal

### TERM-001 Open a terminal tab — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (dropped from the rewrite 2026-12-28, user rarely uses it; PLAN D18). The Electron code stays. Keep the ID; do not reuse it.
- **What:** The status bar "Terminal" button (shown when there's an active workspace) opens a new terminal tab in the workspace root on the workspace's host, every time it's clicked. Tabs are numbered per session and workspace ("Terminal", "Terminal 2", …).
- **Where:** `src/renderer/src/components/StatusBar.tsx` (`openTerminal`), `src/renderer/src/tabs-store.ts` (`terminalTabId`)
- **Uses:** renderer only

### TERM-002 Local shell (node-pty) — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (dropped from the rewrite 2026-12-28, user rarely uses it; PLAN D18). The Electron code stays. Keep the ID; do not reuse it.
- **What:** A local terminal runs `$SHELL` (else `bash`; `powershell.exe` on Windows) in a real PTY with `TERM=xterm-256color` and `COLORTERM=truecolor`, starting in the workspace root (or home if empty), so full-screen programs work.
- **Where:** `src/main/terminal-ipc.ts` (`openLocal`)
- **Uses:** `window.studio.terminal.create({cwd, host:null, cols, rows})` → `terminal:create`; `terminal:input`, `terminal:resize`, `terminal:kill` (send); `terminal:data`, `terminal:exit` (events)

### TERM-003 Remote shell over SSH — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (dropped from the rewrite 2026-12-28, user rarely uses it; PLAN D18). The Electron code stays. Keep the ID; do not reuse it.
- **What:** A terminal for an SSH workspace opens a PTY channel on the host's existing connection and runs `cd '<cwd>' 2>/dev/null; exec ${SHELL:-bash} -il`, so it starts in the folder with no visible `cd`. Resizes call `setWindow`; closing sends KILL and ends the channel. If the host isn't connected: "Not connected to <host>".
- **Where:** `src/main/terminal-ipc.ts` (`openSsh`), `src/main/engine.ts` (`sshTargetFor`)
- **Uses:** `terminal:create` with `host`; `ssh exec` with `pty: {term: 'xterm-256color'}`

### TERM-004 Terminal lifetime — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (dropped from the rewrite 2026-12-28, user rarely uses it; PLAN D18). The Electron code stays. Keep the ID; do not reuse it.
- **What:** A terminal keeps running while its tab is hidden (the view stays mounted) and is killed when the tab closes. When the shell exits, the terminal prints a grey "[process exited]" or "[process exited with code N]" and stops sending input. A failed start prints a red "Failed to start terminal: <error>". A PTY that finishes starting after its tab closed is killed straight away.
- **Where:** `src/renderer/src/components/TerminalView.tsx`, `src/renderer/src/components/EditorArea.tsx` (terminal layer), `src/main/terminal-ipc.ts`
- **Uses:** `terminal:kill`, `terminal:exit`

### TERM-005 Terminal rendering — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (dropped from the rewrite 2026-12-28, user rarely uses it; PLAN D18). The Electron code stays. Keep the ID; do not reuse it.
- **What:** xterm.js with a WebGL renderer (falls back to the DOM renderer when WebGL is missing or lost), a monospace font stack (Cascadia Code, JetBrains Mono, Fira Code, SF Mono, Menlo, …), size 13, line height 1.2, blinking bar cursor, 10,000 lines of scrollback and VS Code's dark palette regardless of app theme. It refits and resizes the PTY when the pane resizes, and refits and takes focus when the tab becomes active. Clicking it focuses it.
- **Where:** `src/renderer/src/components/TerminalView.tsx`, `src/renderer/src/components/TerminalView.css`
- **Uses:** `terminal:resize`
- **GPUI:** hard in GPUI — xterm.js is a web terminal emulator; needs a native VT parser and grid renderer (e.g. alacritty_terminal).

### TERM-006 Terminal clipboard shortcuts — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (dropped from the rewrite 2026-12-28, user rarely uses it; PLAN D18). The Electron code stays. Keep the ID; do not reuse it.
- **What:** Ctrl+Shift+C or Ctrl+Insert copies the selection; Ctrl+Shift+V or Shift+Insert pastes (once, with no double paste). Ctrl+C goes to the shell as an interrupt.
- **Where:** `src/renderer/src/components/TerminalView.tsx`
- **Uses:** `terminal:input` (paste)

### TERM-007 Terminal context menu — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (dropped from the rewrite 2026-12-28, user rarely uses it; PLAN D18). The Electron code stays. Keep the ID; do not reuse it.
- **What:** Right-clicking opens a native menu: "Copy" (enabled only with a selection), "Paste", separator, "Select All".
- **Where:** `src/renderer/src/components/TerminalView.tsx`, `src/main/terminal-ipc.ts`
- **Uses:** `window.studio.terminal.contextMenu({hasSelection})` → `terminal:contextMenu`

### TERM-008 Programmatic terminal input — DROPPED (not ported)
- **Status:** Dropped — not ported to the Rust app (dropped from the rewrite 2026-12-28, user rarely uses it; PLAN D18). The Electron code stays. Keep the ID; do not reuse it.
- **What:** An embedding view can pass text that's typed into the shell once it starts, and is told the PTY id so it can keep typing. Used by the account sign-in flow (area 2) to run a login command.
- **Where:** `src/renderer/src/components/TerminalView.tsx` (`initialInput`, `onStart`)
- **Uses:** `terminal:input`

## Browser panel

### BROW-001 In-app browser tab
- **What:** Opening a link "in app" from a session's links popover (area 2/3) opens a browser tab (one per session and URL, globe icon) with an embedded webview. The page stays loaded across tab switches and is destroyed when the tab closes. Popups are allowed to reach the main window-open handler.
- **Where:** `src/renderer/src/components/BrowserPane.tsx`, `src/renderer/src/components/EditorArea.tsx` (browser layer), `src/renderer/src/components/SessionLinksButton.tsx`, `src/renderer/src/tabs-store.ts` (`browserTabId`)
- **Uses:** `<webview>` (default partition, not the preview one)
- **GPUI:** hard in GPUI — needs an embedded web engine (webview/CEF/wry).

### BROW-002 Browser navigation bar
- **What:** Back and Forward buttons (disabled when not possible), a Reload button that becomes Stop (×) while loading, and an address box that selects all on focus and navigates on Enter, adding `https://` when no http(s) scheme is given. The address updates after every navigation, including in-page ones.
- **Where:** `src/renderer/src/components/BrowserPane.tsx` (`toUrl`)
- **Uses:** webview `loadURL` / `goBack` / `goForward` / `reload` / `stop`
- **GPUI:** hard in GPUI — tied to the embedded web engine's navigation API.

### BROW-003 Open a link in an external browser
- **What:** Lists "System default" plus each installed browser found on PATH (Firefox, Chrome, Chromium, Brave, Edge, Vivaldi, Opera; one entry per name; cached). Opens a link in the chosen one, or forces a new window of the default browser (resolved via `xdg-settings`, launched with `--new-window`, falling back to the OS handler). Only http/https URLs are accepted ("Refusing to open non-http URL"), and only detected browsers can be launched. The picker UI belongs to the session links popover (area 2/3); detection is Linux-oriented.
- **Where:** `src/main/browsers.ts`, `src/main/ipc.ts`
- **Uses:** `window.studio.links.listBrowsers` → `links:listBrowsers` (`which <bin>`), `links.openIn` → `links:openIn`, `links.openInWindow` → `links:openWindow` (`xdg-settings get default-web-browser`)

## SSH remotes

### SSH-001 SSH connect dialog
- **What:** "Connect to SSH Remote" has fields Host (placeholder server.example.com), Port (default 22; anything unparsable becomes 22), Username, Password ("Leave empty to use key / agent") and Private key ("~/.ssh/id_ed25519 (optional)"). Connect is enabled once Host and Username are filled. While connecting the button reads "Connecting…" and Cancel is disabled; errors show inline. On success the dialog closes and the host joins the known hosts, and its projects and sessions appear without picking a folder. It opens from Remote Hosts → "Connect host…" and from the sessions board. (Rust app, P3-M1: the system OpenSSH client (D25) — Host may be an `~/.ssh/config` alias and Username may stay empty (the config's User), Port starts empty (the config's port, else 22), the saved hosts are listed above the fields; since P3-M2 "Connect host…" is in the Remote Hosts dialog (the board's button comes with P3-M3), and "its projects and sessions appear" once the engine on the host is connected.)
- **Where:** `src/renderer/src/components/SshDialog.tsx`, `src/renderer/src/App.tsx`
- **Uses:** `window.studio.connectSsh(opts)` → `project:connectSsh`

### SSH-002 SSH authentication
- **What:** Connects with ssh2 using the password if given, a private key (the given path with `~` expanded, failing with "Cannot read private key: <path>"; otherwise `~/.ssh/id_ed25519` then `~/.ssh/id_rsa` if present), and the SSH agent from `SSH_AUTH_SOCK`. Keyboard-interactive is off and the connect timeout is 15 s. There is no host-key verification. After connecting it opens SFTP and finds the remote home directory. (Rust app, P3-M1: the system `ssh` does the authentication — keys, agents incl. passphrase-protected keys loaded in the agent, `~/.ssh/config`; a password, key passphrase or new host key is asked in an app dialog through the app binary as SSH_ASKPASS, and may be remembered in the macOS Keychain (D27); host keys are checked against known_hosts: a new key is shown with its fingerprint to confirm, a changed key is refused. The first command reads `$HOME` and `uname -sm`.)
- **Where:** `src/main/providers/ssh.ts` (`establishSshSession`, `loadPrivateKey`)
- **Uses:** ssh2 `Client.connect`, SFTP `realpath('.')`

### SSH-003 One connection per host
- **What:** Hosts are keyed "user@host". A connection stays open for the life of the host, whether or not any folder is open, and is shared by the engine tunnel, every remote workspace, terminals and git probes. Connecting to an already connected host reuses it. The host's engine is provisioned and started during connect, so provisioning errors appear in the connect dialog; a failed first connect is torn down so a retry starts clean. (Rust app, P3-M1: one OpenSSH ControlMaster per host; the key keeps "user@host" for port 22 and is "user@host:port" otherwise; two connects at once share one attempt; P3-M2: the engine is installed / started during connect with its progress and errors in the Connect dialog, and a failed first connect is torn down.)
- **Where:** `src/main/ipc.ts` (`connectSshHost`, `disconnectHost`), `src/main/engine.ts` (`registerEngineTarget`)
- **Uses:** `project:connectSsh`

### SSH-004 Engine provisioning on the remote host
- **What:** On connect, the app finds Node ≥ 18 on the host: PATH under a login shell, then nvm, fnm, `/usr/local/bin`, `/opt/homebrew/bin`, `/usr/bin`, `~/.local/bin` and nvm/fnm version folders. Without it, connect fails with a "requires Node.js (>=18)" or "too old" error. If `~/.agent-studio-server/<ENGINE_ID>/dist/cli.js version` doesn't print the current engine id, it uploads the arch-neutral `engine.tgz` over SFTP, unpacks it and verifies the version. It then makes sure the Claude native binary matches the host (linux/darwin × x64/arm64, musl detected): it runs `npm pack` for the matching `@anthropic-ai/claude-agent-sdk-<os>-<arch>` into a shared cache `~/.agent-studio-server/natives/` and symlinks it in. This needs npm on the remote and fails with a clear message otherwise. Banner/MOTD output from login shells is ignored. (Rust app, P3-M2: the same scripts verbatim and the same `~/.agent-studio-server/<ENGINE_ID>/` layout and natives cache, so the Electron app and the Rust app share one install per build; the tarball is the installed Electron app's own `engine/dist-pack/engine.tgz` — the build the local engine runs — piped over the ControlMaster (`cat > tmp && mv`) instead of SFTP; every command has a timeout; "Installing Agent Studio on <host>…" shows while it runs.)
- **Where:** `src/main/ssh-provision.ts` (`resolveRemoteNode`, `provisionEngine`, `nativeScript`), `engine/dist-pack/engine.tgz`
- **Uses:** `ssh exec sh -lc …` (node probe, `cli.js version`, `mkdir -p`, `tar xzf`, `uname`, `ldd --version`, `npm pack`, `ln -s`); SFTP `fastPut`

### SSH-005 Remote engine start and tunnel
- **What:** After provisioning, `cli.js connect-info` starts (or reuses) the remote engine daemon, retiring daemons of other builds, and prints its Unix socket. The app forwards that socket over SSH (OpenSSH streamlocal) and talks to the engine over the forwarded stream. Older engine folders are then pruned unless a running process still uses them. If the server doesn't support socket forwarding the error is "The SSH server does not support Unix-socket forwarding (streamlocal)." The daemon keeps running on the remote, so a reconnect finds the same live sessions. (Rust app, P3-M2: before connect-info the remote engine guard lists the host's engine daemons (`ps` over exec) and refuses when only another build runs there — connecting would retire the other app's daemon — unless `--allow-engine-restart`; the socket is forwarded with `ssh -O forward -L <local.sock>:<remote.sock>` over the master and the ordinary engine client talks to the local end.)
- **Where:** `src/main/ssh-engine.ts` (`connectRemoteEngine`, `connectInfo`, `streamLocalForward`), `src/main/ssh-provision.ts` (`pruneOldEngines`), `src/main/engine.ts`
- **Uses:** `ssh exec <node> ~/.agent-studio-server/<id>/dist/cli.js connect-info`; `openssh_forwardOutStreamLocal`

### SSH-006 Saved hosts and auto-reconnect on launch
- **What:** A successful connect saves the host (host, port, username, key path) to `remote-hosts.json` in userData. The password is saved only when OS encryption (safeStorage) is available. On startup every saved host reconnects independently; hosts that fail still appear, marked "lost", with a Reconnect action. A password that can't be decrypted falls back to key or agent auth. (Rust app, P3-M1: the app's own `remote-hosts.json` (Electron's shape + `alias`, no password); Electron's list is imported once and by the gear's Re-import, its encrypted passwords ignored (D27); P3-M2: saved hosts reconnect on launch without asking (saved secrets only — a host that needs a password or a new host key shows "error" until Reconnect); Disconnect keeps the host listed with `autoConnect: false`.)
- **Where:** `src/main/remote-hosts.ts`, `src/main/ipc.ts` (`ssh:reconnectSaved`), `src/renderer/src/App.tsx`
- **Uses:** `window.studio.reconnectSavedHosts` → `ssh:reconnectSaved`

### SSH-007 Connection health, recovery and reconnect
- **What:** When a host's engine link drops it shows as "reconnecting", and main retries up to 10 times (0.5, 1, 2, 4, 8 s plus jitter) before giving up as "lost". The renderer then retries lost hosts in the background after 15 s, 30 s, 60 s, then every 120 s, until connected or forgotten. A manual Reconnect tears down any stale connection and connects fresh from the saved credentials ("No saved credentials for <host>" if none); failure shows the error banner. (Rust app, P3-M2: one reconnect loop per host — the 10 tries also re-make the SSH connection when the master itself died (Electron retries on the dead ssh2 client first, PLAN bug 3), then the lost host is retried at 15 / 30 / 60 / 120 s; automatic attempts never ask (saved secrets only); a different engine build on the host or a refused login is "error" at once (not retried); the open session's chat shows the host's banner and resyncs on reconnect.)
- **Where:** `src/main/acp-ipc.ts` (`handleDrop`, `reconnect`), `src/main/ipc.ts` (`ssh:reconnect`), `src/renderer/src/App.tsx` (auto-reconnect effect, `reconnectRemote`)
- **Uses:** `acp:engine-status` events; `window.studio.reconnectSsh` → `ssh:reconnect`

### SSH-008 Remote Hosts dialog
- **What:** Opened from the activity-bar gear menu → "Remote Hosts". It lists known hosts, each with a server icon, label, and status "connected", "reconnecting" or "lost". Connected or reconnecting hosts offer "Disconnect"; lost hosts offer "Reconnect" and "Forget". Empty state: "No remote hosts yet. Connect one to get started." Footer: "Close" and "Connect host…" (opens SSH-001). Clicking the backdrop closes it. (Rust app, P3-M2: each row also shows the provisioning step ("Installing Agent Studio on …"), the reconnect try (n of 10), the host's system and session count, and the last error; lost / error / off hosts offer Reconnect (Connect when off), Edit (the Connect dialog filled from the record) and Forget; a "Re-import from Agent Studio (Electron)" link sits in the footer (D27). The status bar has one item for all hosts that opens this dialog (D31 (6)).)
- **Where:** `src/renderer/src/components/RemoteHostsDialog.tsx`, `src/renderer/src/components/ActivityBar.tsx`
- **Uses:** renderer only (actions call SSH-007 / SSH-009)

### SSH-009 Disconnect / forget a host
- **What:** Disconnect (or Forget) drops all of the host's workspaces and session workspaces, its engine and its SSH connection, and removes it from saved hosts so it won't reconnect on launch. Its live sessions disappear from the list and the project history is rescanned. (Rust app, P3-M2: Disconnect ends the engine client, the tunnel and the SSH master and removes the host's sessions from the list, but keeps the host in Remote Hosts with `autoConnect: false` (not reconnected on launch); Forget also removes the saved record and its saved password.)
- **Where:** `src/main/ipc.ts` (`ssh:disconnect`, `disconnectHost`), `src/renderer/src/App.tsx` (`disconnectRemote`)
- **Uses:** `window.studio.sshDisconnect` → `ssh:disconnect`

### SSH-010 Remote folder picker
- **What:** "Open Remote Folder" starts at `~` (the remote home) and lists only subfolders, sorted by name, with symlinks to folders followed, plus ".." when not at `/`. Clicking a folder enters it; typing a path and pressing Go or Enter jumps there. A New-folder button adds an inline name field: Enter creates the folder and enters it, Escape (or blurring while empty) cancels, and names containing "/" or equal to "." or ".." are rejected. "Open <basename>" roots a workspace at the current folder (it must be a directory). States: "Loading…", "No subfolders here", inline errors. It's reached from the command palette's "Browse folder…" on a remote host, which then starts a session there; App's own picker instance is never opened.
- **Where:** `src/renderer/src/components/RemoteFolderPicker.tsx`, `src/renderer/src/components/CommandPalette.tsx`, `src/main/providers/ssh.ts` (`listRemoteDirs`, `makeRemoteDir`, `resolveRemoteDir`), `src/main/ipc.ts` (`expandRemote`)
- **Uses:** `window.studio.sshListDir` → `ssh:listDir`, `sshMakeDir` → `ssh:makeDir`, `sshOpenRemote` → `ssh:openRemote` (SFTP `realpath`, `readdir`, `stat`, `mkdir`)

### SSH-011 Remote workspaces survive reconnects
- **What:** Remote folders (open workspaces and session-followed folders) are remembered until closed or until their host is disconnected on purpose. After a dropped and restored connection they come back on the new connection the next time they're used, so file, git and media calls don't fail with "Project is not open".
- **Where:** `src/main/provider-registry.ts` (`get`, `dropHost`), `src/main/ipc.ts`
- **Uses:** main-side only

### SSH-012 Remote file and git operations
- **What:** In SSH workspaces, file operations use SFTP. Git, delete and the quick-open listing run as shell commands over SSH with single-quoted arguments and capped output (git output 16 MB, file listing 64 MB; "git produced more output than the display limit"). Behaviour otherwise matches local, except that delete is permanent and there is no Reveal in File Manager.
- **Where:** `src/main/providers/ssh.ts` (`exec`, `shellQuote`), `src/main/ssh-exec.ts`
- **Uses:** `ssh exec git -C '<root>' …`, `rm -rf --`, `find`

> Not found: no "host sandbox check" (bwrap / socat / user-namespace probe), banner or how-to-fix dialog exists in this checkout. Grepping `src/` and `engine/src` for `bwrap|bubblewrap|socat|userns` finds nothing, so no SSH entry is written for it.

## Skills library

### SKILL-001 Skills Manager window
- **What:** A large overlay opened from the activity-bar gear menu → "Skills". Header buttons: New, Scan, Expand/Restore (double-clicking the header also toggles it) and Close; clicking the backdrop also closes. Escape first closes an open dialog, then cancels an edit, then closes the manager. The library lives locally in `<userData>/skills`.
- **Where:** `src/renderer/src/components/SkillsManager.tsx`, `src/renderer/src/components/ActivityBar.tsx`, `src/renderer/src/skills-store.ts`
- **Uses:** `window.studio.skills.list` → `skills:list`

### SKILL-002 Skill list (Active / Collected)
- **What:** The left rail lists library skills deduped by name: the representative copy is library, then local, then remote, with personal before project. They're grouped into "Active" (with the hint "None yet — tick a skill to offer it to your projects" when empty) and "Collected", each with a count and sorted by name. Skills whose SKILL.md lacks name and description frontmatter get a red "Missing frontmatter" icon (the name falls back to the folder name). Empty library: "Library empty — Scan to collect skills" (or "Scanning…").
- **Where:** `src/renderer/src/components/SkillsManager.tsx`, `src/main/skills-library.ts` (`listLibrarySkills`, `parseFrontmatter`)
- **Uses:** `skills:list`

### SKILL-003 Scan hosts for skills (pending approval)
- **What:** Scanning asks every connected host's engine for its personal (`~/.claude/skills`) and project skills. Sources not yet collected are copied into a pending area. Each source is pulled in only once (a ledger), so rejected or deleted skills don't come back, and a source with the same name as a library or pending skill is skipped (first source wins). Scans run when the manager opens, whenever a remote host's connection state changes, and from the Scan button (which spins while scanning). New finds raise "N new skill(s) awaiting approval". Hosts that couldn't be scanned are reported as unreachable.
- **Where:** `src/main/acp-ipc.ts` (`skills:scan`), `src/main/skills-library.ts` (`stagePendingSkill`, ledger `skills-collected.json`, `skills-pending.json`)
- **Uses:** `window.studio.skills.scan` → `skills:scan`; engine `sm.listSkills()`, `sm.readSkill(dir)`

### SKILL-004 Approve / reject pending skills
- **What:** A "Pending approval" group (with a count) lists staged skills with inline Approve (✓) and Reject (×) buttons, plus "Approve all" and "Reject all". Selecting a pending skill shows a note "Pending approval — scanned from <host · personal skills | host · project /path>" with Reject and Approve buttons. Approving moves the skill into the library as inactive, and fails if a library skill of that name exists. Rejecting deletes it. Bulk actions report failures one by one, then "Approved/Rejected N skill(s)".
- **Where:** `src/renderer/src/components/SkillsManager.tsx`, `src/main/skills-library.ts` (`approvePendingSkill`, `rejectPendingSkill`)
- **Uses:** `skills.approve` → `skills:approve`, `skills.reject` → `skills:reject`

### SKILL-005 Skill viewer
- **What:** Selecting a skill shows its name and, nested under its row when there's more than one file, its files (SKILL.md, then resources sorted, at most 200, up to 6 folders deep). Markdown files get Preview/Raw tabs. The SKILL.md preview hides the frontmatter, links don't navigate, and images show as their alt text. Raw shows the file verbatim. Binary resources show "Binary file (size) — preview not available". Files over 2 MB are cut with "… (truncated)". Other states: "Select a skill to view it", "Loading…", "File not found".
- **Where:** `src/renderer/src/components/SkillsManager.tsx` (`stripFrontmatter`), `src/main/skills-library.ts` (`readSkillDir`, `walkResources`), `src/main/acp-ipc.ts` (`readSkillFiles`)
- **Uses:** `skills.read` → `skills:read` (library/pending read locally; host/project read via engine `sm.readSkill`)
- **GPUI:** hard in GPUI — react-markdown HTML rendering (same as EDIT-014, without Mermaid).

### SKILL-006 Edit a library skill file
- **What:** For a library skill's text file, the pencil button or a double-click on the viewer opens a plain textarea in Raw mode with Cancel and Save buttons; Ctrl/Cmd+S also saves. Saving overwrites the file (paths can't escape the skill folder), shows "Saved" and reloads. Pending skills and binary files can't be edited. Changing the selected file or skill drops the edit.
- **Where:** `src/renderer/src/components/SkillsManager.tsx`, `src/main/skills-library.ts` (`writeLibraryFile`)
- **Uses:** `skills.writeFile` → `skills:writeFile`

### SKILL-007 New skill
- **What:** "New skill" prompts for a name (placeholder "skill-name"). The name is cleaned up (slashes become "-", leading dots and repeated spaces removed) and creates `<library>/<name>/SKILL.md` from a template with name/description frontmatter. New skills start Active, and the manager selects them. A duplicate name fails with "A library skill named "<x>" already exists".
- **Where:** `src/renderer/src/components/SkillsManager.tsx`, `src/main/skills-library.ts` (`createLibrarySkill`, `sanitizeName`)
- **Uses:** `skills.create` → `skills:create`

### SKILL-008 Duplicate a skill
- **What:** The Duplicate button prompts with "<name>-copy" and copies the selected skill's files from any source (library, or a host/project via the engine) into a new library folder. The copy inherits the source's Active state; truncated binaries are skipped. A taken name fails.
- **Where:** `src/renderer/src/components/SkillsManager.tsx`, `src/main/skills-library.ts` (`importIntoLibrary`)
- **Uses:** `skills.import` → `skills:import`

### SKILL-009 Delete a skill
- **What:** The Delete button confirms "Delete "<name>"?" ("This permanently removes it from the app library.") and removes the skill folder and its Active flag. Only folders directly inside the library can be deleted.
- **Where:** `src/renderer/src/components/SkillsManager.tsx`, `src/main/skills-library.ts` (`deleteLibrarySkill`)
- **Uses:** `skills.remove` → `skills:delete`

### SKILL-010 Mark skills Active
- **What:** Each rail row has a checkbox that adds the skill to, or removes it from, the curated Active set offered to projects (saved by folder name in `skills-active.json`). It updates instantly and reloads to undo on failure.
- **Where:** `src/renderer/src/skills-store.ts` (`setActive`), `src/main/skills-library.ts` (`setSkillActive`)
- **Uses:** `skills.setActive` → `skills:setActive`

### SKILL-011 Library folder footer
- **What:** A footer shows the library root, or the selected library skill's folder. Its buttons open that folder in the OS file manager (creating the library root if missing; only paths inside the library) and copy the path ("Path copied").
- **Where:** `src/renderer/src/components/SkillsManager.tsx`, `src/main/acp-ipc.ts` (`skills:revealLibrary`)
- **Uses:** `skills.revealLibrary(dir?)` → `skills:revealLibrary` (Electron `shell.openPath`)

### SKILL-012 Disconnected hosts in the Skills Manager
- **What:** A "Disconnected" section lists hosts that are lost or that the last scan couldn't reach, each with a Reconnect button (SSH-007).
- **Where:** `src/renderer/src/components/SkillsManager.tsx`
- **Uses:** `ssh:reconnect`

### SKILL-013 Project Skills tab and injection
- **What:** The right panel's Skills tab for the active workspace shows "In this project" (`.claude/skills` under the root), "Personal" (the host's `~/.claude/skills`) and "Active skills", the library's Active set, with "Show all (N)" / "Show active only". Library rows have a checkbox and an Inject button, which reads Update when the project already has that folder. "Select all" (which can show a partial state) and "Inject selected (N)" inject in bulk. Injecting copies the library folder into `<root>/.claude/skills/<name>`, replacing any existing copy, over SFTP for SSH projects. Toasts: "Injected "<name>" into <project>" / "Injected N skills into <project>". Right-click a row for Copy Name, Copy as @mention and Copy Path, plus Active and Inject/Update on library rows. The panel filter matches name or description; Refresh reloads. Empty states point to the Skills Manager.
- **Where:** `src/renderer/src/components/SessionSkillsPanel.tsx`, `src/main/ipc.ts` (`skills:inject`), `src/main/acp-ipc.ts` (`skills:forProject`)
- **Uses:** `skills.forProject` → `skills:forProject` (engine `sm.listSkills(cwd)`), `skills.inject(wsId, dir)` → `skills:inject` (provider `createDir` / `deleteEntry` / `uploadDir`)
