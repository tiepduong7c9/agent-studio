# app-rs — Agent Studio in Rust + GPUI

The Rust + [GPUI](https://gpui.rs) rewrite of the Agent Studio desktop app
(plan: `docs/rewrite/PLAN.md`). It connects to the local engine daemon, lists
sessions, attaches to one and streams its chat, sends prompts, stops, and
answers permission requests. The Node `engine/` is unchanged; this app is just
another client of it (`docs/rewrite/ENGINE-PROTOCOL.md`).

Status: **Phase 2, milestone P2-M7 done** (`docs/p2-m7-acceptance.md`): session links (the
title-bar link button with its count, the Links dialog with the repo first, a
row's "Open in…" menu), ticket patterns (gear → Ticket Patterns) and PR / ticket
badges captured from the chat (title pill, board cards, switcher, search), and
the board card's worktree chip; tags are dropped from the rewrite (PLAN D21).
Earlier milestones: P2-M6 notifications / theme, P2-M5 accounts, P2-M4 board,
P2-M3 tasks (their `docs/p2-mN-acceptance.md`). P2-M2: New
agent / Agent settings / Delete agent dialogs, the Characters dialog and the
session menu's Character ▸ (with faces), Agent settings… and Delete agent…, the
Team "+", a gear menu with About, the **import of the Electron app's data**
(characters, pins, captures, …: `electron-export.json` written by the Electron app,
else a temp copy of its localStorage LevelDB; `docs/rewrite/ELECTRON-DATA.md`),
and avatar motion paused while the window is in the background. P2-M1
(`docs/p2-m1-acceptance.md`): the sessions roster on the right (Needs you,
Scheduled, Team grouped by character with an agent's tasks nested under it,
Recent), the running strip under the title bar (Needs you / Running / Recent,
amber or blue), the roster toggle with its needs-you badge, the roster sash,
"seen" tracking from window focus, last-viewed times, character avatars (the 54
animal faces) that move like Electron's, and starting a not-running agent's
front chat. Phase 1 (M1–M5) is code-complete (`docs/phase1-summary.md`). M5: reconnect with Electron's backoff and resync
after the daemon or socket drops (connection banner), the loading overlay,
mode / model / effort pickers, context menus (link menu, session menu), the
session pill with inline rename, regenerate / restart / delete, toasts and
dialogs, reading bookmarks and the New Session picker (`docs/m5-acceptance.md`).
Milestone 4: images in assistant markdown,
plans, tool results and user bubbles (files, `data:`, https), placeholders
that say why an image can't show (Electron's texts), the per-session lightbox
gallery; loading/decoding off the UI thread with a bounded cache; results in
`docs/m4-acceptance.md`. Milestone 3: syntax-highlighted code blocks
(syntect), GFM footnotes, tool-call cards with inline diffs and output,
thinking blocks, the plan card, permission cards with the plan as markdown,
and question forms (`docs/m3-acceptance.md`). Milestone 2:
multi-line composer on gpui-component's `Textarea` (drafts, history, `/` and
`@skill` suggestions, `/new`, `/resume` picker, pasted images, context meter)
and Mention in the selection popover (`docs/m2-acceptance.md`). Milestone 1:
crate split, incremental thread model, markdown block model, selectable
markdown thread with copy (`docs/m1-acceptance.md`).

![P2-M2 New agent from the Team "+"](docs/p2-m2-new-agent.png)

![P2-M2 Characters dialog with the imported Electron characters](docs/p2-m2-characters.png)

![P2-M1 roster, running strip and pill](docs/p2-m1-roster.png)

![M5 model picker with the "More models" flyout](docs/m5-pickers.png)

![M5 reconnect banner after the daemon was killed](docs/m5-banner.png)

![M4 images: a pasted image in the bubble, a tool screenshot under its collapsed card, a project PNG](docs/m4-images.png)

![M4 lightbox: 3 / 6 with caption, path, Open file and Reveal](docs/m4-lightbox.png)

![M3 tool cards: Read output with a dimmed system reminder, an Edit diff with its +2 badge, a failed command, a search](docs/m3-tool-cards.png)

![M3 highlighted code and a table](docs/m3-code-table.png)

![M2 composer: a Mention quote, two typed lines, "@" with the engine's skills, a pasted image](docs/m2-composer.png)

![M1 thread: table, task list, nested list, code block with Copy, file and web links, error and interrupted rows; text selected across two messages with the Copy popover](docs/m1-thread.png)

## Trying the Rust app (macOS, Apple Silicon)

`Agent Studio GPUI.app` runs next to the installed Agent Studio (Electron) app,
on the same engine and the same sessions. It is for **local sessions only**
until Phase 3.

**Install**

1. Agent Studio (Electron) must be installed, in `/Applications` or
   `~/Applications` — the Rust app uses its engine.
2. Build the app from a checkout (needs Rust; no engine build needed):
   `app-rs/scripts/package-macos.sh` → `app-rs/target/macos/Agent Studio GPUI.app`
   (~31 MB). `MAC_SIGN_IDENTITY="<certificate>"` signs with a certificate,
   otherwise the signature is ad-hoc, like a local Electron build.
3. Quit it if it is running, then drag it into `/Applications`.
4. First launch: it isn't notarised, so right-click it → **Open** (or System
   Settings → Privacy & Security → **Open Anyway**). With an ad-hoc signature
   macOS may ask again after each rebuild.

**How it shares the engine**

- It runs `Agent Studio.app/Contents/Resources/engine/dist/cli.js connect-info`
  with the Electron app's own binary as Node (`ELECTRON_RUN_AS_NODE=1`,
  `AGENT_STUDIO_MCP=1`) — the same engine, binary and command line the Electron
  app uses, so both get the same ENGINE_ID and share **one daemon**. Either app
  can start first; whichever starts the daemon, the other connects to it.
- **It never stops your daemon.** Before every `connect-info` (at startup and on
  each reconnect) it lists the running engine daemons (`ps`; their
  `--engine-id=` / `--state-dir=` markers). If only a daemon of *another* build
  runs on `~/.agent-studio` — which `connect-info` would retire — it doesn't
  connect: at startup it shows "Another engine build is running" with both
  builds and what to do; on reconnect the banner says so. To replace the running
  daemon on purpose: `open -a "Agent Studio GPUI" --args --allow-engine-restart`.
