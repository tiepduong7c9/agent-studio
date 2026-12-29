# P2-M7 — ACCEPTANCE.md results (ticket patterns, capture badges, session links, git info)

Checked on 2026-12-29, macOS arm64, `--sandbox --demo` (fake Claude adapter, throwaway
daemon, the real-shape seed, plus a git repo the probe makes in the sandbox). Plan:
[PLAN.md §3, P2-M7](../../docs/rewrite/PLAN.md). **No engine change, no new crate.**

## Tags are dropped (D21)

The user decided on 2026-12-29 that tags leave the rewrite (they don't use them).
TAG-001…TAG-004 (tag a session, built-in tags, manage custom tags, tag display) and
THEME-004 (tag colour palette) are marked "DROPPED (not ported)" in FEATURES.md,
ACCEPTANCE.md and the PLAN phase map, like D18's. In the Rust app:

- no Tag ▸ in the session menu (it was hidden as "comes with P2-M7"; now gone from
  `studio_core::agents::session_menu` itself, so `session_menu_now` /
  `later_session_item` are gone too), no title-bar tag button, no gear "Tags" item;
- no tag icon on board cards and no board search by tag name (`studio_core::board`
  lost `TagDef`, `tags`, `session_tag`, `CardView.tag`);
- no tags store: the view prefs drop Electron's `sessionTag` on load, the Electron
  import doesn't read `agent-studio.tags` at all (`electron_data::KEYS` has 6 keys;
  `EXPORT_KEYS` still names the 7 Electron writes) — an old
  `agent-studio.tags.json` in the Rust data folder is left alone and never read;
- the JS transcriptions follow (tests/unit/board.mjs, agents.mjs; the view-prefs ops
  leave `sessionTag` out), so `board.json` / `agents.json` describe the Rust app.

**TAG-005 / TAG-006 don't depend on tags** — ticket patterns classify a session's
*links* (PR / ticket URLs), and capture badges are those classifications; nothing in
`capture-store.ts` / `session-links.ts` touches tags. Kept, as asked.

## What was built

