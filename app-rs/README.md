# app-rs — GPUI spike of the Agent Studio app

A short trial of Rust + [GPUI](https://gpui.rs) for the core loop: connect to
the local engine daemon, list sessions, attach to one and stream its chat,
send prompts, stop, and answer permission requests. The Node `engine/` is
unchanged; this app is just another client of it
(`docs/rewrite/ENGINE-PROTOCOL.md`).

![screenshot](docs/screenshot.png)

## Layout

| crate | what |
|---|---|
| `crates/engine_client` | Engine client, **no GPUI dependency**: wire codec (`wire.rs`), blocking IPC client over the Unix socket with a reader thread (`client.rs`), typed `sessionManager` calls (`api.rs`), `connect-info` / daemon start (`engine.rs`), events → thread items (`thread.rs`, port of `buildThread.ts`), attach/seq-dedupe state (`attach.rs`), and a throwaway fake-adapter daemon (`sandbox.rs`, port of `tests/engine/harness.mjs`). |
| `crates/app` | The GPUI app: `workspace.rs` (sessions list, thread, composer, permissions), `input.rs` (single-line text input adapted from gpui's `examples/input.rs`), `markdown.rs` (pulldown-cmark → `StyledText`). |

## Run

Needs Rust (tested with 1.100), Node ≥ 18 on PATH, and a built engine:
`(cd engine && npm ci --ignore-scripts && npm run build)`.

```bash
cargo run -p agent-studio-gpui -- --sandbox --demo   # SAFE: throwaway daemon + fake Claude under /tmp, seeded
cargo run -p agent-studio-gpui -- --sandbox          # same, empty
cargo run -p agent-studio-gpui                       # the REAL local engine (see warning)
```

**Warning for the real mode:** it runs `<repo>/engine/dist/cli.js connect-info`
with your real `HOME`. If that engine build's ENGINE_ID differs from the daemon
your installed Agent Studio runs, `ensureDaemon` **retires that daemon** (same
state dir, other build) — exactly what a new Electron build does. Sessions
survive as suspended, but don't do it casually. `AGENT_STUDIO_ENGINE_DIR` points
it at another engine build (e.g. the installed app's `Resources/engine`) and
`AGENT_STUDIO_NODE` picks the node binary.

Screenshot (renders the window offscreen through gpui's `render_to_image`; no
screen-recording permission needed):

```bash
cargo build -p agent-studio-gpui --features screenshot
AGENT_STUDIO_SCREENSHOT=docs/screenshot.png ./target/debug/agent-studio-gpui --sandbox --demo
```

`AGENT_STUDIO_DEBUG=1` logs every engine message the UI receives.

The sandbox (daemon + `/tmp/ase-rs-*`) is removed when the app quits normally
(Cmd-Q / closing the window). Killing the process with a signal skips that:
stop the daemon (`kill $(cat /tmp/ase-rs-*/h/.agent-studio/daemon.pid)`) and
delete the folder by hand.

## Measurements (MacBook, Apple Silicon, this spike)

| | |
|---|---|
| cold debug build (gpui + deps) | ~53 s |
| cold release build | ~88 s |
| incremental debug build | a few seconds |
| release binary | 12.5 MB (single executable, not stripped further) |
| idle RSS, release, 3 sessions, one thread open | ~41 MB, 0 % CPU |
| connect (connect-info + handshake, daemon already up) | ~230 ms |

For comparison the installed Electron app was at ~1.45 GB RSS over 12
processes at the time — not like for like (it had many real sessions, panels
and webviews open), but the order of magnitude is the point.

## Tests

```bash
cargo test --workspace
```

- `engine_client/tests/fixtures.rs` — `docs/rewrite/fixtures/wire-values.json`
  (every value encoding + the frame example, incremental frame reassembly) and
  `build-thread.json` (buildThread, recapOf, modelLabel).
- `engine_client/tests/engine_contract.rs` — a real daemon per test under
  `/tmp/ase-rs-*` (copied `engine/dist`, fake adapter, sandbox `HOME` and
  `CLAUDE_CONFIG_DIR`, minimal PATH, no API keys; never the user's daemon or
  `~/.agent-studio`): connect + handshake + ENGINE_ID, ping/echo of every value
  type, error replies, concurrent calls, list/create/kill + `onDidChangeSessions`,
  prompt streaming, attach + snapshot replay + seq dedupe (also with events that
  arrive before the snapshot), cancel, permission allow and deny, connection
  drop.
- `app` unit tests — markdown parsing.

## Pinned versions

`gpui = "=0.3.0"`, `gpui_platform = "=0.3.0"` (crates.io) with the
`font-kit` feature — **without it macOS renders no text at all** (only a
log warning). Other crates: `serde`, `serde_json` (`preserve_order`, so JSON
objects go out with JS key order), `anyhow`, `futures` (channel from the
reader thread to the UI), `pulldown-cmark`.

## Known gaps (spike)

- No reconnect after the daemon drops (shows a banner); no SSH hosts, agents,
  tasks, settings, editors, terminal, images, HTML preview, forms (elicitations
  render as a one-line note).
- Composer is single-line (no Shift+Enter newline, no undo, no word motion);
  IME composition is supported by the input handler but untested.
- Chat text is not selectable/copyable — GPUI's `StyledText` has no selection;
  Zed implements it itself in its markdown crate.
- Markdown: no tables, images, task lists, clickable links, syntax highlighting.
- The whole thread is rebuilt from events on every chunk (O(events)); the list
  view only re-measures the changed tail. Fine for the spike; a long thread
  would want an incremental builder.
- A permission answered elsewhere only updates here on re-attach (the engine
  has no live "resolved" event).
