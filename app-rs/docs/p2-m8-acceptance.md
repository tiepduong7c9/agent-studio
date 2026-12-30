# P2-M8 — ACCEPTANCE.md results (agent export / import / copy to host)

Checked on 2026-12-29, macOS arm64, `--sandbox --demo` (fake Claude adapter, throwaway
daemon, the real-shape seed). Plan: [PLAN.md §3, P2-M8](../../docs/rewrite/PLAN.md). The
last milestone of Phase 2 — the phase summary is [phase2-summary.md](phase2-summary.md).
**No engine change, no new crate.**

## Step 1: `main` merged in

`origin/main` (PR #105 agent export/import with its engine commands, PR #106 the Electron
data export) merged into `feat/app-rs-p2-m8` with a merge commit (ad30b73). Conflicts:

- `docs/rewrite/PLAN.md`, `FEATURES.md`: kept the p2 versions (they already list
  AGENT-001…AGENT-010 and the D18 / D21 counts: 315 IDs, 287 to port, 28 dropped; Phase 2 104).
  `ACCEPTANCE.md` merged on its own.
- `docs/rewrite/ELECTRON-DATA.md`: kept the p2 row for view prefs (pins / unread unioned, D16).
- `tests/unit/inputs.mjs`, `subjects.mjs`: every fixture from both sides (`agent-transfer.json`
  added; `electron-export.json` once — the same change as 9ac1c9c on both sides).
- `src/`: 9ac1c9c's files were identical; nothing to resolve.

After the merge `npm test` (956 unit + 84 engine), the engine build (id **1e41e85e**, the same
as `main`'s) and `cargo test --workspace` passed before any P2-M8 work.

## What was built

- **`studio_core::transfer`** — port of `agent-transfer.ts` (folder rows, flags, blockers,
  import options, copy targets, busy check; JavaScript `trim` / `toLowerCase`) and of the
  dialogs' inline logic (`AgentTransferDialog.tsx`, `acp-ipc.ts`: the save dialog's file
  name, size label with JS `toFixed` ties, the "engine too old" error, Left out rows, titles,
  buttons and notes, the source line, the re-created character, the preview face, app data),
  the engine's reply types, and a base64 decoder (the encoder already existed).
- **Shared fixture** `agent-transfer.json` **23 → 54 cases**: the new ones transcribed in
  `tests/unit/agent-transfer.mjs` (real `hostLabel` / `toAnimal`), non-ASCII names and paths
  throughout (Vietnamese, ⌘, –, emoji, NBSP / BOM). `agents.json` +2 (`agentRowMenu`,
  `teamMenu`) and its session / gear menus follow Electron after #105 (Export agent… /
  Copy agent to host… on a front chat, Import Agent… in the gear).
- **`engine_client`** — `export_agent`, `read_transfer`, `close_transfer`, `begin_import`,
  `write_import`, `inspect_import`, `import_agent` (5-minute timeout for the three that walk a
  home), and `engine_client::transfer`: download in 1 MB chunks to `<file>.part`, renamed when
  complete (removed on error), upload, `stage` = upload + inspect + listAgents; the engine's
  transfer file is closed on every path.
- **The dialogs (`app/src/transfer.rs`)**:
  - *Export* from a not-running agent's right-click, a front chat's session menu ("Export
    agent…") and Agent settings' new "Move to another host" row: what moves, Include history
    (on), busy refusal, **gpui's native save dialog** (`prompt_for_new_path`, default
    `<name>.agent-studio-agent`), "Saved to <path> (<size>)", Left out (N).
  - *Import* from the gear ("Import Agent…") and the Team header's new "…" menu ("New
    agent…", "Import agent…"): **gpui's open dialog** (`prompt_for_paths`; Cancel closes),
    staged and previewed on the target host, face from the archive, source line, Import to,
    name (pre-filled "<name> (2)" with the note), Claude account (pre-selected by name, the
    note when missing), each folder "source → editable target" with remove / keep and the
    flag, Allow GitHub CLI, the what-moves / permissions note; blockers inline; Import → the
    character re-created from the archive's app data → "Imported" with Done / Open its chat.
  - *Copy to host* over `Hosts` (the engine connections the app has): busy check, export to a
    temp file (history always), then the import flow titled "Copy “<name>” to another host";
    "Copied" with "Delete the original on <host>" (unticked) → the usual delete confirmation.
    Staged copies on every host and the temp file are dropped when the dialog closes.
  - Errors (engine and file) show in the dialog's red line; an engine without the transfer
    commands shows "This host's Agent Studio engine is too old to move agents. Reconnect it to
    update the engine." (Electron's text).
