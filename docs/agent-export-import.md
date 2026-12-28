# Moving agents between hosts: export, import, copy

Design note for AGENT-008 (Export), AGENT-009 (Import) and AGENT-010 (Copy to
host). See `docs/rewrite/FEATURES.md` for the UI details and
`docs/rewrite/ENGINE-PROTOCOL.md` §3.3 for the engine commands.

## 1. What an agent is made of (findings)

An agent belongs to **one host's engine**. Nothing about it is shared between
hosts except what the app keeps locally.

| Part | Where | Notes |
|---|---|---|
| Metadata | `~/.agent-studio/agents/<id>/agent.json` on its host | `id` (`<slug>-<6 random>`), `name`, `role` (one line from creation), `createdAt`, `frontSid`, `allowedFolders` (absolute paths on that host, must exist), `allowGh`, `accountId`. `setupDone` is derived: ROLE.md is non-empty. `openTasks` is derived from `tasks.json`. (`engine/src/acp/agents.ts`) |
| Claude account | `~/.agent-studio/accounts/<id>/` on its host | `accountId` points at one of **that host's** accounts (a `CLAUDE_CONFIG_DIR` each, `engine/src/acp/accounts.ts`); null = the host user's own login. Account ids mean nothing on another host. |
| Role, memory, state | `ROLE.md`, `MEMORY.md`, `state/` in the home | ROLE.md is written by the setup interview; MEMORY.md and state/ by the agent itself. |
| Instructions | `CLAUDE.md` in the home | written once by `ensureHome` (`homeInstructions()`), the user may edit it. |
| Permissions | `.claude/settings.json` (+ optional `settings.local.json`) | written/updated by `ensureHomeSettings` (`engine/src/acp/agent-home.ts`): `blockWritesOutsideWorkingDirectories`, self-edit denies, credential Read denies; the user may add rules. The gh deny is added per session, never written. |
| Settings marker | `.claude/agent-studio.json` | `{ settingsVersion }` for one-time migrations. |
| Skills | `.claude/skills/` in the home | front chat loads them as project skills; tasks through a per-agent plugin in `~/.agent-studio/agent-plugins/<id>/` (outside the home, a symlink to the skills folder). |
| History | the home is a git repo | `git init` at creation, committed after each front-chat turn ("After a turn in …"); `.gitignore` = `repos/ work/`. |
| Clones | `repos/` in the home | URLs given to `start_task` are cloned here. |
| Tasks | `tasks.json` + `work/<task>/` worktrees | worktrees of clones in `repos/` or of repos in allowed folders. |
| Front chat and task sessions | `~/.agent-studio/sessions.json` on its host | SessionMeta with `agentId` / `agentTask`. Transcripts are Claude's `.jsonl` files in the account's config dir (`<config>/projects/<cwd>/`), **not** in the home. |
| Character (face) | **app-side**, this machine's localStorage `agent-studio.characters` | `{ name, role, look, agent: { id, host } }` (`src/renderer/src/characters-store.ts`). Another machine running Agent Studio doesn't see it. |
| Schedule | not a field | an agent's schedule is text in ROLE.md (the setup interview asks); loops/scheduled jobs are per session (`SessionMeta.schedule`). |

**Remote hosts.** The app talks to every host's engine with the same
`sessionManager` channel; for SSH it runs over an SSH-forwarded stream
(`src/main/ssh-engine.ts`, `connectOverStream`). `src/main/acp-ipc.ts` keeps one
connection per host key (`local` / `ssh:<user@host>`). So anything the engine
can do on its own host works the same remotely; files only need to travel
through the channel.

