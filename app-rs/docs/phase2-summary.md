# Phase 2 summary — roster, board, agents & tasks, accounts (P2-M1…P2-M8)

Phase 2 of [PLAN.md](../../docs/rewrite/PLAN.md) ("manage many sessions and agents the
way the user does today") is code-complete as of 2026-12-29: P2-M1…P2-M8 on
`feat/app-rs-p2-m1` … `feat/app-rs-p2-m8`, each built on the previous one, **no PR yet**
(Phase 1 is on `main` via PR #104). Everything was checked on macOS arm64 against the
sandbox daemon with the fake Claude adapter. **Linux has not been run, and no long real
session has been done** (open exit checks below).

Legend: ✅ done · ◐ partial (the missing part and its phase) · ⏳ deferred · ✂ dropped.
Details per milestone: [p2-m1](p2-m1-acceptance.md), [p2-m2](p2-m2-acceptance.md),
[p2-m3](p2-m3-acceptance.md), [p2-m4](p2-m4-acceptance.md), [p2-m5](p2-m5-acceptance.md),
[p2-m6](p2-m6-acceptance.md), [p2-m7](p2-m7-acceptance.md), [p2-m8](p2-m8-acceptance.md).

**Totals (104 Phase 2 IDs): 86 ✅ · 18 ◐ · 0 ⏳.** Dropped from Phase 2 by the user: 5
(D21 — TAG-001…TAG-004, THEME-004; Phase 2 went from 109 to 104 IDs). D18's cuts (terminal,
Source Control, Git Graph, STATUS-003) were Phase 4 work.

(The latest status per ID, the later milestone winning: WIN-011's controller badge came in
P2-M3, SESS-013's pins / captures in P2-M4 / P2-M7, BOARD-005's capturing in P2-M7 and
ROSTER-007's menu in P2-M8.)

## Per milestone

| Milestone | Status | Branch head | What it brought | Probe |
|---|---|---|---|---|
| P2-M1 | ✅ | fe95622 | Roster (Needs you, Team, Recent), needs-you model, running strip, avatars + motion (54 faces), interim faces, roster sash | roster 43 |
| P2-M2 | ✅ | 6ec422b | New agent / Agent settings / Delete agent, account picker, Characters dialog + submenu, session menu, gear, About, the Electron data import (D10: export file, LevelDB fallback), D12 avatar pause | agents 68 |
| P2-M3 | ✅ | ba6770d | Agent tasks nested under agents, task-update cards, controller session, studio MCP relay answered by the Rust app | tasks 28 |
| P2-M4 | ✅ | 45574a7 | Sessions board (host columns, filters, search, pins, offline pins), unread, command palette, switcher, activity bar, frameless macOS title bar | board 75 |
| P2-M5 | ✅ | 3923369 | Accounts, sign-in (hidden PTY, portable-pty), usage polling / status bar / popover / warnings | accounts 76 |
| P2-M6 | ✅ | 04d151a | Notifications (UNUserNotificationCenter via gpui), dock badge, theme (Dark / Light Modern + System), GUI-only sign-in and the expired-login card (D19) | theme 40 |
| P2-M7 | ✅ | af01c03 | Ticket patterns + capture badges, session links dialog + menu, repo link, worktree chip; tags dropped (D21) | links 44 |
| P2-M8 | ✅ | feat/app-rs-p2-m8 | `main` merged in; agent Export / Import / Copy to host dialogs, transfer contract test | transfer 53 |

## Partial IDs (18) — what's missing, and when

| ID | Missing | Phase |
|---|---|---|
| WIN-004 Workspace mode | workspace names | 4 |
| NAV-002 Activity bar | Explorer / Source Control / Skills / MCP buttons (with their panels) | 4 |
| NAV-004 Gear menu | Skills (Phase 4) and Remote Hosts (Phase 3) show disabled | 3 / 4 |
| NAV-007 Resizable panels | the side-panel sash | 4 |
| NAV-012 New Session targets | open folders; remote hosts' rows and folder picker | 3 / 4 |
| NAV-014 Global shortcuts | Mod+P / Mod+N / Mod+S (editor) | 4 |
| NAV-017 "Open session" routes | links from an HTML preview to a project file | 4 / 5 |
| PREF-004 Safe pruning | "every remembered host connected" with SSH hosts | 3 |
| NOTIF-005 Dock / launcher badge | the Linux launcher badge (D-Bus crate; ask then) | 3 / 4 |
| STATUS-001 Status bar | alignment with a side panel, branch item | 4 |
| BOARD-002 Host columns | live remote columns | 3 |
| BOARD-010 Column host actions | Connect / Disconnect / Forget host | 3 |
| BOARD-012 Pin / unpin | reconnecting an offline pin's host | 3 |
| ACCT-006 Usage polling | remote hosts' own logins | 3 |
| LINK-003 Open a link elsewhere | "Open in app" uses the system browser (D1); macOS browser detection not requested | 5 |
| GIT-011 Branch / worktree info | remote hosts | 3 |
| AGENT-009 Import an agent | importing onto an SSH host | 3 |
| AGENT-010 Copy to host | needs a second host — disabled "Remote hosts come with Phase 3" | 3 |

## Decisions taken in Phase 2

D10–D22 in PLAN §5: Electron data via an export file with a LevelDB fallback (D10),
portable-pty for sign-in (D11, then D19: no visible terminal), avatar pause in the
background (D12), the per-milestone differences accepted (D13–D17, D20, D22), the scope cuts
(D18 terminal / Source Control / Git Graph; D21 tags). Crates added in Phase 2 (all
approved): `rusty-leveldb` 4.0.2 (P2-M2), `portable-pty` 0.9.0 (P2-M5), `objc2-app-kit` for
the dock badge (P2-M6). P2-M7 and P2-M8 added none.

## Size, memory, CPU (release, MacBook Apple Silicon)

| | |
|---|---|
| binary | **37.35 MB** (Phase 1: 30.94 → P2-M1 33.24 faces + roster → M2 34.48 rusty-leveldb + dialogs → M3 34.76 → M4 35.40 → M5 36.01 portable-pty → M6 36.29 → M7 36.73 → **M8 37.35, +0.62 MB**, no new crate) |
| `Agent Studio GPUI.app` | 37 MB on disk, ad-hoc signed |
| idle RSS, the sandbox demo (~35 sessions, real-shape seed, a thread open, focused) | ~116 MB (Phase 1: ~88.5 MB with 9 sessions, before roster, board, faces, themes) |
| CPU, focused, avatars moving (sessions running) | ~9.5 % of one core (P2-M2 measured 8.7 %) |
| CPU, window in the background (D12) | 0.3 % (P2-M2 measurement; no animation timer at all) |
| load (release, 4,605-event / 20 MB replay) | app UI time 43 ms (budget 250), last byte → settled 208 ms (300), UI behind ≤ 19 ms (250); snapshot 29 ms (150) |
| tests | `cargo test --workspace` incl. engine contract tests on real sandboxed daemons (agents, accounts, studio, guard, transfer, …); `npm test`; 14 window probes: composer 47, cards 32, media 15, m5 55, stress 19, roster 43, agents 68, tasks 28, board 75, accounts 76, theme 40, links 44, transfer 53, load 23 |

## Carried to Phase 3 (SSH)

- Multi-host: the `Hub` is still one local connection; the per-host `Connector` and the
  transfer dialogs' `Hosts` are the seams. Everything ◐ marked "3" above: remote board
  columns and host actions, offline pins reconnecting, remote usage polling, remote git
  info / repo links, Copy to host and importing onto an SSH host, the prune gate's "every
  remembered host connected", Remote Hosts in the gear, remote New Session targets.
- PLAN D8: revisit the system `curl` for https images together with russh's crypto crate.
- Linux: the launcher badge (D-Bus) when a D-Bus crate comes anyway; client-side
  decorations after the first real Linux run (D16 (2)).
- Offered, not decided: a "Remove Agent Studio from this host" action in the remote host
  menu.

## Exit checks still open

- **Linux run** — nothing in Phase 1 or 2 has been run on Linux (build, window, PTY,
  notifications, frame).
- **Real-use checks** — the Phase 1 exit's 2-hour real session; the user's `[load]` lines
  from the dogfood app; window drag by hand (P2-M4); notifications from the packaged app with
  real sessions (P2-M6); a real sign-in (P2-M5/D19); export / import against the installed
  Electron engine (P2-M8 — needs an Electron build from `main` at or after PR #105).
- Probe stalls under load: found in P2-M8 — **macOS App Nap** throttled the probe's timers
  while its window was behind other work (0 % CPU, no progress; reproduced 2 / 2). Probe
  builds now opt out of App Nap (`host::awake`); no stall since. P2-M7's roster hang looked
  different in its sample and is not proven to be the same; it passed 2 / 2 under load since
  ([p2-m8-acceptance.md](p2-m8-acceptance.md)).
- No PRs: the eight p2 branches are stacked; `main` is merged into P2-M8 only.