- After an update of the Electron app, the new Electron replaces the daemon as
  it always does; the Rust app's connection drops, and its reconnect reads the
  engine id from disk again — now the new build — and reconnects.
- If no Agent Studio app is found it shows where it looked; it never falls back
  to another engine. Overrides (run the binary from Terminal to pass them):
  `AGENT_STUDIO_ELECTRON_APP=/path/to/Agent Studio.app`, or
  `AGENT_STUDIO_ENGINE_DIR=<engine folder>` + `AGENT_STUDIO_NODE=<node>`, e.g.
  `AGENT_STUDIO_ELECTRON_APP=~/Apps/Agent\ Studio.app "/Applications/Agent Studio GPUI.app/Contents/MacOS/agent-studio-gpui"`.
- Its own files: `~/Library/Application Support/agent-studio-rs` (bookmarks,
  recent commands) and the log `~/Library/Logs/Agent Studio GPUI/app.log`. It
  doesn't write the Electron app's data (`.../Application Support/agent-studio`).

**What works (Phase 1):** the local session list; chat with streaming,
markdown, highlighted code, tool cards with diffs, thinking, plan, permission
cards and question forms; images and the lightbox; the composer (multi-line,
drafts, history, `/` and `@`, `/new`, `/resume`, pasted images, Mention);
mode / model / effort pickers; rename, regenerate title, restart, delete; New
Session (folder picker); reading bookmarks; reconnect after the daemon restarts.
Per-ID status: `docs/phase1-summary.md`.

**P2-M1 adds:** the roster, the running strip, needs-you, avatars, opening a
not-running agent. View prefs (roster visibility and width, last viewed) live
in `agent-studio-rs/agent-studio.view-prefs.json`.

**P2-M2 adds:** creating, configuring and deleting agents; characters (dialog
and Character ▸); the gear menu (title bar, right) with About. **Your Electron
data is imported**: at start and whenever it changes the app reads
`~/Library/Application Support/agent-studio/electron-export.json` (written by an
Electron build that has the export, commit `9ac1c9c`) or, without it, a temp
copy of that folder's `Local Storage/leveldb` — it never writes Electron's
files. Your agents then show their Electron faces. Gear → "Re-import from Agent
Studio (Electron)" re-applies it. Adding Claude accounts and signing in come
with P2-M5.

P2-M3…M5 added task cards and the studio relay, the board, pins and the
palette, accounts, sign-in and the status bar.

**P2-M6 adds:** the colour theme — the palette button in the activity bar
(Light Modern, Dark Modern, or System to follow macOS), saved in
`studio.colorTheme.json`; your Electron theme is taken over while the Rust app
has none of its own. **OS notifications** when a session finishes or waits for
you while the app is in the background (click one to open that session; coming
back to the app clears them) and the **dock badge** with the needs-you count.
macOS asks once whether "Agent Studio GPUI" may send notifications; to check a
fresh install, run `"/Applications/Agent Studio GPUI.app/Contents/MacOS/agent-studio-gpui"`
with `AGENT_STUDIO_NOTIFY_SELFTEST=1`: a test notification appears after 3 s
(the log says whether macOS refused it).

**Signing in has no terminal any more** (D19): the dialog has an "Open
sign-in page" button, the code field and a status line; the raw output is
under "Details". When a session's login expires, its chat shows
"<account> is signed out — Sign in"; after signing in, "Retry" sends the last
prompt again.

**Not yet:** remote sessions on the board / palette / new-session targets / folder picker (P3-M3; SSH hosts, their engine and their sessions in the roster came with P3-M1/M2); agent export / import
(P2-M8; tags are dropped, PLAN D21); files,
editors, skills — file links only log (Phase 4; the terminal, Source Control and Git Graph are dropped, PLAN D18); HTML preview,
in-app browser, Mermaid (Phase 5); auto-update; one window only; IME is untested.

**Reporting problems:** say what you did and what you saw (a screenshot helps),
the engine id at the bottom of the session list (`engine 0.5.13+…`), and attach
`~/Library/Logs/Agent Studio GPUI/app.log` — send it to the agent-studio agent in
chat. Running the binary from Terminal shows the same log live.

![Refusal screen: another engine build is running](docs/dogfood-conflict.png)

## Layout