**Deletion (PR #83) for reference.** `deleteAgent` kills the agent's sessions,
renames the home to `agents/.trash/<id>-<ms>` (worktrees go along) and runs
`git worktree prune` in outside repos its tasks used; the app then removes the
agent's characters (`DeleteAgentDialog`). Copy reuses that dialog for "Delete
the original".

## 2. The archive (`.agent-studio-agent`)

A gzipped tar, written and read by a small built-in tar module
(`engine/src/acp/tar.ts`: ustar + pax `path` records). **No new dependency**:
nothing in `package.json` or `engine/` handled zip/tar, and Node has zlib.

```
manifest.json
home/ROLE.md, home/MEMORY.md, home/CLAUDE.md, home/.gitignore, home/state/…, home/.claude/skills/…
home/.git/…            only with "Include history"
```

`manifest.json` (format 1, `engine/src/acp/agent-archive.ts`):
`format`, `version`, `exportedAt`, `engineVersion` (ENGINE_ID), `source`
(`hostname`, app `label`, `home`), `includesHistory`, `agent` (`id`, `name`,
`role`, `createdAt`, `allowedFolders`, `allowGh`, `accountId`, `accountName`,
`setupDone`), `permissions` (the home's own `ask` and `deny` rules only),
`app` (opaque, ≤ 16 KB: `{ character: { name, role, look } }`).

Left out (`skipReason`, applied on export **and** again on import):

- `repos/` (cloned again on the first task), `work/` (task worktrees),
  `tasks.json` (tasks stay on the source host), `agent.json` (→ manifest);
- `.claude/settings.json`, `.claude/settings.local.json`,
  `.claude/agent-studio.json` (made fresh on the target, see §3);
- `node_modules`, `.cache`, `__pycache__`, `.venv`, `.DS_Store`, … anywhere;
- credential-looking files outside `.git`: `.env`/`.env.*` (not
  `.env.example`), `*.pem`, `*.key`, `*.p12`, `*.pfx`, `id_rsa`/`id_ed25519`/…,
  `.netrc`, `.npmrc`, `.pypirc`, `.git-credentials`, `credentials.json`;
- symlinks and special files (listed as skipped);
- in `.git`: `hooks/`, `config`, `worktrees/`, lock files — hooks and config
  could run code on the target's next commit (`core.hooksPath`,
  `core.fsmonitor`, …).

Known limit: with history, files that were *committed* earlier stay in the git
objects even if now excluded. Agents are told not to keep secrets in their
home; "Include history" off avoids it entirely.

## 3. Import rules

- Always a **new agent id** (`newAgentId(name)`), built in
  `agents/.import-<id>/` and renamed into place at the end; on any error the
  staging folder is removed. Never overwrites.
- The name must not be taken on the target (case-insensitive); the preview
  offers `<name> (2)`, `(3)`, …
- Allowed folders are given by the importer (remapped in the dialog) and
  checked like `updateAgent` (must exist, not `/` or `$HOME`).
- The account is one of the target's accounts (preview pre-selects the one with
  the same *name* as the source's), or the host user's login.
- Permissions are regenerated: `ensureHomeSettings` writes a fresh
  `settings.json` exactly as for a new agent (write block, self-edit and
  credential denies, marker file), then only the source's `ask`/`deny` rules
  are added — they can only tighten. `allow` rules, `settings.local.json`,
  `defaultMode` etc. are never imported. `CLAUDE.md` comes from the archive
  (written fresh if missing), like ROLE.md.
- `git init` (re-creates `.git/config` and sample hooks; keeps imported history)
  and a commit "Import from <source> (agent <old id>)". Without history it is
  the first commit.
- No front chat is started by the engine; the app's "Open its chat" calls
  `openAgent`. With a ROLE.md there is no setup interview.
- `agent.json` gets `importedFrom: { host, id, exportedAt, importedAt }`.

Validation (`readArchive`, `checkArchivePath`, `parseManifest`) refuses: not
gzip, corrupt tar (checksums), more than 512 MB unpacked or 200 000 entries,
paths that are absolute / have a drive letter / backslash / `.` or `..`
segments / control characters / are outside `home/`, symlinks, hard links,
any other entry type, duplicates, a missing manifest, another `format`, or a
`version` newer than the engine understands. Files are written with `wx` and
mode 0644/0755 only.

## 4. Transport

The engine of the agent's host writes the archive to
`~/.agent-studio/transfers/<token>.tgz`; the app reads it out in 1 MB base64
chunks (`readTransfer`) and saves it (Export) or writes it into the target
host's engine (`beginImport` / `writeImport`), which previews
(`inspectImport`) and imports (`importAgent`). `closeTransfer` deletes; files
older than 6 h are swept. Base64 strings (not raw buffers) because the IPC
layer only passes top-level buffers as binary.

Copy = export from the source host into a temp file on this machine (deleted
when the dialog closes), then the import flow against the chosen target. The
temp file avoids holding the archive in memory and lets the user switch
target hosts without exporting again.

Busy rule: `exportAgent` refuses while any session of the agent is mid-turn or
waiting on the user (front chat or task); the app checks the same first
(`busyReason`) for a clearer message. Idle open tasks don't block, but they and
their worktrees stay on the source host.

## 5. Not moved

Session transcripts (chat history), open tasks and their worktrees, clones,
the source's account login, the gh login, the skills plugin folder (made again
on the first task), and characters on other machines' Agent Studio.

## 6. Rewrite (GPUI) port

New IDs AGENT-008…AGENT-010 are in FEATURES.md / ACCEPTANCE.md. The pure
dialog logic has a shared fixture (`docs/rewrite/fixtures/agent-transfer.json`).
`docs/rewrite/PLAN.md` is not on `main` (it lives on `docs/rewrite-plan`);
when that branch is merged, its §7 map and Phase 2 IDs list need
`AGENT-001…AGENT-010` instead of `AGENT-001…AGENT-007`, and the Counts line
`P2` raised by 3, or `tests/unit/docs.test.mjs` there will fail.
