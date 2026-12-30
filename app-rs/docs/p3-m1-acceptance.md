# P3-M1 — ACCEPTANCE.md results (SSH connection, saved hosts, sign-in, host keys)

Branch `feat/app-rs-p3-m1` (on `docs/app-rs-p3-plan` → `feat/app-rs-p2-m8`, PR #107). PLAN
§3 Phase 3 "P3-M1"; decisions D25–D30 recorded as accepted on 2026-12-30 (PLAN §5).
P3-M1 ends at "connected, a remote command runs and its output is read reliably, the status is
shown"; the engine on the host, the tunnel and the multi-host Hub are P3-M2.

## How it works

**SSH (D25).** The system `/usr/bin/ssh` (OpenSSH), driven with `std::process`, no new crate.
One **master** per host: `ssh -M -N` started as the app's own child process, its ControlPath a
16-hex-digit name in a private (0700) folder — `<data dir>/ssh` when the path fits macOS's
104-byte socket limit, else `/tmp/agent-studio-rs-<uid>` (sandbox: `<sandbox>/ssh`). Every
remote command is a mux client over that socket (`ssh -S <sock> -T … sh -lc '<cmd>'`, 10–25 ms)
with `BatchMode=yes` and `ProxyCommand=false`, so a command never prompts and never dials the
host on its own if the master is gone. The app's `-o` options come first and win over the
user's `~/.ssh/config` (`ControlMaster`, `ControlPersist=no`, `RemoteCommand none`, `RequestTTY
no`, `ClearAllForwardings yes`, `PermitLocalCommand no`, `ConnectTimeout 15`,
`ServerAliveInterval 5` × 3, `StrictHostKeyChecking ask`); everything else in the user's config
(aliases, ProxyJump, agents, IdentityFile, known_hosts) applies as in a terminal. The dialog's
fields are resolved with `ssh -G` first (no connection), so an alias gets its real user, host
name and port.

- **Every command has a timeout** (30 s default) and a stdout cap (4 MB default; 16 / 64 MB
  constants for P3-M4), kept as **bytes until it ends**, then decoded once — a character split
  across reads stays whole (Electron bug 1/2).
- **Host identity includes the port**: `user@host` for 22 (Electron's key, so its pins and
  board columns still match), `user@host:port` otherwise (Electron bug 4).
- **Concurrent connects share one attempt** (a condition variable per host; the test starts
  4 at once → 1 master) (Electron bug 5). At most 8 commands run at once per host (sshd's
  `MaxSessions` is 10); the others wait.
- **Errors are values**: ssh's stderr is mapped to one sentence (auth failed, can't find /
  refused / can't reach, timed out, host key changed / not accepted, missing key), with ssh's
  own last lines behind "Details"; nothing panics or crashes on a second error (bug 7).
- **A dead master is seen at once** (a thread waits on its process): the host shows "lost",
  one reconnect is tried straight away and the next command reconnects too. Measured: kill -9
  of the master → the next command answered in **< 1 s** in the tests, < 5 s asserted (bug 3:
  ~55 s in Electron). The full backoff loop and launch reconnect are P3-M2.
- Masters end with the app (quit) or Disconnect (`ssh -O exit`, then SIGTERM); a crashed run's
  masters are asked to exit at the next start.

**Passwords, passphrases, host keys (askpass, D27).** Every ssh gets `SSH_ASKPASS=<the app's own
binary>`, `SSH_ASKPASS_REQUIRE=force` and a private socket + random token. When ssh needs an
answer it runs the binary with the prompt; `main()` sees the askpass environment and, before any
window, sends the prompt over the socket and prints the reply (exit 1 = cancelled). The app
decides (`host::ssh_auth::Broker`):
- a **password**: the one typed in the Connect dialog, else the saved one, else a dialog
  ("Password for user@host", masked, **Remember in Keychain** ticked); a second question after
  a saved one means it was wrong → it is deleted and the dialog says "That password didn't work";
- a **key passphrase**: the saved one, else a dialog (same); a key **loaded in ssh-agent is used
  without asking** (OpenSSH does it; tested with a throw-away agent — Electron bug 6);
- an **unknown host key**: always a dialog — "Trust <host>?" with the key type and SHA256
  fingerprint and the names it is already trusted for; "Trust and connect" answers ssh's
  question with yes, so **ssh itself** writes it to known_hosts (nothing is written before);
- a **changed host key**: ssh refuses it under `StrictHostKeyChecking ask`; the dialog shows
  "The host key of X has changed, so Agent Studio refused to connect … remove the old one with
  `ssh-keygen -R X`", no override;
- Cancel on any question ends that connect's questions (ssh would ask for a password 3 times).

A secret is saved only after the connect succeeded. **Keychain**: the macOS login Keychain
through `/usr/bin/security` — a generic password, service "Agent Studio SSH", account
`password <host id>` / `passphrase <key path>`; written through `security -i`'s stdin (never on
a command line `ps` shows), read back with `find-generic-password -g` (hex output decoded).
Linux keeps nothing until P3-M6. The sandbox uses a memory store; the tests use a throw-away
keychain file (not added to the search list) — the login Keychain is never touched by tests.
No prompt answer is ever logged.

**Saved hosts.** `remote-hosts.json` in the app's data dir: Electron's records (`host`, `port`,
`username`, `privateKeyPath`) plus `alias` (the ssh-config Host the user typed; `host` is then
its resolved HostName). Written after a successful connect (no password). **Electron's list**
(`<Electron userData>/remote-hosts.json`, read-only, a copy in memory) is merged in once at the
first start (`remote-hosts-import.json` marks it) and again by the gear's "Re-import from Agent
Studio (Electron)"; its `passwordEnc` is ignored; hosts the Rust app has are never overwritten.

**UI.** Gear → **Connect host…** (the Remote Hosts dialog is P3-M2; its item stays disabled with
"The hosts list comes with P3-M2; use Connect host… for now"). The dialog: saved hosts as chips
(click fills the fields), Host / Port / Username / Password / Private key, Tab between fields,
Enter connects, Escape / Cancel close, "Connecting…" with the fields disabled, errors inline.
ssh's questions are dialogs above everything (one at a time). The **status bar** gets an item
per host (server icon, label, dot, "connecting… / connected / lost"; tooltip: system and home
from the first command); clicking it opens Reconnect (when lost) / Disconnect. A toast says
"Connected to X (Linux x86_64)".

## Per ID

| ID | Result | Notes |
|---|---|---|
| SSH-001 Connect dialog | ✅ | Fields, placeholders, Connect enabled once Host is filled, Connecting… with Cancel disabled, inline errors (refused port, missing key, auth failed, changed key), dialog closes on success (probe `hosts`, real clicks). Opens from the gear (until P3-M2's Remote Hosts dialog); from the board's columns in P3-M3. "Its projects and sessions appear" needs the engine on the host (P3-M2). |
| SSH-002 Authentication | ✅ | Key file, ssh-agent (also a passphrase key loaded in an agent), password and passphrase through app dialogs, "Cannot read private key: <path>", 15 s connect timeout, host keys checked (new: fingerprint confirmed; changed: refused). Password login itself can't be tested against an unprivileged sshd: the password prompt's round trip is (probe + test), the real login is a by-hand check. |
| SSH-003 One connection per host | ◐ | One ControlMaster per host shared by every command; a second connect reuses it; concurrent connects share one attempt; a dead master reconnects. The engine during connect and "a failed first connect torn down" with it are P3-M2. |
| SSH-006 Saved hosts | ◐ | `remote-hosts.json` written after a connect (port kept, no password), the Electron import (once + Re-import, read-only), saved hosts listed in the dialog. Auto-reconnect on launch and "lost" hosts in a list are P3-M2. |

Tests: `cargo test -p studio_core` (`ssh.rs` unit tests + fixture `ssh.json`, 41 cases from
the TS rules in `tests/unit/ssh.mjs`), `cargo test -p host --test ssh` (11 tests against the
throw-away sshd: key login; non-ASCII stdout / stderr split across reads; non-ASCII paths; exit
codes incl. 255; upload; new host key asked with its fingerprint, refused then accepted;
changed key refused without asking; passphrase key via askpass, wrong then right, remembered;
passphrase key in a throw-away agent asks nothing; password prompt round trip; dead master →
reconnect < 5 s; command timeout and output cap; 4 concurrent connects → 1 master, 14
concurrent commands; clean errors; disconnect), unit tests of the askpass socket (token
checked), the broker, and the Keychain in a temp keychain. Each test starts `/usr/sbin/sshd -D
-f <temp config>` on 127.0.0.1 and a free port (`UsePAM no`, `StrictModes no`,
`PerSourcePenalties no`, a `ForceCommand` wrapper with a temp HOME) and the client with a temp
`-F` config (`IdentityAgent none`, temp known_hosts, `GlobalKnownHostsFile /dev/null`), temp
keys, no `SSH_AUTH_SOCK`; without `/usr/sbin/sshd` they print "skipped" and pass.

## Differences from Electron (need a yes/no)

1. **Username may stay empty and Port starts empty** — for an `~/.ssh/config` alias that sets
   User / Port (Electron needs a Username and pre-fills 22, which would override the config's
   port). *Recommend: accept.*
2. **Host keys are checked** (D27): a new host asks once with its fingerprint; a changed key is
   refused with the `ssh-keygen -R` hint and no override (Electron accepts any key). *Recommend:
   accept (this was D27).*
3. **The host key is `user@host:port` for a non-22 port** (Electron: `user@host` whatever the
   port). Port-22 hosts keep Electron's key. *Recommend: accept.*
4. **A Cancel on an ssh question ends that connect** (ssh would ask for a password three times).
   *Recommend: accept.*
5. **The Connect dialog lists the saved hosts** (chips that fill the fields) and shows ssh's
   output behind "Details" under an error. Electron has neither (its saved hosts are only in the
   Remote Hosts list). *Recommend: accept; P3-M2's Remote Hosts dialog adds the full list.*
6. **The status bar shows each SSH host** (until the Remote Hosts dialog / board columns show
   them, P3-M2/M3). *Recommend: accept for P3-M1; revisit in P3-M2 (keep or drop).*
7. **The probe is named `hosts`**, not `ssh` as PLAN wrote. *No decision needed.*

## What to test by hand

Use the packaged app (below). Nothing here was run against a real host or the real Keychain.

1. **agent-vm1 through your ssh config**: gear → Connect host… → Host `agent-vm1` (the alias),
   leave Username / Port empty → Connect. Expect: no prompt if your key is in the agent or
   unencrypted; if agent-vm1 is new to this Mac's known_hosts, "Trust agent-vm1?" with its
   fingerprint (compare with `ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub` on the host).
   Then the toast "Connected to agent-vm1 (Linux …)" and the status item "connected". Check
   `~/Library/Application Support/agent-studio-rs/remote-hosts.json` has it with `alias`.
2. **Dead connection**: on agent-vm1 `pkill -f 'sshd:.*@notty'` (or turn Wi-Fi off and on):
   the status item goes "lost", then "connected" again within seconds.
3. **Password sign-in** (a host or account with password auth): Connect with an empty Password
   → "Password for user@host" dialog → type it, keep "Remember in Keychain" → connected.
   Disconnect (status item) and Connect again → no question (from the Keychain). In Keychain
   Access, search "Agent Studio SSH": one item "password user@host[:port]". Delete it there to
   forget it. A wrong password → "That password didn't work. Try again."
4. **Passphrase key not in the agent**: Private key = that key's path → "Key passphrase"
   dialog → Remember → next connect asks nothing (item "passphrase <path>").
5. **Electron import**: gear → Re-import from Agent Studio (Electron) → the Connect dialog lists
   Electron's hosts (no passwords: the first connect asks).
6. **Changed key** (optional): edit that host's line in `~/.ssh/known_hosts` to another key →
   Connect → refused with the `ssh-keygen -R` hint; restore the line.

## Screenshots (probe `hosts`)

`p3-m1-connect.png` (the dialog), `p3-m1-host-key.png` (new host key + fingerprint),
`p3-m1-passphrase.png` (a wrong passphrase, retry), `p3-m1-password.png`, `p3-m1-status.png`
(the status bar item), `p3-m1-error.png` (auth failed inline), `p3-m1-changed-key.png`,
`p3-m1-saved.png` (saved hosts after the Electron import).

## Checks and numbers (2026-12-30, Apple Silicon)

- `cargo build`, `cargo test --workspace` (0 failed), `cargo clippy --workspace --all-targets
  -- -D warnings` with and without `--features screenshot`, `cargo fmt --check`: all pass.
- `npm ci --ignore-scripts` (root and engine), `npm test` (1032 + 84 pass), `npx tsc --noEmit
  -p tsconfig.web.json`, `electron-vite build`: pass. No engine change.
- `scripts/probes.sh all load`, run once: all 15 pass first time (composer 47, cards 32, media
  15, m5 55, stress 19, roster 43, agents 68, tasks 28, board 75, accounts 76, theme 40, links
  44, transfer 53, **hosts 49**, load 23); none took focus.
- Exec over the master: ~10–25 ms per command; kill -9 of the master → next command answered
  in < 1 s (reconnect).
- Release binary 37,944,800 bytes, **+0.57 MB** vs P2-M8 (37,371,104); `.app` 38 MB
  (ad-hoc signed by the script here). No new crate (serde / serde_json were already in the
  workspace; `host` now uses them directly).
- Not run: Linux CI (P3-M6); a real host, a real password and the login Keychain (by hand,
  above).
