# P2-M5 — ACCEPTANCE.md results (accounts, sign-in, usage, status bar)

Checked on 2026-12-28, macOS arm64, `--sandbox --demo` (fake Claude adapter,
throwaway daemon, the real-shape seed). Plan: [PLAN.md §3,
P2-M5](../../docs/rewrite/PLAN.md). **No engine change.** One new crate, as
approved in D11: **`portable-pty` 0.9.0** (MIT) for the sign-in terminal.

## The new crate and its licences

`portable-pty` 0.9.0 (MIT, wezterm's PTY layer) lives in `host` (side
effects, no GPUI). What it brings in, every target included (`cargo tree -p
portable-pty --target all`):

| crate | licence | |
|---|---|---|
| portable-pty 0.9.0 | MIT | |
| filedescriptor 0.8.3 | MIT | |
| nix 0.28.0 | MIT | Unix |
| serial2 0.2.41 | BSD-2-Clause OR Apache-2.0 | always linked (no feature to drop it) |
| shell-words 1.1.1 | MIT OR Apache-2.0 | |
| downcast-rs 1.2.1 | MIT OR Apache-2.0 | |
| libc, log, anyhow, thiserror 1/2, bitflags 1/2, cfg-if, lazy_static | MIT OR Apache-2.0 | (most already in the tree) |
| winapi, windows-sys, winreg 0.10 / 0.56, shared_library | MIT / MIT OR Apache-2.0 | Windows only |

No GPL, LGPL or other copyleft anywhere in it.

**The terminal is our own, minimal** (no `vte`, no `alacritty_terminal`):
`studio_core::terminal::Screen` is ~350 lines for what a login prompt needs —
UTF-8 split across reads, CR / LF / backspace / tab, cursor moves and the
erase sequences an Ink-style redraw uses, OSC 8 links, bracketed-paste mode,
500 lines of scrollback; colours and every other escape are dropped (D11:
"output as plain text + the code field"). Keys go to the shell as xterm
bytes (`key_bytes`). The full terminal (TERM-*, colours, full-screen apps) is
still Phase 4, where a real emulator (and that dependency question) belongs.

## Layers

1. **Logic** (`studio_core`, no GPUI, no IO) against shared fixtures generated
   from the TypeScript (`npm run fixtures`):
   - `accounts.rs` ← new **`accounts.json`** (61 cases): `usage-store.ts`
     (usageKey, usageTargetOf, shortEmail with Vietnamese domains, peakUtil,
     peakWindowLabel) and `login-code.ts` run directly; transcribed in
     `tests/unit/accounts.mjs`: `StatusBar.tsx` (level, fmtResets, planLabel,
     the usage button — email, dot, "5h N% · 7d M%", "Usage…" / "Usage —",
     tooltip —, the popover rows clamped 0–100, "Extra usage", "Usage data
     unavailable."), `usage-warnings.ts` (bands once each, re-armed below,
     email only for extra accounts, host only for remotes), `App.tsx`'s
     polling targets, `AccountPicker.tsx` (sign-in texts, the code hint and
     Send enabled, the "Add account…" field), `acp-ipc.ts`'s account errors.
   - `login-code.json` (7 cases, from Phase 1's fixture set) now runs in Rust.
   - `terminal.rs`: unit tests (UTF-8 split inside a character, Ink redraw,
     erase / clear / alternate screen, a wrapped link found once, OSC 8,
     bracketed paste and key bytes, capped scrollback).
2. **Engine contract** `engine_client/tests/accounts_contract.rs`:
   `createAccount` (name required, slug id, config folder, oldest first),
   `accountLoginCommand` (exact command, unknown id), `getUsage` (nulls without
   credentials for the own login, an account and an unknown account; after a
   sign-in the fake CLI's email and plan, no numbers).
3. **Sign-in test** `host/tests/sign_in.rs`: a sandboxed engine's account, its
   login command typed into a real PTY shell (`host::pty`), read through the
   pane's screen model, a wrong code and then a whole code typed as the
   dialog's field sends them — the login is the sandbox's **fake `claude`**
   (`tests/engine/fake-claude.sh`), never the real CLI. Then `listAccounts`
   shows the email and `getUsage` the fake account.
4. **Window probe** `AGENT_STUDIO_PROBE=accounts` (57 checks; real clicks on
   the usage item, outside the popover, the Team "+", the account select, the
   code field, Send code, the terminal, Start again, Done, Sign in again; real
   keys: typed names and codes in Vietnamese / emoji, Escape in the name
   field and in the terminal, Enter in the name field and the code field, a
   shell command typed into the terminal):

```bash
cargo build -p agent-studio-gpui --features screenshot
AGENT_STUDIO_PROBE=accounts ./target/debug/agent-studio-gpui --sandbox --demo 2>&1 | grep probe
AGENT_STUDIO_PROBE_SHOTS=/tmp/shots AGENT_STUDIO_PROBE=accounts ./target/debug/agent-studio-gpui --sandbox --demo   # + screenshots
```

**Safety of the tests.** The Rust sandbox now also puts a fake `claude` first
on the daemon's (and the sign-in terminal's) PATH, sets `SHELL=/bin/sh`, and
points Node's fetch at a refusing proxy (`NODE_USE_ENV_PROXY=1`,
`HTTPS_PROXY=http://127.0.0.1:9`), so a fake sign-in's token never reaches
the network. HOME / CLAUDE_CONFIG_DIR were already inside the sandbox. No
test reads `~/.agent-studio`, `~/.claude` or the real Electron profile; the
app never logs terminal output, codes or tokens. Usage numbers can't come
from a sandbox (no network), so the probe hands them to the app as engine
answers (`usage_result`), next to the real `getUsage` answers it also checks.