- **Contract test** `engine_client/tests/transfer_contract.rs` (sandboxed daemon, fake
  adapter): a Vietnamese / emoji agent with a face and two folders exported to a non-ASCII
  path, staged (suggested "(2)", the gone folder flagged), **imported as a new agent and
  compared** (ROLE.md, MEMORY.md, state/, CLAUDE.md identical; repos/ and .env left behind;
  fresh settings.json; original untouched; its chat opens), again without history; the errors
  (unknown agent, not an archive, missing file, bogus tokens, busy, unknown command). The
  merged `tests/engine/transfer.contract.test.mjs` covers the archive rules in depth.
- **Probe** `AGENT_STUDIO_PROBE=transfer` (53 checks). The native file dialogs can't be
  driven, so the probe hands the dialogs a path; a probe-only `copy_to_self` lets Copy run
  against the one sandboxed daemon.

## Per ID

| ID | Result | Notes |
|---|---|---|
| AGENT-008 Export an agent | ✅ | All three entry points; history toggle (real clicks); file streamed into the sandbox, gzip of the reported size, no `.part` left; "Saved to … (5.6 KB)"; Left out (real click); busy: "Mia is busy (its chat …)" and Export… disabled; Escape / Done close. A remote agent's export waits for SSH (Phase 3) — the code path is the same (`Hosts`). Probe + contract test. |
| AGENT-009 Import an agent | ◐ | Everything for **this computer** (probe: preview, flagged folder, edited target, removed with a real click, typed Vietnamese name, Import, face and role re-created, files compared, Open its chat; a non-archive file → "Not an Agent Studio agent file…"). Importing **onto an SSH host** needs SSH (Phase 3): the host field lists only "This computer". |
| AGENT-010 Copy to host | ◐ | Dialog and flow built over `Hosts` and run end to end in the probe (export to a temp file, stage, Copy, "Copied", Delete the original → the confirmation, temp file deleted, busy refusal). **Until Phase 3 there is no other host**: the menu items show disabled with "Remote hosts come with Phase 3", Agent settings' button too; opened anyway it says "There is no other host to copy it to. Connect an SSH host first." |
| ROSTER-007 (part) its menu | ✅ | Agent settings…, Export…, Copy to host… (disabled until Phase 3), —, Delete agent… (real right-click). |
| *(SESS-006, NAV-004)* | ✅ | Export agent… / Copy agent to host… on a front chat's menu; Import Agent… in the gear (fixture + probes agents / transfer). |

## Differences from Electron (need a yes/no)

*Accepted 2026-12-30 (PLAN §5 D23): 1, 2, 3 and 5.*

1. **Copy to host is disabled until Phase 3** (menu items with "Remote hosts come with
   Phase 3"; Agent settings' button greyed with the same tooltip). Electron shows it enabled
   and refuses inside the dialog. *Recommend: accept* — it says up front why.
2. **Import's account picker has no "Add account…"** (pick one of the target's accounts or
   your own login; add accounts from New agent / Agent settings). *Recommend: accept*; easy
   to add if you use it.
3. **The export time reads "exported 5m ago"** (relative) instead of the locale date and
   time (no time-zone crate). *Recommend: accept.*
