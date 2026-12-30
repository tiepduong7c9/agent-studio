# P3-M2 — ACCEPTANCE.md results (engine on SSH hosts, tunnel, multi-host Hub, reconnect, Remote Hosts)

Branch `feat/app-rs-p3-m2` (base `feat/app-rs-p3-m1`). PLAN §3 P3-M2: SSH-003 (the engine
during connect), SSH-004, SSH-005, SSH-006 (auto-reconnect on launch, lost hosts listed),
SSH-007, SSH-008, SSH-009; also NAV-004 (the gear's Remote Hosts item, now enabled). No engine
change.

## How it works

**Provisioning (SSH-004), `host::remote` + `studio_core::remote`.** The same steps, scripts and
remote layout as Electron's `ssh-provision.ts` / `ssh-engine.ts`, so the two apps share one
install per engine build:

1. `$HOME` and `uname -sm` (the first command after the SSH connect);
2. Node ≥ 18 with Electron's `NODE_PROBE` (PATH under `sh -lc`, nvm, fnm, common folders);
3. `~/.agent-studio-server/<ENGINE_ID>/dist/cli.js version` — the cached install is used when
   it prints this build's id; otherwise `mkdir -p`, upload `engine.tgz`, `tar xzf`, verify;
4. the Claude native binary with Electron's `nativeScript` (the shared
   `~/.agent-studio-server/natives/` cache, `npm pack` on a miss);
5. **the remote engine guard** (new, below);
6. `cli.js connect-info` → the remote daemon's socket (it lives where the engine puts it:
   `$XDG_RUNTIME_DIR` on Linux when set, else `~/.agent-studio`; the app takes the path
   connect-info prints, as Electron does);
7. older installs pruned in the background with Electron's prune script;
8. the tunnel (SSH-005): `ssh -S <master> -O forward -L <local.sock>:<remote.sock>` with
   `StreamLocalBindUnlink yes` — the master listens on a local Unix socket in the app's private
   0700 socket folder (next to the master's socket) and forwards each connection to the daemon;
   the ordinary `engine_client::Client` connects to the local end. Without streamlocal on the
   server: "The SSH server does not support Unix-socket forwarding (streamlocal)."

The three scripts are copied verbatim; a unit test reads `src/main/ssh-provision.ts` and checks
every line of them (the five lines with interpolated values are checked in their template
form). Two deliberate changes, invisible on a real host: paths are absolute (`<home>/…`
instead of relative to the login shell's folder — needed so a test's temp `HOME` can't fall
through to the real home), and the tarball is piped over the master (`cat > tmp && mv`, P3-M1's
upload) instead of SFTP. Every command has a timeout (60 s; the upload 10 min, the native
script 15 min) — Electron bug 2.

**Which engine build goes onto hosts — same as Electron's.** The tarball is
`<engine>/dist-pack/engine.tgz` of the engine the app already runs locally: by default the
installed Electron app's (`/Applications/Agent Studio.app/Contents/Resources/engine`, chosen by
`engine_guard` since the dogfood work; electron-builder ships `engine/dist-pack` there). Its
ENGINE_ID is the local engine's `cli.js version`. So both apps install the same
`~/.agent-studio-server/<ENGINE_ID>/` and talk to the same remote daemon; neither retires the
other's. Overrides (`AGENT_STUDIO_ENGINE_DIR` etc.) move the remote build with the local one.

**The remote engine guard (mirrors `engine_guard` locally).** Before connect-info the app lists
the host's processes (`id -u; ps -A -ww -o pid=,uid=,args=` over exec) and recognises engine
daemons with `studio_core::engine_guard` (the `parseDaemonCmd` port; remote installs are
recognised by `~/.agent-studio-server/<id>/dist/daemon.js` and the `--engine-id=` /
`--state-dir=` markers). If only daemons of another build run on the host's state dir,
connect-info would retire them — and with them the Electron app's remote sessions — so the app
refuses: "Another engine build is running on <host> (<id>, pid N); this app's engine is <id>.
Connecting would stop it and suspend its sessions, so this app did not connect. Use the same
Agent Studio version on both apps, or open this app with --allow-engine-restart to replace it."
The host shows "error"; the reconnect loop doesn't retry it. `--allow-engine-restart` skips the
remote guard too.