![Sign-in dialog: the fake login in the terminal pane, "Login successful.", "Sent."](p2-m5-signed-in.png)

![A code without "#": the hint under the field](p2-m5-login-hint.png)

![The account picker after sign-in: "<name> — <email>", "Signed in as …", "Sign in again"](p2-m5-picker.png)

!["Add account…": the name field with "Add and sign in" / "Cancel"](p2-m5-add-account.png)

![The status bar: "Claude Max" at the left, the usage item and its popover](p2-m5-popover.png)

![An agent's session on the new account: its email in the status bar](p2-m5-status-account.png)

## Per ID

Legend: ✅ passes its ACCEPTANCE.md test · ◐ partial (what's missing, which milestone).

| ID | Result | How checked / notes |
|---|---|---|
| ACCT-002 Add a Claude account | ✅ | "Add account…" opens "Account name, e.g. Work"; Enter or "Add and sign in" creates it (`createAccount`), reloads the list, selects it and opens its sign-in dialog; Escape / Cancel closes the field only; errors inline ("…too old for Claude accounts…" for an engine without the call). Probe + fixture + contract. |
| ACCT-003 Account sign-in dialog | ✅ | "Sign in: <name>", the engine's login command typed into a shell (cwd = the account's config folder) in the terminal pane; "Paste the code from the sign-in page" + "Send code" / Enter types the cleaned code + CR (the CLI reads it with echo off — the code never shows); "That doesn't look like the whole code…" without exactly one "#"; "Sent. The terminal says whether it worked."; "Start again" reruns it in a fresh terminal; "Done" closes and the picker reloads ("<name> — <email>"). Keys typed in the terminal go to the shell; Escape there closes nothing. The sign-in link is clickable. Remote hosts' accounts (their PTY over SSH) come with Phase 3. Probe + sign-in test against the fake login. |
| ACCT-004 Usage summary in the status bar | ✅ | The open session's login (its account, else this machine's own): "<short email> · ● 5h N% · 7d M%", warn ≥ 75 / danger ≥ 90 by the peak window, "Usage…" / "Usage —", the plan at the left; a login not fetched yet is fetched on switching to it. Probe (an agent on the new account switches the item to that account's email; back to a plain session shows the local login). The workspace-host fallback needs workspaces (Phase 4); remote hosts Phase 3. |
| ACCT-005 Usage popover | ✅ | Click refreshes and opens "Subscription usage" + email; bars per window present with percent, colour and "Resets in …"; "Extra usage" when credits > 0 (fixture); "Usage data unavailable."; outside click and a second click close it. Probe (real clicks) + fixture. |
| ACCT-006 Usage polling | ◐ | At start and every 5 minutes for this machine's own login and every account a live session uses; the target list changing restarts the timer (as App.tsx); a failed fetch keeps the previous value. Probe (the timer shortened to 1.5 s, polls counted). Remote hosts' own logins wait for Phase 3 (SSH). |
| ACCT-007 Usage warnings | ✅ | Warn toast at 50 %, danger at 75 %, once per band, re-armed below; "for <email>" only for extra accounts, "on <host>" only for remotes. Probe + fixture. |
| STATUS-001 Status bar layout and plan label | ◐ | 22 px bar; "Claude Max" / "Claude Pro" from the subscription type under the activity bar. Its alignment with a side panel and the branch / Graph / Terminal items need the side panel and workspaces (Phase 4); transfers (STATUS-007) come with remote files. |
| STATUS-004 Usage summary button | ✅ | As ACCT-004 (long emails keep "@domain"; the tooltip has the whole email). |
| STATUS-005 Usage popover | ✅ | As ACCT-005. |
| STATUS-006 Usage threshold toasts | ✅ | As ACCT-007. |
| *(ACCT-001, P2-M2)* | ✅ | Its two P2-M5 parts now work: "Add account…" and "Sign in" / "Sign in again". |

## Differences from Electron (need a yes/no)

1. **The sign-in terminal is a minimal plain-text pane, not xterm.js.** No
   colours, no mouse, no full-screen programs; Cmd/Ctrl+C copies the whole
   terminal text, Cmd/Ctrl+V pastes (bracketed when asked), a row with a link
   opens it on click. Enough for Claude's login (D11). *Recommend: accept
   until the Phase 4 terminal (TERM-*) replaces it.*
2. **The login command is typed once the shell has drawn its prompt** (after
   2 s at the latest), not the moment the PTY opens: typed ahead, the terminal
   echoed it twice. *Recommend: accept.*
3. **The sign-in dialog is modal for the app shortcuts.** Mod+Shift+P, Mod+E
   and Mod+Space do nothing while it is open (Ctrl+E is "end of line" in the
   shell). *Recommend: accept.*
4. **An unparseable reset time shows no "Resets …" line** (Electron prints
   "Resets in NaNd"). *Recommend: accept.*
5. **Emails are shortened by characters, not UTF-16 units** — the same for
   every email without emoji; with one, the Rust app never cuts it in half
   (as D15's relay fix). *Recommend: accept.*

## The board probe's "Later" flake — fixed at its cause

Two causes, neither in the app: (1) the probe cleared the "done" marks as soon
as four real-shape sessions were listed, while the other ~20 were still
finishing their turns; each late one became a new needs-you card, so the
column grew and cards moved under the pointer. (2) Right after reopening the
board the probe asked for the Later button's position before a frame had
drawn it (nothing found). The probe now waits for every seeded turn to finish
and for the card to be drawn, then clicks once; the retry loop is gone. The
new status bar also needed the probe's scrolling and its "is it visible"
check to stay above the column footer and the status bar. 75 checks (two
added), 3/3 runs. The m5 probe's MODEL-002 flake did not show up (55/55).

## Numbers

| | |
|---|---|
| release binary | 36.01 MB (P2-M4: 35.40 MB; +0.61 MB with portable-pty, the terminal, dialogs, status bar) · `Agent Studio GPUI.app` 36 MB at `app-rs/target/macos/Agent Studio GPUI.app` |
| probes | composer 47, cards 32, media 15, m5 55, stress 19, roster 43, agents 68, tasks 28, board 75, **accounts 57**, load 23 (release, two runs: replay app 40 / 41 ms of 250, settled 200 / 209 ms after the last byte of 300, UI behind ≤ 27 ms of 250) — all pass. |
| tests | `cargo test --workspace` (189), clippy -D warnings with and without `screenshot`, `cargo fmt --check`, `npm test` (unit 734 + engine 59), `tsc -p tsconfig.web.json`, `electron-vite build` — all pass. Linux: not compiled here (no Linux target on this Mac); `portable-pty` supports Linux, and the new code has no platform `#[cfg]` blocks. |