4. **The Team header gets a "…" button** next to "+" (Electron's layout) — new in the Rust
   app's roster. (No decision needed; listed because the header changed.)
5. **The default save folder is your home folder** (gpui's save dialog needs a folder;
   Electron's opens at the last folder used). *Recommend: accept.*

## The installed engine

The packaged app talks to the **installed Electron app's engine** (PLAN §2.8). Export /
import work only if that engine has the transfer commands, i.e. the Electron app was built
from `main` at or after PR #105 (engine build **1e41e85e** or later). I did not inspect
`/Applications` (outside the folders this task may read). If the installed engine is older,
every transfer call answers "unknown command" and the dialogs show *"This host's Agent
Studio engine is too old to move agents. Reconnect it to update the engine."* — no crash
(the contract test checks this mapping on a real daemon). Fix: install an Electron build from
current `main`.

## What to test by hand

- Right-click a not-running agent → Export… → save to Downloads: the file appears, "Saved to"
  shows its size; open "Left out".
- Gear → Import Agent… (or Team "…" → Import agent…) → pick that file: "<name> (2)", folders
  listed; Import → the agent appears on the team with its face; Open its chat — no setup
  interview (it has a ROLE.md).
- Start a turn in an agent's chat and open Export: "<name> is busy (…)".
- Rename any file to `.agent-studio-agent` and import it: the red "Not an Agent Studio agent
  file…" line, nothing created.
- With the installed Electron app older than PR #105: the "too old" line.

## The probe stalls: found — macOS App Nap

The brief asked to find the cause if a probe hung again. It did: a transfer probe started
while `cargo test` and `npm test` ran sat for 23 minutes at **0 % CPU**, main thread idle
in the run loop, no probe output — not even its first check. `sample` showed nothing blocked;
the probe's own timers simply never fired. That is **App Nap**: macOS throttles the timers of
an app whose window isn't in front, and the probe's every step waits on a gpui timer. It
reproduced 2 / 2 times under the same load.

Fix (probe builds only): `host::awake::keep_awake` opts the process out of App Nap
(`NSProcessInfo beginActivityWithOptions: UserInitiated | LatencyCritical`) for as long as
the probe runs. The app itself is unchanged and naps like any other. `objc2-foundation` was
already a dependency (the dock badge) — only its `NSProcessInfo` binding is newly compiled,
no new crate. After the fix the probe never stalled again (5 runs under load). Two of
those runs then failed for a second, separate reason: under load the Vietnamese agent's export
(git commit + tar) took longer than the probe's 15 s wait, and a row check panicked on the
missing preview. The export / import waits are now up to 90 s and the checks can't panic:
transfer **2 / 2** and roster **2 / 2** under the same load.

P2-M7's roster hang looked different in its `sample` (the main thread drawing frames back to
back), so I can't prove it was the same thing; it has not come back in 2 runs under load since.

## Numbers

- **Release binary 37.35 MB** (P2-M7: 36.73 MB, **+0.62 MB**: the transfer dialogs and logic,
  base64 decode, three icons; no new crate). `Agent Studio GPUI.app` 37 MB at
  `app-rs/target/macos/Agent Studio GPUI.app`, ad-hoc signed.
- **Probes (debug build, sandbox):** composer 47, cards 32, media 15, m5 55, stress 19,
  roster 43, agents 68, tasks 28, board 75, accounts 76, theme 40, links 44, **transfer 53** —
  all pass. In the last full sweep (after the App Nap change; every probe ran ~1.5× slower
  than the sweep before, so something else was loading the machine) **stress failed once**
  (18/19: "drag past the edge selects (0 chars)", the run took 308 s instead of ~25 s); it
  passed 2 / 2 right after on its own, and in the earlier sweep. Not investigated further —
  watch it. **load** (release): 23 pass; replay app UI time 43 ms (budget 250), last byte →
  settled 208 ms (300; P2-M7 123 ms — a second build was running), UI behind ≤ 19 ms (250);
  snapshot 29 ms (150).
- Idle, release, the sandbox demo with its window focused: RSS ~116 MB, ~9.5 % of one core
  (the avatars move while sessions run; D12 measured 8.7 %; 0.3 % in the background).
- `cargo build`, `cargo test --workspace` (incl. the new `transfer_contract.rs`), `cargo
  clippy --workspace --all-targets -D warnings` with and without `--features screenshot`,
  `cargo fmt --check`: pass. Repo root: `npm ci` (root and `engine/`), `npm test` (989 unit +
  84 engine), engine build (1e41e85e), `npx tsc --noEmit -p tsconfig.web.json`,
  `electron-vite build`: pass.
- Fixtures: `agent-transfer.json` 54 cases (23 + 31), `agents.json` 46 (+2).

![Export from Bo's menu: what moves, Include history](p2-m8-export.png)

![Saved, with Left out open](p2-m8-export-saved.png)

![Busy: Export… disabled](p2-m8-export-busy.png)

![Import: face from the archive, "(2)", a flagged folder](p2-m8-import-form.png)

![Imported](p2-m8-imported.png)

![Not an agent archive](p2-m8-import-error.png)

![Copy to host (probe: this computer as the target)](p2-m8-copy.png)