**The multi-host Hub, `remote_hosts.rs`.** The local engine stays `Workspace::client` (always
there); each SSH host gets a `RemoteConn` keyed by its id (`user@host`, `user@host:port` off
port 22): its engine client over the tunnel, state, provisioning step, last error, session list
and reconnect thread. The window's `sessions` is the union (local first, then each host's, each
remote session with `host` set, as Electron decorates them), so the roster, switcher, palette and
board see them; the board now also knows the connected hosts (their column actions are P3-M3).
Every session-scoped call (attach, prompt, cancel, rename, restart, regenerate title, delete,
permissions / forms, mode / model / effort, resume, skills, conversations, the signed-out card's
Retry / Restart) goes to the owning host through `client_for(sid)`; a remote session whose host
is down says "Not connected to <host> — …". Local-only things (agents, accounts, usage, the
studio relay, new sessions) stay local until P3-M3. The prune gate (PREF-004) now waits until
every saved host (not disconnected on purpose) is connected.

**Reconnect (SSH-007).** One "keeper" thread per host at a time:
- the engine link drops (the tunnel, the remote daemon, or the master itself — the forward lives
  in the master): "reconnecting…", Electron's 10 tries (0.5, 1, 2, 4, 8 s… + 0–400 ms); each try
  makes a new SSH master if the old one died (Electron retries on the dead ssh2 client first —
  bug 3), checks the install (one `version` call when cached), runs the guard and connect-info
  (which restarts a dead daemon) and forwards again; the open session re-attaches (snapshot →
  no duplicates, CHAT-003);
