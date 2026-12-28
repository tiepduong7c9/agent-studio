# Tests

`npm test` = `npm run test:unit` + `npm run test:engine`. Node ≥ 22.18 (built-in
TypeScript type stripping), `node:test`, no extra dependencies. Run
`npm ci --ignore-scripts` at the root and in `engine/` first.

| Command | Runs |
|---|---|
| `npm run test:unit` | `tests/unit/*.test.mjs` (logic fixtures, docs consistency), `tests/engine/wire.test.mjs`, the existing `scripts/check-*.mjs` |
| `npm run test:engine` | builds `engine/dist`, the existing `engine/scripts/check-*.mjs` (except `check-agent-session-options.mjs`, which needs a throwaway `HOME`), and `tests/engine/*.contract.test.mjs` |
| `npm run fixtures` | regenerates `docs/rewrite/fixtures/*.json` from `tests/unit/inputs.mjs` (only after a deliberate behaviour change; review the diff) |

## Layout

- `engine/wire.mjs` — a from-scratch client for the engine's wire protocol
  (framing, value encoding, IPC). Reference for the Rust client; see
  `docs/rewrite/ENGINE-PROTOCOL.md` §2.
- `engine/harness.mjs` — runs a real daemon in a sandbox under `/tmp/ase-*`:
  a copy of `engine/dist` with `@agentclientprotocol/claude-agent-acp` replaced
  by `engine/fake-adapter.mjs`, `HOME` and `CLAUDE_CONFIG_DIR` inside the
  sandbox, a minimal `PATH` and no API keys. No network, no real Claude login,
  and the user's own daemon and `~/.agent-studio` are never touched.
- `engine/fake-adapter.mjs` — an ACP agent scripted by prompt text
  (`permission`, `slow`, `title: X`, `usage`, `error`, app-rs demo turns such
  as `demo-tools`, `demo-images`, `stream N`, `demo-big N` / `demo-live N`
  — see the file header — else echo), writing
  Claude-style transcripts so conversation listing/resume work.
- `engine/*.contract.test.mjs` — the engine contract, end to end over the socket.
- `unit/inputs.mjs` → `docs/rewrite/fixtures/*.json` ← `unit/logic.test.mjs`:
  table-driven tests of the app's pure logic. The JSON fixtures are the shared,
  language-neutral cases; `unit/subjects.mjs` documents how each JSON case maps
  to a function call (the Rust port adapts the same way).
- `register.mjs` / `ts-resolve.mjs` — lets Node load the app's `.ts` modules
  that import siblings without an extension.

## Porting to Rust

1. Implement the wire client; pass `fixtures/wire-values.json`.
2. Port the contract tests against the same harness idea (sandbox HOME, fake
   adapter — it can stay a Node script, since the engine stays Node).
3. For each `fixtures/<x>.json`, write one table test that feeds `args` to the
   Rust function and compares with `expected` (absent fields = `undefined`;
   pin the clock to `now` where given).