- **`studio_core::links`** — port of `session-links.ts` + `capture-store.ts` and the
  inline logic of `SessionLinksButton.tsx`, `CaptureBadges`, `CapturePatternsDialog.tsx`
  and `useCaptureSync`: link extraction (streamed chunks of one speaker joined, prompts
  scanned whole, JS `\s` / `\b` exactly, trailing punctuation, fragments except hash
  routes, real hosts only — checked with the WHATWG parser of the `url` crate), the repo
  link (`repoWebUrl`), the dialog's rows and texts, the target menu, ticket patterns
  (`fancy-regex`, cached per source), `classifyUrl` / `extractCaptures`, the capture
  store (Electron's JSON shape, built-in always first, `setCaptures` / prune), pill
  badges (2 + "+N"), the regex hints.
- **`studio_core::git_info`** — `parseWorktreeInfo` (worktree.ts) and the worktree chip.
- **`host::git`** — `git rev-parse` worktree identity and `origin` / first-remote URL
  (local folders; never prompts). **`host::opener`** gained the browser list
  (`listBrowsers`: PATH, one per name) and "open in this browser".
- **The app (`links.rs`)** — the link button with its count before Pin (LINK-001), the
  Links dialog (LINK-002) with the repo first (LINK-005, GIT-012), the row menu on
  right-click or the chevron (LINK-003, BROW-003), the pill's badges (WIN-005), the board
  card's badges now clickable and its worktree chip (BOARD-005, GIT-011), capturing from
  the open thread when no turn runs (TAG-006; links rescanned at most once a second while
  a turn streams), the capture store saved to `agent-studio.captures.json` and pruned with
  the other per-session stores behind the prune gate (SESS-013 / PREF-004), the Ticket
  Patterns dialog from the gear (TAG-005; edits apply at once and re-classify the open
  thread), the Electron import merging patterns and captures instead of overwriting.
- **Shared fixtures** — new `session-links.json` (40 cases, `tests/unit/session-links.mjs`:
  the real `session-links.ts`, `capture-store.ts` and `worktree.ts` plus the transcribed
  inline logic; non-ASCII throughout: Vietnamese, ⌘, –, emoji, IDN hosts, NBSP / BOM / NEL)
  and 8 `parseWorktreeInfo` cases in `git-parse.json`. All pass in JS and in Rust
  (`core/tests/links.rs`) — the Rust port passed every case on its first run.
- **Probe** `AGENT_STUDIO_PROBE=links` (44 checks): a git repo `dự-án-links` with an
  `origin` on GitHub and a linked worktree on `feat/sửa-lỗi–🚀`, made in the sandbox.

No engine call is new (git runs locally), so no engine contract test was added.

## Per ID

| ID | Result | Notes |
|---|---|---|
| TAG-005 Ticket patterns dialog | ✅ | Gear → Ticket Patterns: the locked built-in "GitHub PR" (fields disabled, lock, no remove), "+ Add pattern" (name '', Ticket, regex '', `$1`, name focused), name / kind / label / regex edited inline and applied at once, "Invalid regular expression." / the capture-group warning, trash removes, Escape / backdrop / Done close. Kind is a PR / Ticket segmented toggle (Electron: a select). Probe (real clicks, typed text). |
| TAG-006 Capture badges | ✅ | Classified when no turn runs, deduped by pattern + id, persisted per session (a restart shows them from the file), recomputed when patterns change; pill (2 + "+N" with the rest in its tooltip), board cards (fit, then "+N"), switcher and board search; a click opens the URL in a new browser window without opening the card / switcher. Probe. |
| LINK-001 Session links button | ✅ | Before Pin; badge = number of distinct links (repo included), tooltip "Session links (N)"; toggles the dialog. Probe (real click). |
| LINK-002 Links dialog | ✅ | "Links N", repo first, You / Claude / Repo badges with their tooltips, host without `www.` + dimmed path, row click opens a new window and closes, "No links in this session yet", Escape / × / backdrop close. Probe. |
| LINK-003 Open a link elsewhere | ◐ | Right-click or the chevron: Open in app, Open in new window, Open in system default + each detected browser, Copy link. "Open in app" uses the system browser until Phase 5 (PLAN §4.1, D1 — no in-app browser yet). Browser detection is Electron's (PATH, Linux names): on macOS usually only "System default" shows. |
| LINK-004 Link extraction rules | ✅ | Fixture (8 extraction, 6 classify, 3 capture cases) + probe. |
| LINK-005 Repository link | ✅ | `origin` (else the first remote) → browsable https, listed first, a chat copy not repeated; fetched once per folder per run. Local sessions only until SSH (Phase 3). |
| GIT-011 Branch / worktree info | ◐ | `git rev-parse` per local session folder, probed when the board opens and every 60 s while it stays open, pruned with the sessions; the card's "(⑂ repo)" chip for linked worktrees with Electron's tooltip. Remote hosts: Phase 3. (Electron's legacy sidebar rows also showed it — that sidebar is dropped, ROSTER-015.) |
| GIT-012 Remote URL | ✅ (local) | Feeds LINK-005. Remote hosts: Phase 3. |
| SESS-006 (part) the finished menu | ✅ | The menu is complete: Electron's items minus Tag ▸ (D21). Probe (agents, links). |
| *(WIN-005, Phase 1 partial)* | ✅ | The pill's capture badges were the last missing part. |
| *(WIN-006, Phase 1 partial)* | ◐ | Links button ✅, Pin ✅, tag button dropped (D21); Maximize waits for editor panels (Phase 4). |
| *(BROW-003, Phase 1 partial)* | ✅ | The browser picker in the links menu (detection as Electron's). |
| TAG-001…004, THEME-004 | dropped | D21. |

## Differences from Electron (need a yes/no)

1. **Links are rescanned at most once a second while a turn streams.** Electron rescans
   the whole thread on every streamed chunk (its memo keys on the events array, which
   changes per chunk); the Rust app does it at most once a second during a turn and once
   when it ends — the count on the button may lag a second mid-turn. *Recommend: accept*
   (no O(n²) work on long turns; captures were already turn-end only in Electron).
2. **The Electron import merges ticket patterns and captures** instead of copying the
   file: Electron's patterns replace the same id and new ones are added (as characters
   are); a session's captures come from Electron only if the Rust app has none for it.
   So a pattern deleted in the Rust app comes back on the next import while Electron
   still has it (as with characters, D14 (4)). *Recommend: accept.*
3. **Patterns are regexes in `fancy-regex`'s dialect, not JavaScript's.** The same for
   everything a ticket pattern normally uses (classes, groups, `(?:…)`, `(?<name>…)`,
   lookaround, anchors); differences at the edges: `\d` / `\w` also match non-ASCII digits
   / letters, a few JS-only escapes are errors (they show "Invalid regular expression.").
   *Recommend: accept.*
4. **Kind is a PR / Ticket toggle**, not a select. *Recommend: accept.*
5. **Browser detection stays Electron's (Linux binaries on PATH)**, so macOS usually lists
   only "System default". *Recommend: accept for now; macOS app detection (`open -a`)
   is small if you want it — say so.*
6. **Git info is probed when the board opens** (then every minute while it is open), not
   per mounted row; the result is the same, the board is the only place it shows.
   *Recommend: accept.*
7. **Escape in the dialogs** goes through the app's dialog key context (`DialogCancel`)
   as well as the text field's Escape — same behaviour as Electron. (No decision needed.)

## What to test by hand

- In a real session, have Claude mention a GitHub PR and a ticket URL; after the turn the
  pill shows the badges; click one → a new browser window. Restart the app without
  opening the session: the board card still shows them.
- Gear → Ticket Patterns: add a Jira-style pattern for your tracker, check the hints,
  Done; the open session gains its ticket badge; quit and relaunch — the pattern stays.
- The link button: count, the dialog, the repo row first for a repo with `origin`,
  right-click a row → Copy link / Open in system default.
- Open the board with an agent task in a worktree: the card shows "(⑂ repo)" and the
  tooltip names the branch.
- With Electron's data imported: patterns you made there show up in Ticket Patterns.

## Numbers

- **Release binary 36.73 MB** (P2-M6: 36.29 MB, **+0.44 MB**: `url` and `fancy-regex` were already in the binary through gpui / syntect, now also used by `studio_core`; the new module and dialogs). `Agent Studio GPUI.app` 36.6 MB on disk, ad-hoc signed.
- **Probes (debug build, sandbox):** composer 47, cards 32, media 15, m5 55, stress 19, roster 43, agents 68, tasks 28, board 75, accounts 76, theme 40, **links 44** — all pass. **load** (release): 23 pass; replay app UI time 43 ms (budget 250; P2-M6 42–43), last byte → settled 123 ms (300), UI behind ≤ 18 ms (250); snapshot 26 ms (150).
- **The link scan** is coalesced off the event path (200 ms after a change, at most once a second while a turn streams): the first build scanned per event batch and pushed the replay's app time to 52 ms ("other" 1 → 16 ms); now one scan follows the replay, 1.5–6 ms for 4,605 events / 20 MB (`AGENT_STUDIO_DEBUG=1` logs `[links] scan …`).
- **Two probe failures, causes:** (1) *cards* "no live thought once idle" — the reply lands before the idle status (the fake adapter reports idle ~20 ms after its last chunk) and the check ran at once; it now waits (`until`), 32/32 twice. (2) *roster* hung once (no progress for 3+ min, main thread in back-to-back frame rendering per `sample`) while `npm test` and `electron-vite build` ran at the same time; **not reproduced** in two more runs, one of them with all 8 cores busy. Not explained yet — no retry added; watch for it.
- `cargo build`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -D warnings` with and without `--features screenshot`, `cargo fmt --check`: pass. Repo root: `npm test` (874 unit + 59 engine), `npx tsc --noEmit -p tsconfig.web.json`, `electron-vite build`: pass.
- Fixtures: `session-links.json` 40 cases (new), `git-parse.json` +8, `board.json` 18 (the tag-search case removed), `agents.json` (no Tag / Tags items).

![Links dialog: the repo first, You / Repo badges, host and dimmed path; the pill's #104 #105 +1](p2-m7-links-dialog.png)

![A row's menu: Open in app, Open in new window, Open in system default, Copy link](p2-m7-link-menu.png)

![Ticket Patterns: the locked GitHub PR, a Jira pattern being typed](p2-m7-patterns.png)

![Board card with PR and ticket badges](p2-m7-board-badges.png)

![Board card of a linked worktree: (⑂ dự-án-links)](p2-m7-board-worktree.png)