- the tries ran out: "lost", retried in the background at 15 s, 30 s, 60 s, then every 120 s
  (Electron's renderer schedule);
- automatic attempts never ask anything (`Broker::begin_quiet`): saved Keychain secrets and
  keys / agents only; a host that needs a password or a new host key, or another engine build,
  shows "error" with the reason until the user clicks Reconnect (which may ask);
- saved hosts reconnect on launch the same quiet way (SSH-006); hosts that fail are listed as
  lost / error.

**Remote Hosts dialog (SSH-008, NAV-004).** Gear → Remote Hosts. Rows: server icon, label,
status ("connecting…", "installing Agent Studio…" with the step, "starting the engine…",
"connected", "reconnecting… (try n of 10)", "lost", "error", "not connected"), the id / system /
session count, the last error. Live hosts offer Disconnect; lost / error / off ones Reconnect (or
Connect), Edit and Forget. Empty state: "No remote hosts yet. Connect one to get started."
Footer: "Re-import from Agent Studio (Electron)", Close, Connect host…. Backdrop and Escape close
it. The Connect dialog now does SSH + the engine: a progress line ("Installing Agent Studio on
<host>… (uploading 14.0 MB)") under the fields, provisioning errors inline with "Details", and a
failed first connect torn down (its master ended) so a retry starts clean (SSH-003).

## Per ID

| ID | Result | Notes |
|---|---|---|
| SSH-003 One connection per host | ✅ | P3-M1's ControlMaster per host, now carrying the engine too: the tunnel is a forward over it, so the engine shares the one SSH connection. The engine is installed / started during connect with its errors in the dialog; a failed first connect is torn down (contract + probe `remote`). |
| SSH-004 Engine provisioning | ✅ | Fresh install (uploaded, unpacked, verified, native linked from the cache), cached install reused (no upload), a wrong install under the id replaced, Node too old ("Remote Node.js is too old (v16.20.2); need >=18."), the scripts verbatim (unit test). "No Node at all" and "no npm" are covered by the parser test and the verbatim script, not end to end (the test machine has both). |
| SSH-005 Remote engine start and tunnel | ✅ | connect-info starts / reuses the remote daemon; the socket is forwarded; list / create (the fake adapter) / prompt / streamed events over the tunnel with non-ASCII text both ways; prune removes old installs and keeps one a process still uses; streamlocal refusal mapped to Electron's message (from the master's "open failed" line; not run against a server with `AllowStreamLocalForwarding no`). |
| SSH-006 Saved hosts and auto-reconnect | ✅ | P3-M1's store + import; now every saved host reconnects on launch, quietly; failures stay listed as lost / error with Reconnect; Disconnect keeps the record with `autoConnect: false` (not reconnected on launch). |
| SSH-007 Health, recovery, reconnect | ✅ | Tunnel, master and daemon deaths each reconnect and resync (contract test, probe `remote`: daemon killed → reconnecting with the banner → connected, chat resynced; `hosts`: master killed → connected again < 5 s); a host whose sshd is gone shows "reconnecting… (try n of 10)"; the background schedule 15/30/60/120 s (unit test; the 10-try → lost → retry path end to end would take > 1 min and is covered by the keeper's code path only). |
| SSH-008 Remote Hosts dialog | ✅ | Probe `remote` with real clicks: empty state, Connect host…, status / step / error per row, Disconnect, Edit (fills the Connect dialog), Forget, Close, Re-import. |
| SSH-009 Disconnect / forget | ✅ | Disconnect ends the engine client, the tunnel and the master (the master object goes) and removes the host's sessions (the open one's chat closes); Forget also removes the saved record and its saved password. See Differences 2. |
| NAV-004 (Remote Hosts item) | ✅ | Enabled; the P3-M1 "Connect host…" gear item is gone (it is in the dialog). Probe `agents` checks the menu. |

Carried, not counted: the board knows connected hosts (their columns show; Connect / Disconnect /
Forget on a column, live pins and remote new-session targets are P3-M3). `Hosts` (transfer)
still has no remotes, so Copy to host stays disabled until P3-M5 (D23 (1)); the Hub map it will
be built from exists now.

## Differences from Electron (need a yes/no)

1. **Automatic reconnects never ask.** Launch reconnects, background retries and a dead master's
   reconnect use saved secrets (Keychain), keys and agents only; a host that needs a typed
   password or passphrase, or a new host key, shows "error" with the reason until you click
   Reconnect, which asks. (Electron's launch reconnect used its stored password and has no
   prompts at all.) *Recommend: accept — dialogs popping up from a background retry every
   2 minutes would be worse.*
2. **Disconnect keeps the host in Remote Hosts** ("not connected", `autoConnect: false`, not
   reconnected on launch) with Connect / Edit / Forget; **Forget** removes it (and its saved
   password). Electron's Disconnect also forgets the host. *Recommend: accept — you don't retype
   a host to use it again.*
3. **"error" is not retried; "lost" is.** A refused login, a changed host key, a missing key file
   or another engine build on the host won't get better by waiting, so the host shows "error"
   and stops retrying; network-type failures are "lost" and retried on Electron's schedule.
   (Electron retries everything.) *Recommend: accept.*
4. **The remote engine guard** (new, mirrors the local one): another build's daemon on a host is
   never retired without `--allow-engine-restart`. *Recommend: accept — it is what keeps the
   Electron app's remote sessions safe while both apps are connected.*
5. **Remote Hosts shows more**: the provisioning step, "try n of 10", the host's system and
   session count, the last error (+ its last output lines), and Edit and Re-import. *Recommend:
   accept.*
6. **D31 (6) revisited — one status bar item for all SSH hosts** instead of one per host: one
   host shows "<label> · <state>", several show "2/3 hosts"; a dot in the worst state's colour;
   the tooltip lists every host; a click opens Remote Hosts. Electron has no status bar item.
   *Recommend: keep this one item* (a glance tells you a host dropped, without opening the board
   or the dialog); dropping it entirely is the alternative.
7. **The connection banner is per host**: the open session's host's state ("Connection to
   <host> lost — reconnecting…", "… lost. <reason>", the error, "<host> is disconnected.")
   instead of only the local engine's. *Recommend: accept.*

No decision needed: the upload goes over the master instead of SFTP; paths are absolute; the
module is `host::remote` (PLAN wrote `engine_client::remote`); the local engine is not moved
into the host map (same behaviour, smaller change).

## What to test by hand

Use the packaged app (below). Nothing here ran against a real host. Keep the Electron app
running and connected to agent-vm1 throughout — that is the point of 2.

1. **Connect agent-vm1**: if P3-M1 saved it, it reconnects on launch (watch Remote Hosts:
   "installing Agent Studio…" only when that engine build isn't on the host yet, then
   "connected"). Otherwise gear → Remote Hosts → Connect host… → Host `agent-vm1` → Connect;
   the progress line shows the steps, then the dialog closes. Expect the status bar item
   "agent-vm1 · connected".
2. **Electron's remote sessions stay safe** (both apps connected): before connecting, note
   Electron's running sessions on agent-vm1 and on the host run
   `ls ~/.agent-studio-server; pgrep -af 'agent-studio-server/.*/dist/daemon.js'`. After the Rust
   app connects: the same install folder (`<ENGINE_ID>` of the installed Agent Studio), the same
   single daemon pid, Electron's sessions still running and answering. The Rust app's roster
   lists the same remote sessions (they are the same daemon's). If the two apps were different
   versions, the Rust app would refuse with "Another engine build is running on agent-vm1 …"
   and touch nothing.
3. **A remote session in the roster**: in Electron, start a session on agent-vm1 (or use an
   existing one) → it appears in the Rust app's roster within a second; open it, send a prompt
   with Vietnamese text, see the reply stream; both apps show the same chat.
4. **Wi-Fi off / on**: open a remote session, turn Wi-Fi off for ~20 s: the banner says
   "Connection to agent-vm1 lost — reconnecting…" and Remote Hosts counts the tries; turn it on:
   "connected" within a few seconds of the network being back (the master is re-made inside the
   loop), the chat resynced with nothing doubled. Off for over a minute: "lost", then it comes
   back by itself within 15–120 s, or click Reconnect.
5. **Relaunch**: quit and reopen the Rust app → agent-vm1 reconnects without any question (or
   shows "error … needs a password — Reconnect" if it does need one).
6. **Disconnect / Forget**: Remote Hosts → Disconnect → its sessions leave the roster, the host
   stays "not connected"; relaunch → not reconnected; Connect → back. Electron's sessions on the
   host keep running (only the Rust app's tunnel and master end).

## Screenshots (probe `remote`)

`p3-m2-empty.png` (Remote Hosts, empty), `p3-m2-connected.png` (a host connected),
`p3-m2-roster.png` (the status bar item with one host; the remote session's row is further down the 30-odd demo rows — the probe checks it is painted; `p3-m2-remote-hosts.png` shows the remote session open in the title bar), `p3-m2-remote-hosts.png` (two hosts,
the status bar item), `p3-m2-reconnecting.png` (a host whose sshd went away: reconnecting).

## Safety of the tests (never the real home)

The test sshd runs as this user on this Mac, so a "remote" home would be the real one. So:
every remote command in `remote_contract.rs` and in the app's `--sandbox` mode runs with HOME,
XDG_RUNTIME_DIR and TMPDIR inside a temp folder (`RemoteSetup::remote_env`, set before the login
shell and exported again after its profile), the fake `claude` first on PATH, a refusing proxy
and `npm_config_offline`; the sshd's ForceCommand wrapper sets a temp HOME as well;
`RemoteSetup::expect_home` stops a connect before anything is written if `$HOME` isn't that
folder (tested), and each contract test and the probe assert it before the first engine start.
The tarball is the sandbox's copy of the repo's `engine/dist` with the fake adapter; the natives
cache is pre-seeded with the fake `claude` (no `npm pack`, no network). Test daemons are killed by
pid, only processes whose command line is inside the temp folder (the contract tests' `Drop`,
and `Sandbox`'s `Drop` for the app's sandbox). No test touches ~/.ssh, an ssh-agent (except a
throw-away one in P3-M1's test), ~/.agent-studio, ~/.agent-studio-server, the real Electron
profile, the Rust app's real data folder or the login Keychain.

## Checks and numbers (2026-12-30, Apple Silicon)

- `cargo build`, `cargo test --workspace` (0 failed; new: `remote_contract.rs` 6 tests,
  `studio_core::remote` 5, the quiet-broker test), `cargo clippy --workspace --all-targets
  -- -D warnings` with and without `--features screenshot`, `cargo fmt --check`: all pass.
- `npm ci --ignore-scripts` (root and engine), engine `npm run build`, `npm test` (1032 + 84
  pass), `npx tsc --noEmit -p tsconfig.web.json`, `electron-vite build`: pass. No engine change.
- `scripts/probes.sh all load`, run once: 15 of 16 passed first time (composer 47, cards 32,
  media 15, m5 55, stress 19, roster 43, agents 69, tasks 28, board 75, accounts 76, theme 40,
  links 44, transfer 53, **hosts 50**, load 23); **remote** failed one check twice ("the remote
  session opens": it waited for the conversation id, which a fresh session may not have before its
  first prompt — the probe's condition, not the app). Fixed to wait for the snapshot, then
  `remote` + `accounts` rerun: 47 / 76 pass; the screenshot run passed 47 again. None took
  focus (one screenshot run flagged focus because a non-probe build I had started by mistake was
  frontmost before it began; its rerun didn't).
- Contract test timings: fresh provision + connect ≈ 2.2 s (the sandbox tarball over the
  local master); reconnects after a tunnel / master / daemon death well under the 15 s the test
  allows (the first backoff wait is 0.5 s). Probe `hosts`: master killed → engine connected again
  < 5 s.
- Release binary 38,262,176 bytes, **+0.32 MB** vs P3-M1 (37,944,800); `.app` 38 MB
  (`app-rs/target/macos/Agent Studio GPUI.app`, ad-hoc signed by the script). No new crate
  (`host` now depends on `engine_client`, a crate of this workspace that was already its
  dev-dependency).
- Not run: Linux CI (P3-M6); a real host, Wi-Fi off / on, a server without streamlocal (by
  hand, above).
