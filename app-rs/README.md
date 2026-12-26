# app-rs — Agent Studio in Rust + GPUI

The Rust + [GPUI](https://gpui.rs) rewrite of the Agent Studio desktop app
(plan: `docs/rewrite/PLAN.md`). It connects to the local engine daemon, lists
sessions, attaches to one and streams its chat, sends prompts, stops, and
answers permission requests. The Node `engine/` is unchanged; this app is just
another client of it (`docs/rewrite/ENGINE-PROTOCOL.md`).

Status: **Milestone 2** (PLAN.md §3 Phase 1) — multi-line composer on
gpui-component's `Textarea` (drafts, history, `/` and `@skill` suggestions,
`/new`, `/resume` picker, pasted images, context meter) and Mention in the
selection popover; results in `docs/m2-acceptance.md`. Milestone 1: crate
split, incremental thread model, markdown block model, selectable markdown
thread with copy (`docs/m1-acceptance.md`).

![M2 composer: a Mention quote, two typed lines, "@" with the engine's skills, a pasted image](docs/m2-composer.png)

![M1 thread: table, task list, nested list, code block with Copy, file and web links, error and interrupted rows; text selected across two messages with the Copy popover](docs/m1-thread.png)

## Layout

| crate | what |
|---|---|
| `crates/core` (`studio_core`) | Pure app logic, **no GPUI, no IO** (serde + pulldown-cmark only). `thread.rs`: thread items and the incremental `ThreadModel` (`apply(event) -> Delta`; `build_thread` = fold of `apply`; port of `buildThread.ts`). `markdown.rs`: markdown → block model (GFM tables, task lists, strikethrough, bare-URL autolinks, raw HTML as text), `reparse_tail` for streaming, file links. `file_refs.rs`: port of `file-refs.ts` (CHAT-011/012). `selection.rs`: selection in model coordinates (row, fragment, offset) and copy text. `composer.rs`: drafts, recent commands, `/` and `@skill` suggestions, prompt history, Mention quote, what Enter sends, which key does what (port of `drafts-store.ts`, `command-history.ts` and `AcpThread.tsx`'s inline logic). `resume.rs`: port of `resume-command.ts`. |
| `crates/engine_client` | Engine client, **no GPUI**: wire codec (`wire.rs`), blocking IPC client over the Unix socket with a reader thread (`client.rs`), typed `sessionManager` calls (`api.rs`), `connect-info` / daemon start (`engine.rs`), attach/seq-dedupe state that keeps the `ThreadModel` and returns deltas (`attach.rs`), and a throwaway fake-adapter daemon (`sandbox.rs`). Re-exports `studio_core::thread` as `engine_client::thread`. |
| `crates/ui` | Reusable GPUI widgets, never talks to the engine: `selectable_text.rs` (a `StyledText` wrapper that paints the selection, link cursors, and registers its layout for hit-testing), `markdown_view.rs` (blocks → elements: headings, lists, task lists, tables, quotes, rules, code blocks with Copy), `theme.rs`, `probe.rs` (scripted selection/copy checks + frame timing used by the bench and the bake-off). |
| `crates/app` | The GPUI app: `workspace.rs` (sessions list, header, engine events → deltas, composer events → engine calls), `thread_view.rs` (the chat thread: virtual list spliced by deltas, rows, selection, copy, Copy/Mention popover, auto-scroll), `composer.rs` (gpui-component `Textarea` + capture-phase key handling, suggestion popups, `/resume` picker, attachments, toolbar), `probe.rs` (`AGENT_STUDIO_PROBE=composer`, screenshot feature), `bench.rs` (`--bench`). |
| `crates/bakeoff` | Only for the M1 bake-off: the same thread with gpui-component's `TextView` (see `docs/m1-bakeoff.md`). |

## Run

Needs Rust (tested with 1.100), Node ≥ 18 on PATH, and a built engine:
`npm ci --ignore-scripts && npm --prefix engine ci --ignore-scripts && npm --prefix engine run build`
(the engine build uses the root's esbuild).

```bash
cargo run -p agent-studio-gpui -- --sandbox --demo   # SAFE: throwaway daemon + fake Claude under /tmp, seeded
cargo run -p agent-studio-gpui -- --sandbox          # same, empty
cargo run --release -p agent-studio-gpui -- --bench  # no engine: 5 000-item thread + streaming bench, then quits
cargo run -p agent-studio-gpui                       # the REAL local engine (see warning)
```

**Warning for the real mode:** it runs `<repo>/engine/dist/cli.js connect-info`
with your real `HOME`. If that engine build's ENGINE_ID differs from the daemon
your installed Agent Studio runs, `ensureDaemon` **retires that daemon** (same
state dir, other build) — exactly what a new Electron build does. Sessions
survive as suspended, but don't do it casually. `AGENT_STUDIO_ENGINE_DIR` points
it at another engine build (e.g. the installed app's `Resources/engine`) and
`AGENT_STUDIO_NODE` picks the node binary.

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
AGENT_STUDIO_SCREENSHOT_SELECT=1 AGENT_STUDIO_SCREENSHOT=docs/m2-popover.png AGENT_STUDIO_SCREENSHOT_DELAY_MS=9000 \
  ./target/debug/agent-studio-gpui --sandbox --demo
AGENT_STUDIO_SCREENSHOT_COMPOSER=1 AGENT_STUDIO_SCREENSHOT=docs/m2-composer.png AGENT_STUDIO_SCREENSHOT_DELAY_MS=9000 \
  ./target/debug/agent-studio-gpui --sandbox --demo
```

Composer probe (same build; keystrokes through the real key dispatch, 46
checks against the sandbox engine, exit code 1 on failure):

```bash
AGENT_STUDIO_PROBE=composer ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe
```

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
| release binary | 27.5 MB (M1: 13.2 MB; gpui-component added in M2) |
| idle RSS, release, 3 sessions, one thread open (spike) | ~41 MB, 0 % CPU |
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
- `core/tests/composer.rs` — `composer.json` (drafts, recent commands, `/`
  and `@` suggestions, history walk, Mention quote, submit, key actions) and
  `resume-command.json`.
- `engine_client/tests/fixtures.rs` — `wire-values.json` and `build-thread.json`
  (unchanged).
- `engine_client/tests/engine_contract.rs` — a real daemon per test under
  `/tmp/ase-rs-*` (see the file header); M2 adds
  `composer_calls_commands_conversations_skills`.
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
(now in `core`).

## Known gaps

- No reconnect after the daemon drops (shows a banner); no SSH hosts, agents,
  tasks, settings, editors, terminal, HTML preview, forms (elicitations render
  as a one-line note).
- Composer: IME composition goes through gpui-component's input handler and
  our keys step aside while composing, but no real IME was tested; no model /
  mode / effort pickers yet (M5); the "follow up" flag (COMP-008) waits for
  Phase 2; recent commands aren't imported from the Electron app.
- Images: pasted images show as thumbnails in the composer; in the thread,
  user-message images show as "🖼 n image(s) attached", markdown images as a
  linked alt text; thumbnails and the lightbox come in M4.
- No syntax highlighting in code blocks (M3, tree-sitter).
- Copy is plain text only (GPUI's clipboard has no rich-text flavour yet);
  table cells are tab-separated.
- File links are found against a walk of the session folder (local only, capped
  at 20 000 files, skips `.git`, `node_modules`, `target`, `dist`, `build`,
  `.next`) plus an on-disk check for file-shaped paths; clicking one only logs
  until the editor exists (Phase 4).
- Link right-click menu (Open in System Browser / New Window / Copy Link,
  CHAT-010 step 2) is not done yet (context menus come in M5).
- A permission answered elsewhere only updates here on re-attach (the engine
  has no live "resolved" event).