| crate | what |
|---|---|
| `crates/core` (`studio_core`) | Pure app logic, **no GPUI, no IO** (serde, pulldown-cmark, syntect). `cards.rs`: what tool / thinking / plan / permission / question cards show — LCS line diff, tool output unfencing, form fields and answers (port of `AcpThread.tsx`'s inline logic; `tool-cards.json`). `highlight.rs` (feature `highlight`, default on): syntect → token classes, resumable while a block streams. `html.rs`: `htmlDocument`. `thread.rs`: thread items and the incremental `ThreadModel` (`apply(event) -> Delta`; `build_thread` = fold of `apply`; port of `buildThread.ts`). `markdown.rs`: markdown → block model (GFM tables, task lists, strikethrough, footnotes, bare-URL autolinks, raw HTML as text), `reparse_tail` for streaming, file links. `file_refs.rs`: port of `file-refs.ts` (CHAT-011/012). `selection.rs`: selection in model coordinates (row, fragment, offset) and copy text. `composer.rs`: drafts, recent commands, `/` and `@skill` suggestions, prompt history, Mention quote, what Enter sends, which key does what (port of `drafts-store.ts`, `command-history.ts` and `AcpThread.tsx`'s inline logic). `resume.rs`: port of `resume-command.ts`. `media.rs` (M4): port of `chat-media.ts` (`classifyImageSrc`, tool images, `isFenceClosed`, `textKey`) plus `ChatImage`'s placeholder/caption logic, `data:` decoding, lightbox paging, agent roots (`chat-media.json`).  M5: `models.rs` (mode / model / effort pickers + their state, `pickers.json`), `bookmarks.rs` (`bookmarks.json`), `new_session.rs` + `fuzzy.rs` (`new-session.json`, `fuzzy.json`), `session.rs` (`SessionMeta`, session-format helpers, pill status, lane, connection banner, reconnect backoff; `title-bar.json`), `overlay.rs` (CHAT-004 timing). P2-M1: `attention.rs` (needs-you.ts), `roster.rs` (roster-groups.ts + the roster / strip / toggle logic; `roster.json`), `recent.rs`, `characters.rs` (animals, FNV-1a look mapping, the v3 store, adoption, display titles, interim agent faces; `characters.json`), `view_prefs.rs`, `motion.rs` (the avatar keyframes and the dot pulse as functions of time). P2-M2: `agents.rs` (AgentInfo, ClaudeAccount, the agent dialogs, account picker, characters dialog, Character submenu, session / gear menus, About; `agents.json`), `electron_data.rs` (the Electron export, Chromium LevelDB key/value decoding, the merge into the Rust stores; `electron-export.json`). P2-M3: `app_messages.rs` ("[Agent Studio]" prompts: the system line and task-update cards from `_meta` or the text, card texts, "Open task" target; `app-messages.json`), `studio.rs` (the agent-studio MCP tools' texts and rules: lanes, session lines, turns, clipping; `studio-tools.json` with `engine_client::studio`), `thread.rs` `rail_segments` (CHAT-018). P2-M4: `board.rs` (the sessions board: columns, ordering, card and pin texts, idle collapse, filters, search, offline pins, badge fit; `board.json`), `navigation.rs` (palette commands and ranking, step keys, the session switcher; `navigation.json`), `view_prefs.rs` pins, pin metadata, unread. P2-M5: `accounts.rs` (usage key / target, short email, peak window, plan label, the usage button and popover, threshold warnings, polling targets, the sign-in texts and code field, "Add account…"; `accounts.json`, `login-code.json`), `theme.rs` (P2-M6: VS Code's colour resolver and color.js arithmetic, tokenColors → token rules, the stored-id fallback + System; VS Code's registry and the two built-in themes embedded from `data/themes.json`, generated by `npm run fixtures`; `theme.json`), `notify.rs` (P2-M6: the finished / waiting watcher, outstanding notifications, the badge count, the prune gate; `notifications.json`), `terminal.rs` (the hidden sign-in PTY's minimal screen model: UTF-8, cursor / erase sequences, OSC 8 links, scrollback), `signin.rs` (D19: expired-login detection, the sign-in dialog's phases and status line, the signed-out card, this machine's own login command; `sign-in.json`). P2-M7: `links.rs` (session-links.ts / capture-store.ts: link extraction with the WHATWG `url` parser, the repo link, the Links dialog's texts, the target menu, ticket patterns on `fancy-regex`, captures, the capture store and its Electron merge, pill badges; `session-links.json`), `git_info.rs` (worktree.ts `parseWorktreeInfo`, the worktree chip; `git-parse.json`). P3-M1: `ssh.rs` (host identity with the port, the port rule, shell quoting, the ssh master / mux exec / `-O` / `-G` argument lists, askpass prompt classification, the host-key and secret dialogs' texts, ssh stderr → clean errors, the Keychain tool's input and output, saved hosts and the Electron import; `ssh.json`). P3-M2: `remote.rs` (the engine on a host: Electron's node probe, native-binary and prune scripts verbatim — a test checks every line against `ssh-provision.ts` — the `~/.agent-studio-server/<ENGINE_ID>/` layout and its commands, the remote `ps` for the guard, the per-host states and labels, the lost-host retry schedule). Dogfood: `engine_guard.rs` (recognising engine daemons on a `ps` line — a port of `parseDaemonCmd`, wider for marked daemons — the connect/refuse verdict, and the refusal / not-installed texts). |
| `crates/host` | Side effects behind traits, **no GPUI** (PLAN §2.1): `electron_data.rs` (P2-M2: finding the Electron app's data — the export file or a temp copy of its localStorage LevelDB read with rusty-leveldb; read-only), `motion.rs` (P2-M1: the OS reduce-motion setting), `badge.rs` (P2-M6: the dock badge — NSDockTile through objc2-app-kit, which gpui already links; Linux: none yet), `pty.rs` (P2-M5: a shell in a pseudo-terminal on `portable-pty`, for the sign-in dialog; output never logged), `opener.rs` (M5) — open a link in a new browser window (BROW-003, Linux `xdg-settings`, else the OS handler; P2-M7: the browsers found on PATH, open in one of them), `git.rs` (P2-M7: a folder's worktree identity via `git rev-parse`, the `origin` / first remote URL); `media.rs` — `MediaProvider` (what chat images are read through; local now, SSH in Phase 3), `LocalFs` (confined like `providers/local.ts`, Electron's `404 …` reasons), `fetch_https` (system `curl`, https only, 25 MB). P3-M1 (D25): `ssh.rs` (one OpenSSH ControlMaster per host as the app's own child, mux exec with timeouts and caps, bytes decoded once complete, shared connects, reconnect, upload), `askpass.rs` (the app binary as SSH_ASKPASS: a token-checked private socket; the helper mode), `ssh_auth.rs` (who answers ssh's questions: typed → saved → the user), `secrets.rs` (the Keychain through `security`, a memory store for the sandbox); `tests/support/sshd.rs` (a throw-away unprivileged sshd, D28). P3-M2: `remote.rs` (provision with the cached-install version check, the remote engine guard, connect-info, the tunnel `ssh -O forward -L <local.sock>:<remote.sock>` over the master, the engine client over it; `tests/remote_contract.rs`, 6 tests against throw-away sshds with a temp remote HOME). |
| `crates/engine_client` | Engine client, **no GPUI**: `hub.rs` (M5: reconnect with Electron's backoff, `Connector`s for the local engine and the sandbox, the attach protocol; a guard refusal stops the loop), `guard.rs` (which engine: the installed Electron app's, overrides; `LocalEngine` = guarded `connect-info` + connector), wire codec (`wire.rs`), blocking IPC client over the Unix socket with a reader thread (`client.rs`), typed `sessionManager` calls (`api.rs`), `connect-info` / daemon start (`engine.rs`), attach/seq-dedupe state that keeps the `ThreadModel` and returns deltas (`attach.rs`), a throwaway fake-adapter daemon (`sandbox.rs`), and `studio.rs` (P2-M3: the studio relay — `StudioTools` over `StudioOps`, waiting for turns, `serve` claims each relayed call and answers it). `sandbox.rs` P3-M2: `RemoteKit` (the sandbox engine as an `engine.tgz` with a stand-in Claude SDK, a temp remote home per test host with the natives cache pre-seeded, the environment every "remote" command runs with; the sandbox stops its remote daemons when dropped). Re-exports `studio_core::thread` as `engine_client::thread`. |
| `crates/ui` | Reusable GPUI widgets, never talks to the engine: `theme.rs` (P2-M6: the palette resolved from the current VS Code theme, swapped at runtime; views read it through accessors — `rgb(BG())` — every frame), `avatar.rs` (P2-M1: avatar on its disc with a motion frame, status dot with the pulse; the 54 faces are embedded by `assets.rs` as `animals/<name>.png`), `menu.rs` (M5: context menus and dropdowns — rows, ✓, descriptions, submenus, outside-click / Escape), `selectable_text.rs` (a `StyledText` wrapper that paints the selection, link cursors, and registers its layout for hit-testing), `markdown_view.rs` (blocks → elements: headings, lists, task lists, tables, quotes, rules, highlighted code blocks with Copy, "Open in browser" for html fences), `code.rs` (token colours + highlight cache), `assets.rs` (embedded Lucide icons served as `icons/<name>.svg`), `theme.rs`, `probe.rs` (scripted selection/copy checks + frame timing used by the bench and the bake-off). |
| `crates/app` | The GPUI app: `workspace.rs` (sessions list, header, engine events → deltas, composer events → engine calls), `thread_view.rs` (the chat thread: virtual list spliced by deltas, rows, timeline dots, selection, copy, Copy/Mention popover, auto-scroll), `thread_view/cards.rs` (thinking, tool, plan, permission and question cards), `thread_view/media.rs` (inline images, placeholders, lightbox), `images.rs` (image store: background load + decode, 4096 px cap, 256 MB LRU), `composer.rs` (gpui-component `Textarea` + capture-phase key handling, suggestion popups, `/resume` picker, attachments, toolbar), `chrome.rs` (M5: session pill + menu, rename, banners, overlay, toasts, dialogs), `palette.rs` (M5: New Session picker), `thread_view/bookmarks.rs` (M5: bookmarks, link menu), `roster.rs` (P2-M1: roster, strip, toggle, sash, seen tracking, view prefs and characters persistence, the animation ticker — paused in the background since P2-M2), `agents.rs` (P2-M2: New agent / Agent settings / Delete agent / Characters dialogs), `team.rs` (P2-M2: opening them, their events, gear menu, Character ▸, the runtime import), `import.rs` (P2-M2: the Electron import into the Rust files), `thread_view/app_cards.rs` (P2-M3: task-update cards and the app's system line), `tasks.rs` (P2-M3: "Open task" targets, the controller role and badge, starting the studio relay), `board.rs` (P2-M4: the board, pins, unread, the activity bar), `titlebar.rs` (P2-M4: the frameless title bar in its three modes), `switcher.rs` (P2-M4: the session switcher; `palette.rs` gained the command step), `theme_ctl.rs` (P2-M6: the theme choice, its file, the activity bar menu, System following the OS), `notifications.rs` (P2-M6: OS notifications through gpui, click → session, dismiss on focus, the dock badge; recorded in the sandbox), `probe/theme.rs` (`AGENT_STUDIO_PROBE=theme`), `links.rs` (P2-M7: the capture store and capturing from the open thread, the links button / dialog / target menu, the pill and card badges, the Ticket Patterns dialog, git info and the worktree chip; nothing opened in the sandbox), `probe/links.rs` (`AGENT_STUDIO_PROBE=links`), `login.rs` (P2-M5, D19: the sign-in dialog — the login in a hidden PTY, "Open sign-in page", code field, status line, Start again / Done, raw output under "Details"), `signed_out.rs` (D19: the "<account> is signed out — Sign in" card of a chat whose login expired, Retry / Restart session), `usage.rs` (P2-M5: the status bar, usage item and popover, polling, threshold toasts, opening the sign-in dialog), `hosts.rs` (P3-M1: the Connect dialog, ssh's questions as dialogs, saved hosts and their Electron import), `hosts_ws.rs` (P3-M2: the connect = SSH + the engine on the host, Reconnect, the host dialogs' modal layer), `remote_hosts.rs` (P3-M2: the multi-host Hub — one engine connection per SSH host, the union session list, `client_for` routing, the reconnect keepers, reconnect on launch, the Remote Hosts dialog, the status bar item, the per-host banner), `probe/remote.rs` (`AGENT_STUDIO_PROBE=remote`), `startup_error.rs` (the full-window refusal / not-installed / startup-error screen), `probe.rs` (`AGENT_STUDIO_PROBE=composer`, screenshot feature), `bench.rs` (`--bench`). |
| `crates/bakeoff` | Only for the M1 bake-off: the same thread with gpui-component's `TextView` (see `docs/m1-bakeoff.md`). |

## Run

Needs Rust (tested with 1.100), Node ≥ 18 on PATH, and a built engine:
`npm ci --ignore-scripts && npm --prefix engine ci --ignore-scripts && npm --prefix engine run build`
(the engine build uses the root's esbuild).

```bash
cargo run -p agent-studio-gpui -- --sandbox --demo   # SAFE: throwaway daemon + fake Claude under /tmp, seeded
cargo run -p agent-studio-gpui -- --sandbox          # same, empty
cargo run --release -p agent-studio-gpui -- --bench  # no engine: 5 000-item thread + streaming bench, then quits
cargo run -p agent-studio-gpui                       # your real sessions, through the installed app's engine (guarded)
```

Without `--sandbox` the app uses the **installed Agent Studio app's engine**,
never `<repo>/engine`, and refuses to connect if that would retire a running
daemon of another build — see "Trying the Rust app" below. To try a repo engine
build on purpose: `AGENT_STUDIO_ENGINE_DIR=<repo>/engine` (then the guard
refuses while the installed app's daemon runs, unless `--allow-engine-restart`).
`--sandbox` also goes through the guard (`AGENT_STUDIO_SANDBOX_OTHER_BUILD=1`
with the `screenshot` feature starts another build's daemon in the sandbox first,
to see the refusal screen).

In the thread: drag to select (also across messages and past the edge of the
view, which scrolls), double-click selects a word, triple-click a block,
Shift-click extends; Cmd/Ctrl+C copies, Cmd/Ctrl+A selects the whole thread,
Esc clears. A finished selection shows a **Copy / @ Mention** popover
(CHAT-021; Mention quotes it into the composer). Code blocks have a Copy button.

In the composer: Enter sends, Shift+Enter is a newline, Esc stops a running
turn, Up/Down on the first/last line walk the prompts sent in this thread,
Cmd/Ctrl+Z / Shift+Z undo/redo, Alt (Ctrl on Linux) + arrows/Backspace work by
word. "/" lists commands (built-ins `/new`, `/clear`, `/resume` plus the
agent's; recently used first), "@" lists the session's skills; ↑/↓, Enter,
Tab, Esc as in the Electron app. `/resume ` opens the conversation picker.
Pasting an image attaches it. Drafts are kept per session until restart. Web links open
in the system browser; file links log `[open-file] <rel>` until the editor
exists (Phase 4). The thread follows the end while streaming; scrolling up stops
that and shows a ↓ button (CHAT-019).

Screenshot (renders the window offscreen through gpui's `render_to_image`; no
screen-recording permission needed):

```bash
cargo build -p agent-studio-gpui --features screenshot
AGENT_STUDIO_SCREENSHOT_SELECT=1 AGENT_STUDIO_SCREENSHOT=docs/m2-popover.png AGENT_STUDIO_SCREENSHOT_DELAY_MS=15000 \
  ./target/debug/agent-studio-gpui --sandbox --demo
AGENT_STUDIO_SCREENSHOT_COMPOSER=1 AGENT_STUDIO_SCREENSHOT=docs/m2-composer.png AGENT_STUDIO_SCREENSHOT_DELAY_MS=15000 \
  ./target/debug/agent-studio-gpui --sandbox --demo
# M3: AGENT_STUDIO_SESSION=<name> opens that demo session; _EXPAND=1 expands every tool card.
AGENT_STUDIO_SESSION="M3 code & tables" AGENT_STUDIO_SCREENSHOT=docs/m3-code-table.png AGENT_STUDIO_SCREENSHOT_DELAY_MS=14000 \
  ./target/debug/agent-studio-gpui --sandbox --demo
AGENT_STUDIO_SESSION="M3 tool cards" AGENT_STUDIO_SCREENSHOT_EXPAND=1 AGENT_STUDIO_SCREENSHOT=docs/m3-tool-cards.png \
  AGENT_STUDIO_SCREENSHOT_DELAY_MS=14000 ./target/debug/agent-studio-gpui --sandbox --demo
AGENT_STUDIO_SESSION="M3 tool cards" AGENT_STUDIO_SCREENSHOT=docs/m3-plan-todo.png AGENT_STUDIO_SCREENSHOT_DELAY_MS=14000 \
  ./target/debug/agent-studio-gpui --sandbox --demo
AGENT_STUDIO_SESSION="M3 plan approval" AGENT_STUDIO_SCREENSHOT=docs/m3-plan-approval.png AGENT_STUDIO_SCREENSHOT_DELAY_MS=14000 \
  ./target/debug/agent-studio-gpui --sandbox --demo
AGENT_STUDIO_SESSION="M3 question form" AGENT_STUDIO_SCREENSHOT=docs/m3-form.png AGENT_STUDIO_SCREENSHOT_DELAY_MS=14000 \
  ./target/debug/agent-studio-gpui --sandbox --demo
```

Window probes (same build; exit code 1 on failure): the composer probe sends
keystrokes through the real key dispatch (47 checks); the cards probe answers
forms (submit, skip, a typed-then-cleared field) and a plan permission, expands
tool cards and checks what's selectable, thinking timing and the highlight
cache (32 checks); the media probe checks image loading, the placeholder texts
and the lightbox keys (15 checks). All run against the sandbox engine:

```bash
AGENT_STUDIO_PROBE=composer ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe
AGENT_STUDIO_PROBE=cards ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe
AGENT_STUDIO_PROBE=media ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe
AGENT_STUDIO_PROBE=m5 ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe   # M5: 55 checks, incl. killing the daemon
AGENT_STUDIO_PROBE=stress ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe
AGENT_STUDIO_PROBE=roster ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe   # P2-M1: 43 checks
AGENT_STUDIO_PROBE=agents ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe   # P2-M2: 68 checks
AGENT_STUDIO_PROBE=tasks ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe    # P2-M3: 28 checks (AGENT_STUDIO_PROBE_SHOTS=<dir> saves screenshots)
AGENT_STUDIO_PROBE=board ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe    # P2-M4: 75 checks (AGENT_STUDIO_PROBE_SHOTS=<dir> saves screenshots)
AGENT_STUDIO_PROBE=accounts ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe # P2-M5/D19: 76 checks, the GUI sign-in and an expired login against the sandbox's fake `claude` (AGENT_STUDIO_PROBE_SHOTS=<dir> saves screenshots)
AGENT_STUDIO_PROBE=theme ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe    # P2-M6: 40 checks, theme + notifications (recorded, never sent) + badge + prune gate (AGENT_STUDIO_PROBE_SHOTS=<dir>: every view in both themes)
AGENT_STUDIO_PROBE=links ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe    # P2-M7: 44 checks, a sandbox git repo + worktree, links, ticket patterns, badges (AGENT_STUDIO_PROBE_SHOTS=<dir> saves screenshots)
AGENT_STUDIO_PROBE=transfer ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe # P2-M8: 53 checks, agent export / import / copy into the sandbox (the native file dialogs are bypassed) (AGENT_STUDIO_PROBE_SHOTS=<dir> saves screenshots)
AGENT_STUDIO_PROBE=hosts ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe    # P3-M1 (P3-M2 updated): 50 checks against two throw-away local sshds (needs /usr/sbin/sshd; skipped without) (AGENT_STUDIO_PROBE_SHOTS=<dir> saves screenshots)
AGENT_STUDIO_PROBE=remote ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe   # P3-M2: 47 checks, the sandbox's engine installed behind two throw-away sshds into temp remote homes: Remote Hosts, provisioning status, a remote session in the roster, reconnect, Disconnect / Edit / Forget, reconnect on launch
AGENT_STUDIO_PROBE=load AGENT_STUDIO_DEMO=resume ./target/release/agent-studio-gpui --sandbox 2>&1 | grep probe   # no --demo; see "Session load"
```

**Probes need the `screenshot` feature**: build with
`cargo build --features screenshot` first. A plain `cargo build` binary
ignores `AGENT_STUDIO_PROBE` and just opens the window.

### Testing workflow

`scripts/probes.sh` builds the probe binary and runs the probes, one summary
line each (logs in `target/probes/`):

```bash
scripts/probes.sh board links      # only these
scripts/probes.sh all              # the 15 window probes
scripts/probes.sh all load         # plus the release load probe
scripts/probes.sh --no-build theme # reuse the last build
```

A failing probe is rerun once: `FLAKY` if it passes the second time (its first
failures are printed), `FAIL` if not. The exit code is 1 when any probe failed.

- While working, run only the probes for the area you changed.
- Run the full set (`all load`) **once** before reporting.
- After that, rerun only the probes that failed.

**Probe windows stay out of the way** (PLAN D24, `crates/app/src/quiet.rs`):
in a probe build with `AGENT_STUDIO_PROBE` set, the window opens without
activating the app or taking the keyboard (`focus: false`, no
`cx.activate`) and is sent behind every other window (`host::quiet`, macOS
`orderBack`). A notification click (the theme probe) counts the activation
request but doesn't perform it. Nothing the probes check needed the OS focus:

- keys and clicks go straight into the window (`dispatch_keystroke` /
  `dispatch_event`), and screenshots render off-screen (`render_to_image`);
- focus-dependent behaviour ("seen = on screen + focused", D12's animation
  pause, NOTIF-004's dismiss on focus) reads the window's focus through
  `quiet::window_active`, which reports a probe window as focused (simulated
  focus); the checks of the unfocused side set it as before with
  `roster.probe_focus` / `roster_on_focus(false)`.

Each probe logs `[probe] INFO window opened in the background (1 sent behind,
app active: false)` and `[probe] INFO app active at the end: false`. On macOS
the script also polls the frontmost app (`lsappinfo front`) once a second and
fails a probe whose app ever came to the front (`TOOK FOCUS`). The normal app
(no `screenshot` feature, or no `AGENT_STUDIO_PROBE`) opens in front and
focused as before. On Linux `focus: false` is only a hint to the window
manager.

Every probe runs against the **real-shape demo seed** as well as the small
demo: 24 extra sessions with long non-ASCII names and one big session
("Real-shape thread – tiếng Việt ⌘", ~1,000 rows from the fake adapter's
`demo-big 200` turn: long read and command outputs, diffs, images, code,
tables, ⌘ / – / tiếng Việt / 日本語 / emoji). Turn it on for a manual run with
`AGENT_STUDIO_DEMO=real`. The **stress probe** drives that thread the way a
person does, through real window events: mouse-wheel up and down (also while
`demo-live 80` streams), the ↓ button, drag-selecting past the bottom edge,
resizing, switching sessions quickly, and the lightbox. A GPUI re-entrancy
panic ("RefCell already mutably borrowed") aborts the process, so a pass means
none happened.

**Rule for the thread list:** never call a `ListState` method (or update
`ThreadView` in a way that does) from inside a callback the list runs itself:
the scroll handler (`set_scroll_handler`) and `render_item` both run while
GPUI holds the list's `RefCell` mutably. Defer the work with `cx.defer`, or
keep the `ListState` calls in `render` / event handlers / async tasks.

M4 screenshots: `AGENT_STUDIO_SESSION="M4 images"` with
`AGENT_STUDIO_SCREENSHOT_SCROLL=<px up from the end>` or
`AGENT_STUDIO_SCREENSHOT_LIGHTBOX=<gallery index>` (commands in
`docs/m4-acceptance.md`).

The `--demo` seed also has a **team** (P2-M1): agent "Mia" whose front chat
waits for a permission, with a running and a finished task; agent "Bo Builder"
with no front chat; a plain running session. Screenshots of it:
`AGENT_STUDIO_SCREENSHOT_P2=team|hidden` (window focused, Mia's chat open;
`hidden` hides the roster), `AGENT_STUDIO_SCREENSHOT_WIDTH=<px>`. P2-M2: the
demo also writes `<sandbox>/electron-userdata/electron-export.json` (Mia's
Electron face, "Scout" on the plain session; `AGENT_STUDIO_ELECTRON_DATA`
overrides the folder) and imports it;
`AGENT_STUDIO_SCREENSHOT_P2M2=new-agent|settings|delete|characters|char-menu|gear|about`.

The demo's fake adapter answers a few special prompts (see the header of
`tests/engine/fake-adapter.mjs`): `demo-tools` (thinking, tool calls with
output, a diff and a failure, plan updates), `demo-plan` (a plan-approval
permission), `form` (a question form), `demo-images` (images of every source
and one per placeholder reason; writes `docs/shot.png` and
`docs/diagram.svg` into the session folder), `permission`, `slow`, `error`,
`usage`.

`AGENT_STUDIO_DEBUG=1` logs every engine message the UI receives and every
thread delta (`[thread] delta 7..8 +1 → 8 rows (1 markdown re-parsed) in 41µs`),
which shows that streaming only rebuilds the tail row.

The sandbox (daemon + `/tmp/ase-rs-*`) is removed when the app quits normally
(Cmd-Q / closing the window). Killing the process with a signal skips that:
stop the daemon (`kill $(cat /tmp/ase-rs-*/h/.agent-studio/daemon.pid)`) and
delete the folder by hand.

## Measurements (MacBook, Apple Silicon)

| | |
|---|---|
| cold debug build (gpui + deps) | ~53 s |
| cold release build | ~90 s (+ gpui-component for `bakeoff`) |
| release binary | 37.35 MB (P2-M8: +0.62 MB, agent export / import / copy dialogs, no new crate; P2-M7: 36.73 MB, +0.44 MB, session links, ticket patterns, git info, no new crate; P2-M6: 36.29 MB, +0.28 MB, theme port + embedded VS Code registry, notifications, badge, GUI sign-in, no new crate; P2-M5: 36.01 MB, +0.61 MB, portable-pty + sign-in terminal + status bar; P2-M4: 35.40 MB, +0.64 MB, no new crate; P2-M3: 34.76 MB, +0.28 MB, no new crate; P2-M2: 34.48 MB, +1.24 MB, rusty-leveldb + dialogs; P2-M1: 33.24 MB, +2.3 MB, the 54 animal faces + roster; M5: 30.94 MB, +0.95 MB, no new crate; M1: 13.2 MB; M2: 27.5 MB with gpui-component; M3: 28.7 MB, +1.2 MB syntect, syntaxes, icons; M4: +1.27 MB image decoding/scaling, host, media) |
| code highlighting (release) | ~57 µs/line warm; streaming chunk resume p50 0.20 ms, p95 0.30 ms; common grammars warmed up off-thread at start (~120 ms) |
| idle RSS, release, 3 sessions, one thread open (spike) | ~41 MB, 0 % CPU |
| idle RSS, release, `--sandbox --demo` (9 sessions, markdown thread open; M5) | ~88.5 MB, 0 % CPU |
| connect (connect-info + handshake, daemon already up) | ~230 ms |

**Long-thread bench** (`--bench`, release, 900×800 window; numbers from
2026-12-26):

| | |
|---|---|
| build a 5 000-item thread (model apply) | 5.0 ms in the app (2.2 ms in the window-less `bench_model` test) |
| rows + markdown for all 5 000 items | 3.9 ms |
| streaming 274 chunks (≈ 3.9 KB reply) into the last item, per chunk: apply + `reparse_tail` + row rebuild + list splice | p50 0.20 ms, p95 0.37 ms, max 0.51 ms |
| frame CPU while streaming (`window.draw`: render + layout + paint) | p50 1.73 ms, p95 2.95 ms, max 6.16 ms — 60 fps needs < 16.7 ms |
| window-less: apply + `reparse_tail` per chunk | p50 0.02 ms |

For comparison the installed Electron app was at ~1.45 GB RSS over 12
processes at the time — not like for like (it had many real sessions, panels
and webviews open), but the order of magnitude is the point.

## Session load

Every session open logs two lines (stderr; the app log when launched from the
`.app`) — paste them into a report:

```text
[load] 6HGkZyNx replay · 4,605 events 20.1 MB → 2,555 rows · snapshot 79 ms (engine 79 ms, transfer 0.0 ms, 207 B, decode 0.0 ms) · replay +254 ms…+711 ms · ui behind ≤ 5.5 ms · app 65 ms (model 9, rows 55: markdown 11 cards 11 rest 33, other 1)
[load] 6HGkZyNx first paint +268 ms · settled +725 ms · highlight 22 blocks 15 ms · 2 images · files 0.5 ms
```

- `replay` / `snapshot`: how the history came. A session the engine has in
  memory comes in the `snapshot` reply. A **suspended** one (after a daemon
  restart, or 2 h idle and detached) is resumed by the `snapshot` call: the
  reply is empty (`loading`) and the adapter replays the whole conversation as
  live events — this is the slow first open. Events, bytes received on the
  socket during the open, rows.
- `snapshot …`: request → reply: `engine` until its first bytes (on a
  suspended session that includes starting the adapter), `transfer` until the
  last, its size, wire + JSON `decode` (off the UI thread).
- `replay +a…+b`: when the first and last replayed events reached the socket,
  from the click — **engine and adapter time**, the same for the Electron app.
- `ui behind`: the most an event waited between the socket and the UI thread.
- `app`: UI-thread time for the open — thread model, rows (markdown + file
  links, tool cards, the rest), other.
- `first paint` / `settled`: first frame with rows; first frame after the load
  with no visible code block or image still pending. `files`: linking paths
  once the project index arrives (`[load] file links (index after the load)`
  if it comes later).

Repro and regression check (sandbox only): `AGENT_STUDIO_DEMO=resume` seeds a
long session before the app connects (`demo-big`, `AGENT_STUDIO_DEMO_ROUNDS`
rounds, default 500 ≈ 4,600 events / 20 MB / 2,555 rows, a 130 KB output every
25th round, a project with ~3,000 files) and stops the daemon, so opening it
takes the resume + replay path. `AGENT_STUDIO_PROBE=load` opens it, checks the
items equal a fresh build from the engine's history, select-all, following the
end, a re-open from the snapshot and streaming afterwards, and in a **release**
build judges the app's share against budgets (debug prints them as INFO):

```bash
cargo build --release --features screenshot
AGENT_STUDIO_PROBE=load AGENT_STUDIO_DEMO=resume ./target/release/agent-studio-gpui --sandbox 2>&1 | grep -E "probe|\[load\]"
```

Release, Apple Silicon, 500 rounds (2026-12-28):

| | before | after | budget |
|---|---|---|---|
| replay: app UI time | 1.10 s | 62–66 ms | 250 ms |
| replay: UI behind the socket | 1.01 s | 6–23 ms | 250 ms |
| replay: last event → settled | ~1.0 s | 14–57 ms | 300 ms |
| snapshot re-open: app UI time | 28 ms | 27–30 ms | 150 ms |
| snapshot re-open: reply → settled | (path unchanged) | 55–68 ms | 300 ms |
| engine: replay window (not judged) | 0.45–0.6 s | same | — |

2,000 rounds (18,405 events, 10,205 rows): app 7.44 s → 0.15–0.36 s, settled
+9.3 s → +2.3–2.6 s (the engine's replay ends at ~+2.2 s). The fixes: the UI
loop drains the channel and applies a run of events as one batch (one composed
delta, one row rebuild, one frame — it was one update per event); the
working-row check looks at the tail rows only (it walked every row per update);
the file-link basename index is built once per project index on the worker
(it was rebuilt over up to 20,000 files on every update, also while
streaming); on-disk path checks are cached per index.

The wall-clock checks (`behind`, `tail`) are not judged when the main thread
went unscheduled for seconds while the app's own UI time stayed in budget:
macOS occasionally leaves the (background) probe window's main thread
unscheduled for ~5–10 s, with or without these changes; the probe prints an
INFO line then. The app UI time is the budget that guards the code.

## Tests

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
cargo test --release -p agent-studio-gpui -- --ignored --nocapture bench_model   # model bench, prints timings
```

- `core/tests/fixtures.rs` — `docs/rewrite/fixtures/build-thread.json` through
  `build_thread` **and** event by event through `ThreadModel::apply` (equal
  after every prefix; a mirror list maintained only through the returned
  deltas equals the model), streaming/tool/permission deltas, and
  `file-refs.json` (normalizePosix, pathTokens, isFileShaped, makeMatcher with
  probes).
- `core` unit tests — GFM sample (heading, inline styles, nested/ordered/task
  lists, table with alignment, code fence, quote, rule, autolinks, raw HTML as
  text), `reparse_tail` equals a full `parse` for **every prefix** of 20
  streamed samples, file links (prose, inline code, `:line`, whole-block
  paths), `Delta::then` composition, selection text across rows/fragments.
- `core/tests/media.rs` — every case of `chat-media.json` (53: image sources,
  placeholder texts and captions, lightbox paging, fences, tool images, text
  keys); `core` unit tests for markdown image blocks, `data:` decoding, agent
  roots; `host` unit tests (confinement, 404 texts); `app` unit tests for
  decoding (PNG, SVG, a 5 000 px image scaled to 4 096) and eviction order.
- `core/tests/cards.rs` — `tool-cards.json` (57 cases: tool meta/titles,
  LCS diff and stat, tool output, thinking label, working row, plan,
  permission and form logic) and the `htmlDocument` cases of
  `chat-media.json`; `core` unit tests for highlighting (tokens, aliases,
  streaming resume = full for every prefix, limits) and footnotes;
  `cargo test --release -p studio_core -- --ignored --nocapture bench_highlight`
  prints highlight timings.
- `core/tests/composer.rs` — `composer.json` (drafts, recent commands, `/`
  and `@` suggestions, history walk, Mention quote, submit, key actions) and
  `resume-command.json`.
- `engine_client/tests/fixtures.rs` — `wire-values.json` and `build-thread.json`
  (unchanged).
- `engine_client/tests/engine_contract.rs` — a real daemon per test under
  `/tmp/ase-rs-*` (see the file header); M2 adds
  `composer_calls_commands_conversations_skills`.
- `core/tests/roster.rs` (P2-M1) — `needs-you.json`, `roster-groups.json`,
  `recent-sessions.json`, `display-title.json`, `roster.json`,
  `characters.json`; `engine_client/tests/agents_contract.rs` — `createAgent`,
  `listAgents`, `openAgent`, task sessions; P2-M2: `agents.json`, `electron-export.json` (`core/tests/agents.rs`), `characters.json` storeOps, `host/tests/electron_data.rs` (a throwaway Electron profile's LevelDB, snappy tables, source untouched), contract `agent_dialog_calls`.
- `core/tests/links.rs` (P2-M7) — `session-links.json` (link extraction, ticket patterns, captures, the capture store, the links dialog, pill badges, the worktree chip) and `git-parse.json`'s `parseWorktreeInfo`; `core/tests/board.rs` / `agents.rs` follow D21 (no tags).
- `engine_client/tests/guard_contract.rs` — the engine guard against two
  sandbox engine builds with different ENGINE_IDs on one state dir (the second
  a copy with its BUILD_ID patched, under `/tmp` only): another build's daemon
  is never retired at startup or on reconnect (refused at once, not retried);
  the same build just connects; `allow_restart` replaces it. Unit tests:
  `studio_core::engine_guard` (command-line parsing, state dirs, verdicts,
  texts) and `engine_client::guard` (engine choice and overrides).
- The window-level composer probe above (not part of `cargo test`: it needs a
  window).
- `engine_client` unit test — the attach state's deltas keep a mirror list equal
  to a full rebuild (incl. dedupe and cancel-on-stop).
- `app` — the bench's synthetic thread size; `bench_model` (ignored).

## Pinned versions

`gpui = "=0.3.0"`, `gpui_platform = "=0.3.0"` (crates.io) with the
`font-kit` feature — **without it macOS renders no text at all** (only a
log warning). `gpui-component = "=1.1.0"` (pins `gpui = "=0.3.0"`; the app
uses its `Textarea` for the composer and its `Root` as the window root; the
`bakeoff` crate uses its `TextView`). Other crates: `serde`, `serde_json`
(`preserve_order`, so JSON objects go out with JS key order), `anyhow`,
`futures` (channel from the reader thread to the UI), `pulldown-cmark` 0.13
(now in `core`), `syntect` 5.3 (MIT; `default-features = false`,
`default-syntaxes` + `regex-fancy` — pure Rust, no themes; M3), `image` 0.25
(M4; the version and formats gpui already links), `rusty-leveldb` 4.0 (P2-M2, MIT, in `host`: the Electron LevelDB fallback; pulls snap (BSD-3), crc32c, integer-encoding, rand 0.8, fs2, errno — MIT/Apache), `portable-pty` 0.9 (P2-M5, MIT, in `host`: the sign-in terminal, PLAN D11; pulls filedescriptor, nix (MIT), serial2 (BSD-2-Clause OR Apache-2.0), shell-words, downcast-rs — MIT/Apache). Icons: 32
Lucide SVGs (ISC, `crates/ui/assets/icons/LICENSE`) copied from the
gpui-kit-assets crate gpui-component already depends on.

## Known gaps

- One host (local); no SSH hosts, task cards, accounts sign-in, editors, terminal,
  HTML preview. See `docs/phase1-summary.md` for every Phase 1 gap.
- Composer: IME composition goes through gpui-component's input handler and
  our keys step aside while composing, but no real IME was tested; the "follow up" flag (COMP-008) waits for
  Phase 2; recent commands aren't imported from the Electron app.
- Images: SSH projects wait for Phase 3 (the `MediaProvider` trait is
  ready); lightbox "Open file" only logs until editor tabs (Phase 4); https
  images need the system `curl`; files over 25 MB and pixels beyond 4096 px are
  not shown (placeholder / scaled down); images in table cells and headings
  stay a linked "🖼 alt" text.
- Highlighting: TypeScript/TSX use the JavaScript grammar; TOML, Dockerfile
  and Mermaid stay plain. Blocks over 200 lines (without a streaming resume
  point) are highlighted on a worker thread and show plain for a frame.
- PERM-003 "Open in tab" waits for editor tabs (Phase 4): the plan card has a
  Copy button instead. ```html fences show their source with "Open in
  browser" until the in-app preview (Phase 5).
- Copy is plain text only (GPUI's clipboard has no rich-text flavour yet);
  table cells are tab-separated.
- File links are found against a walk of the session folder (local only, capped
  at 20 000 files, skips `.git`, `node_modules`, `target`, `dist`, `build`,
  `.next`) plus an on-disk check for file-shaped paths; clicking one only logs
  until the editor exists (Phase 4).
- A permission answered elsewhere only updates here on re-attach (the engine
  has no live "resolved" event).
