# Engine protocol — what a client of the Agent Studio engine must implement

The desktop app never runs Claude itself. Every session lives in an **engine
daemon** (the Node package in `engine/`), one per host: a local one for this
machine and one per SSH host. The app is a client of those daemons. A Rust app
keeps the engine as is and must speak exactly this protocol.

Derived from: `engine/src/{constants,cli,ensure-daemon,daemon-core,daemon-procs,net,connect-socket}.ts`,
`engine/src/channels/{session-manager,ping}.ts`, `engine/src/acp/*`,
`engine/src/vendor/vs/base/parts/ipc/{common/ipc.ts,common/ipc.net.ts}`,
`engine/src/studio-mcp.ts`, and on the app side `src/main/{engine,ssh-engine,ssh-provision,acp-ipc,studio-tools}.ts`.

Proven by: `tests/engine/*.test.mjs` — the contract tests drive a real daemon
over its socket with a from-scratch client (`tests/engine/wire.mjs`, ~200 lines,
no engine code imported). Port that file first; then port the tests.

Contents
1. Transport: finding/starting the daemon, locally and over SSH
2. Wire format (framing, value encoding, IPC messages)
3. Channels and commands (`sessionManager`, `ping`)
4. Events (`onDidChangeSessions`, `onSessionEvent`, `onStudioRequest`)
5. Session event stream: event types, seq/dedupe, snapshot replay
6. Data shapes
7. The agent-studio MCP relay (studio tools the app must answer)
8. Agent task tools (answered by the engine; for reference)
9. Errors, edge cases and client obligations
10. Files on disk the engine owns

---

## 1. Transport

### 1.1 Identity: ENGINE_ID

`ENGINE_ID = "<VERSION>+<BUILD_ID>"`, e.g. `0.5.13+a2c19be3`. `VERSION` is in
`engine/src/constants.ts`; `BUILD_ID` is an 8-hex content hash of the engine's
sources, lockfile and build scripts (`engine/esbuild.mjs`), so *any* engine
change is a new identity (`dev` when run unbundled). It keys:

- the daemon socket name (so a changed engine gets a fresh daemon),
- the remote install dir `~/.agent-studio-server/<ENGINE_ID>/`,
- the provisioning check (`cli.js version` prints it).

The Rust app ships an engine build (`engine/dist`, `engine/dist-pack/engine.tgz`,
`engine/node_modules`) and must know its ENGINE_ID. Today it reads it from
`dist/client.js` (`export ENGINE_ID`); a Rust client can run
`node engine/dist/cli.js version` once, or read it from a build-time file.

### 1.2 Socket path

```
scope = sha256(STATE_DIR).hex[0..8]          STATE_DIR = $HOME/.agent-studio
ver   = sha256(ENGINE_ID).hex[0..8]
posix:   $XDG_RUNTIME_DIR/agent-studio-<scope>-<ver>-daemon.sock   (Linux, when XDG_RUNTIME_DIR is set and VSCODE_PORTABLE isn't)
         $STATE_DIR/agent-studio-<scope>-<ver>-daemon.sock          (macOS, or no XDG_RUNTIME_DIR)
windows: \\.\pipe\agent-studio-<scope>-<ver>-daemon-sock
```

Don't compute it yourself if you can avoid it: `cli.js connect-info` prints it.

### 1.3 Local engine (this machine)

Today (`src/main/engine.ts`): the app imports `engine/dist/client.js` and calls
`ensureDaemon({ studioMcp: true })`, then connects to `SOCKET_PATH`.

A Rust client should do the equivalent without importing JS:

1. Run `"<node>" "<engine>/dist/cli.js" connect-info` with
   `AGENT_STUDIO_MCP=1` in the environment (see below). It ensures the daemon
   and prints one JSON line: `{"socket":"<path>","version":"<ENGINE_ID>"}`.
   Take the last stdout line starting with `{`.
   - `<node>`: the packaged app currently runs Electron as Node
     (`ELECTRON_RUN_AS_NODE=1`). A Rust app must bundle or locate a Node ≥ 18.
2. Connect a Unix socket (named pipe on Windows) to `socket` and run the
   handshake (§2.3).

What `ensureDaemon` does (so the behaviour is preserved):
- If the socket accepts a connection → done.
- Else retire other engine daemons **of the same state dir** (`retirePreviousDaemons`):
  the pid in `~/.agent-studio/daemon.pid` if it is an engine daemon, plus any
  process whose command line matches `…/dist/daemon.js` / `…/dist/cli.js daemon`
  under `~/.agent-studio-server/<id>/`, `…/Resources/engine/dist`, or its own
  dist folder, with a different (or missing) `--engine-id=`. SIGTERM, then
  SIGKILL after 5 s. Daemons of another state dir are never touched.
- Spawn `node dist/daemon.js --engine-id=<ENGINE_ID> --state-dir=<STATE_DIR>`
  **detached** (it outlives the app; sessions survive an app restart), stdout+stderr
  appended to `~/.agent-studio/logs/engine.log` (rotated at 10 MB at spawn, capped
  at 20 MB while running), env `ELECTRON_RUN_AS_NODE=1` plus `AGENT_STUDIO_MCP=1`
  when `studioMcp` is set.
- Poll the socket every 100 ms, up to 4 s; else error
  `agent-studio engine daemon did not come up within 4s`.

`AGENT_STUDIO_MCP=1` matters: only a daemon started with it gives the
*controller* session the `agent-studio` MCP server (§7). Only the local engine
sets it; remote engines don't.

### 1.4 Remote engine (SSH)

`src/main/ssh-engine.ts` + `ssh-provision.ts`, VS Code Remote-SSH style. Over one
ssh2 connection:

1. **Find Node** on the remote with a login-shell probe (`command -v node`, then
   nvm, fnm, `/usr/local/bin`, `/opt/homebrew/bin`, `/usr/bin`, `~/.local/bin`,
   nvm/fnm version dirs). Prints `<abs path>\t<version>`; need major ≥ 18, else
   errors: *"Agent Studio engine requires Node.js (>=18) on the remote host…"* /
   *"Remote Node.js is too old (vX); need >=18."*
2. **Provision** into `~/.agent-studio-server/<ENGINE_ID>/` (relative to remote
   home): run `<node> <dir>/dist/cli.js version 2>/dev/null || true`; if the last
   non-empty stdout line ≠ ENGINE_ID, `mkdir -p`, SFTP-upload
   `engine/dist-pack/engine.tgz` to `<dir>/engine.tgz`, `tar xzf` + `rm`, verify
   `version` again (error *"Engine provisioning verification failed (got 'x')."*).
3. **Native Claude binary** for the remote's own OS/arch (always run; cheap when
   already right): the tarball excludes `@anthropic-ai/claude-agent-sdk-<os>-<arch>`;
   a shell script `npm pack`s the matching package (glibc vs musl detected) into
   a shared cache `~/.agent-studio-server/natives/<pkg>-<ver>/` and symlinks it into
   the engine's `node_modules`. Needs `npm` on the remote. Script verbatim in
   `ssh-provision.ts` (`nativeScript`).
4. **connect-info**: `<node> <dir>/dist/cli.js connect-info` → last `{…}` line
   `{socket, version}`. Non-zero exit → *"Remote engine connect-info failed: …"*.
5. **Prune** older installs under `~/.agent-studio-server/` (keep current and
   `natives/`, keep any dir still named on a running process's command line).
   Best effort, after connect-info.
6. **Forward**: open an OpenSSH `direct-streamlocal@openssh.com` channel to the
   remote `socket` (ssh2 `openssh_forwardOutStreamLocal`). Error if the server
   lacks it: *"The SSH server does not support Unix-socket forwarding (streamlocal)."*
7. Run the IPC handshake (§2.3) over that channel stream — identical to local.

The remote daemon persists, so a dropped SSH connection reconnects to the same
live sessions.

### 1.5 Connection lifecycle the app implements (`src/main/acp-ipc.ts`)

- One connection per host key: `local` or `ssh:<host>`.
- On connect: subscribe `onDidChangeSessions` and `onStudioRequest`, call
  `list`, re-subscribe `onSessionEvent` for every session the UI is attached to
  and push a fresh `snapshot` to the UI (a *resync*), then report the host
  connected.
- Watch the stream for `close`/`error` → mark disconnected, drop the cached
  connection, reconnect with backoff `500, 1000, 2000, 4000, 8000, 8000…` ms
  (+0–400 ms jitter), at most 10 attempts, then report *permanent* failure.
- The session list shown is the union of all hosts' lists, each item decorated
  with `host: null | "<ssh host>"`; session-scoped calls are routed to the host
  that owns the sid.

---

## 2. Wire format

The transport is VS Code's IPC (`vs/base/parts/ipc`), vendored verbatim under
`engine/src/vendor/`. Only the plain `Protocol` is used (not
`PersistentProtocol`: no acks, keep-alives or reconnection at this layer).

### 2.1 Framing

Every message on the stream is a frame:

```
offset 0  u8      type     1 = Regular (the only type sent/accepted for IPC)
offset 1  u32 BE  id       0 (unused)
offset 5  u32 BE  ack      0 (unused)
offset 9  u32 BE  length   byte length of the body
offset 13 body
```

Frames of any other type are ignored. Writes may be coalesced: several frames
can arrive in one read, and one frame can span reads.

### 2.2 Values

A body is a sequence of tagged values:

| tag | type | encoding after the tag |
|---|---|---|
| 0 | Undefined | nothing |
| 1 | String | VQL byte length, UTF-8 bytes |
| 2 | Buffer | VQL length, raw bytes |
| 3 | VSBuffer | VQL length, raw bytes (decode like Buffer) |
| 4 | Array | VQL element count, then each element as a value |
| 5 | Object | VQL byte length, UTF-8 JSON text |
| 6 | Int | VQL of the value |

- **VQL**: 7 bits per byte, least-significant group first, high bit = more.
  Encoded from the 32-bit value with unsigned shifts, so a negative int is 5
  bytes of its two's complement; decode into u32 and reinterpret as i32.
- A JS number goes as **Int only if it is a signed 32-bit integer**; any other
  number (floats, ≥ 2³¹), `null`, booleans and objects go as **Object (JSON)**.
  So a Rust decoder must accept *either* tag wherever a number is expected, and
  must not assume `null` is tag 0 (tag 0 is `undefined`, i.e. "absent").
- Exact byte fixtures: `docs/rewrite/fixtures/wire-values.json`.

### 2.3 IPC messages

**Handshake.** After connecting, the client sends one frame whose body is a
single value: its context string (any id, e.g. `agent-studio-main`,
`agent-studio-ssh-<host>`). No body value follows it. The server then sends
`Initialize`. The client must not send requests before receiving it (the JS
client queues them).

Every later frame body is exactly two values: **header** (an Array) then **body**.

Client → server (requests):

| header | body | meaning |
|---|---|---|
| `[100, id, channel, command]` | arg | call (request/response) |
| `[101, id]` | undefined | cancel call `id` (accepted; the engine ignores cancellation) |
| `[102, id, channel, event]` | arg | subscribe to an event |
| `[103, id]` | undefined | unsubscribe `id` |

Server → client (responses):

| header | body | meaning |
|---|---|---|
| `[200]` | undefined | Initialize (once, after the handshake) |
| `[201, id]` | result | call succeeded |
| `[202, id]` | `{message, name, stack: string[] \| undefined}` | call failed with an Error |
| `[203, id]` | any | call failed with a non-Error value |
| `[204, id]` | event data | an event fired on subscription `id` |

- `id` is chosen by the client: one counter shared by calls and subscriptions,
  starting at 0. Responses can come in any order; many calls may be in flight.
- The JS client also runs a channel *server* on its side of the socket and so
  sends its own `[200]` to the daemon; the daemon never calls the client, so a
  Rust client doesn't need to.
- A call to an unregistered channel waits 1 s, then fails with `[202]`
  `{name:"Unknown channel", message:"Channel name '<c>' timed out after 1000ms"}`.
  Subscriptions to an unknown channel simply never fire.
- Undefined results come back as tag 0 (the client sees "no value").

---

## 3. Channels and commands

Two channels: `ping` (smoke) and `sessionManager` (everything). Calls below show
`command(arg) → result`. "sid" = Agent Studio session id (8 chars, nanoid);
"acpSessionId" = Claude's conversation id (UUID). Unknown command on either
channel → `[202]` with message `"sessionManager channel: unknown command '<cmd>'"`
(or `"ping channel: unknown command '<cmd>'"`). Engines older than a feature
reject its commands this way; the app maps that to "this host's engine is too
old, reconnect to update it" (§9).

### 3.1 `ping`

| command | arg | result |
|---|---|---|
| `ping` | — | `"pong"` |
| `echo` | any | the arg, unchanged |

### 3.2 `sessionManager` — sessions

| command | arg | result | notes |
|---|---|---|---|
| `list` | — | `SessionMeta[]` | agent sessions get `accountId` filled from their agent |
| `create` | `{cwd, name?, agentId?, agentTask?}` | `SessionMeta` | starts the adapter asynchronously; `~` in cwd expands; no name → random `adjective-animal` (suffixed with 4 id chars if taken), `titleLocked:false`; with name → `titleLocked:true`. `agentId/agentTask` are internal (createAgent/start_task) |
| `snapshot` | sid | `AcpSnapshot \| null` | null for unknown sid. **Resumes a suspended session** (spawns its adapter) and sets `lastAttachedAt` |
| `prompt` | `{sid, blocks}` | undefined | blocks = ACP `ContentBlock[]` (`{type:'text',text}`, `{type:'image',mimeType,data}`, …). Resumes a suspended session. Fire-and-forget: outcome arrives as events |
| `cancel` | sid | undefined | cancels the running turn; open permission/elicitation prompts are answered as cancelled. No-op on a suspended session |
| `permissionResponse` | `{sid, requestId, optionId \| null}` | undefined | null = cancelled. Unknown requestId ignored |
| `elicitationResponse` | `{sid, requestId, response}` | undefined | response = ACP `CreateElicitationResponse` `{action:'accept',content}` / `{action:'decline'}` / `{action:'cancel'}`; anything without `action` = cancel |
| `setMode` | `{sid, modeId}` | undefined | emits `acp_mode`; for an agent session also sets `modeChosen` (it stops starting in auto) |
| `setModel` | `{sid, modelId}` | undefined | emits `acp_model`, `acp_effort`, and a stored `acp_notice` "Switched to <name>" if it changed |
| `setEffort` | `{sid, effortId}` | undefined | emits `acp_effort` and `acp_notice` "Effort set to <name>" |
| `listConversations` | sid | `AcpConversation[]` | the Claude transcripts for the session's cwd (in its account's config dir), newest first; title = Claude's ai-title, else first human prompt (≤80 chars), else `/command args`; `[]` for unknown sid |
| `newConversation` | sid | undefined | new Claude conversation in the same session: emits `acp_reset` with the new acpSessionId; history cleared, seq restarts at 0 |
| `resumeConversation` | `{sid, sessionId}` | undefined | switch to another conversation: `acp_reset`, then the adapter replays it as `acp_update`s |
| `rename` | `{sid, name}` | `SessionMeta \| null` | sets `titleLocked:true` |
| `regenerateTitle` | sid | `SessionMeta \| null` | asks Claude (out of band, subscription OAuth) for a title; null if no credentials/empty/failed |
| `kill` | sid | boolean | ends the session (adapter killed, removed from list). false if unknown |
| `restart` | sid | boolean | respawns the adapter and reloads the conversation; seq continues from the old adapter's. **The client must re-subscribe `onSessionEvent`** (old subscription goes deaf) and re-fetch `snapshot` |
| `setController` | sid \| null | `string[]` | the one *controller* session (gets the agent-studio MCP tools); returns ids whose role changed. Unknown sid → error `Unknown session <sid>`. The app restarts the live ones it returns, and only allows local sessions |
| `listProjects` | — | `ProjectConversations[]` | every project under `~/.claude/projects` with its conversations (host-wide, independent of sessions) |
| `getUsage` | accountId? | `AcpUsageDetail` | `{account, usage}`; nulls when no credentials/endpoint. Omitted/unknown account = the host user's own login |

### 3.3 `sessionManager` — agents and accounts

| command | arg | result | notes / errors |
|---|---|---|---|
| `listAgents` | — | `AgentInfo[]` | sorted by createdAt; `frontSid` null if that session is gone; `openTasks` = unfinished tasks |
| `createAgent` | `{name, role?, allowedFolders?, allowGh?, accountId?}` | `{agent, session}` | makes `~/.agent-studio/agents/<slug>-<6>/`, starts its front chat (cwd = home, name = agent name) with the setup-interview kickoff prompt. Errors: `An agent needs a name.`, folder errors as updateAgent |
| `openAgent` | id | `SessionMeta` | the front chat, starting a new one if closed. `Unknown agent <id>` |
| `updateAgent` | `{id, settings: {allowedFolders?, allowGh?, accountId?}}` | `{agent, restart: string[]}` | `restart` = the agent's running, idle sessions; the client restarts them (as `restart` above). Errors: `<dir> is not a folder on this host.`, `<dir> is too broad: pick a project folder.` (`/` or HOME), `That Claude account no longer exists.`, `Unknown agent <id>`. Changing account copies transcripts to the new config dir |
| `deleteAgent` | id | boolean | kills its sessions, moves the home to `agents/.trash/<id>-<ms>`, `git worktree prune` in outside repos its tasks used. false if unknown |
| `rotateAgent` | id | boolean | ask the front chat to flush memory, then start a fresh conversation; false if busy/closed |
| `listAgentTasks` | id | `AgentTask[]` | from the agent's `tasks.json` |
| `agentRequest` | `{callerSid, tool, args}` | `StudioResult` | the agent's task tools (§8); called by the engine's own MCP server, not the app |
| `exportAgent` | `{id, options?: {includeHistory? (default true), sourceLabel?, app?}}` | `{token, size, fileName, manifest, skipped: string[]}` | writes the agent's archive (gzipped tar, see `engine/src/acp/agent-transfer.ts`) to `~/.agent-studio/transfers/<token>.tgz`; commits the home first when history is included. `app` = opaque JSON ≤ 16 KB kept in the manifest (the character). Errors: `<name> is busy. Wait until its chat and tasks are idle, then try again.` (a session of the agent working/waiting), `Unknown agent <id>`, home too big (> 512 MB) |
| `readTransfer` | `{token, offset, length}` | string | up to `min(length, 4 MB)` bytes from `offset`, base64; `''` at the end. `This transfer has expired or was closed. Start again.` |
| `closeTransfer` | token | boolean | deletes the transfer file; false if already gone. Files older than 6 h are swept when a new transfer starts |
| `beginImport` | — | token | an empty transfer file to write an archive into |
| `writeImport` | `{token, data}` | number | appends base64 `data`; returns the size so far. Refuses past 512 MB |
| `inspectImport` | token | `{manifest, suggestedName, nameTaken, folders: {path, exists}[], accountMatch, files, bytes}` | checks the archive (see AGENT-009 for what is refused) and previews the import on this host: `suggestedName` = name or `<name> (2)`… if taken (case-insensitive), `accountMatch` = id of this host's account named like the source's |
| `importAgent` | `{token, options?: {name?, accountId?, allowedFolders?, allowGh?}}` | `AgentInfo` | new agent from the archive: new id, never overwrites; no front chat yet (`openAgent` starts one). Errors: `An agent named "<n>" already exists on this host. Pick another name.`, folder errors as updateAgent, `That Claude account does not exist on this host.`, archive errors as inspectImport |
| `listAccounts` | — | `ClaudeAccount[]` | |
| `createAccount` | name | `ClaudeAccount` | `~/.agent-studio/accounts/<slug>-<4>/`, symlinks the user's `~/.claude/{skills,settings.json,CLAUDE.md,agents,commands,plugins}`. `An account needs a name.` |
| `removeAccount` | id | boolean | moves it to `accounts/.trash`. Refuses while used: `Still used by A, B. Move them to another account first.` |
| `accountLoginCommand` | id | string | shell command to run in a terminal on that host: `CLAUDE_CONFIG_DIR='<dir>' '<claude binary>' auth login --claudeai`. `Unknown account <id>` |

### 3.4 `sessionManager` — skills

| command | arg | result | notes |
|---|---|---|---|
| `listSkills` | extraCwd? | `SkillRef[]` | `~/.claude/skills/*` (scope `host`) + every known project's `.claude/skills/*` (scope `project`), plus `extraCwd`'s even without conversations. Missing frontmatter → listed with `invalid:true` |
| `readSkill` | dir | `SkillFiles` | SKILL.md first, then resources; text or base64, capped (`truncated`). Rejects a dir outside a real `.claude/skills` root |

### 3.5 `sessionManager` — agent-studio MCP relay

| command | arg | result | notes |
|---|---|---|---|
| `studioRequest` | `{callerSid, tool, args}` | `StudioResult` | called by the MCP server; resolves when an app responds (timeout 35 min → `Agent Studio did not answer in time.`) |
| `studioClaim` | id | boolean | first caller true; later false (don't act) |
| `studioRespond` | `{id, result: StudioResult}` | undefined | unknown id ignored |

---

## 4. Events (subscriptions on `sessionManager`)

| event | arg | data | when |
|---|---|---|---|
| `onDidChangeSessions` | — | `SessionMeta[]` (full list) | any create/kill/rename, status, claudeStatus, schedule, title, controller, account change |
| `onSessionEvent` | sid | `AcpEvent` | every event of that session (§5). Unknown sid → never fires. Subscribing to a suspended session resumes it |
| `onStudioRequest` | — | `StudioRequest` | an MCP tool call to relay (§7). When the last subscriber leaves, pending requests fail with `Agent Studio disconnected before it could finish this.` |

There is no initial value: after subscribing, call `list` / `snapshot`.

---

## 5. Session event stream

### 5.1 Attach protocol (do it in this order)

1. Subscribe `onSessionEvent(sid)`.
2. Call `snapshot(sid)`.
3. Render `snapshot.events`; then apply live events **whose `seq` is greater than
   the highest seq in the snapshot**, and every event without a `seq`.
4. If `snapshot.loading` is true, a resume is still replaying: the snapshot is
   empty and the conversation will stream in as events — show a loading state.
5. `snapshot.seqBase`: events below it belong to a previous adapter (before a
   restart) — drop any you still hold.
6. On `acp_reset`: clear the thread (a new or switched conversation; seq restarts).

Dedupe by `seq` also makes it safe for several clients (or a reconnect) to
attach to the same session.

### 5.2 Stored events (have `seq`, replayed in snapshots)

| type | fields | meaning |
|---|---|---|
| `acp_user` | `blocks` | the user's prompt as sent (incl. app-sent prompts, e.g. task notices whose first block carries `_meta.agentStudio.notices`) |
| `acp_update` | `update` | a raw ACP `session/update` (`agent_message_chunk`, `agent_thought_chunk`, `user_message_chunk`, `tool_call`, `tool_call_update`, `plan`, …) with `rawInput`, `rawOutput`, `_meta` removed |
| `acp_permission` | `requestId, request, resolved?` | a tool asks permission. `request` = ACP `RequestPermissionRequest` (`toolCall`, `options[{optionId,name,kind}]`). `resolved` = chosen optionId or `"__cancelled__"` once answered |
| `acp_elicitation` | `requestId, request, resolved?` | a form (AskUserQuestion / MCP elicitation): `{mode:'form', message, requestedSchema, …}`; `resolved` = the response |
| `acp_stop` | `stopReason` | a turn ended (`end_turn`, `cancelled`, `max_tokens`, …) |
| `acp_notice` | `notice` (`model`\|`effort`), `text` | inline note |
| `acp_error` | `message` | a turn failed (also emitted, not always stored, for start/resume/mode/model failures: `Failed to start Claude (ACP): …`, `Failed to resume Claude (ACP): …`, `Failed to set mode: …`, `Failed to resume conversation: …`) |

History merging: consecutive plain text chunks of the same kind and `messageId`
are merged into one stored event (it keeps the newest chunk's `seq` and gets
`firstSeq` = the first chunk's seq; clients key the thread item on
`firstSeq ?? seq`). Live clients still get one event per chunk. History is capped
at 5000 events / ~32 MB per session (oldest dropped).

### 5.3 Transient events (no `seq`; current value also in the snapshot)

| type | fields | snapshot field |
|---|---|---|
| `acp_status` | `claudeStatus`: `working` \| `waiting` \| `idle` | `claudeStatus` (undefined = never prompted) |
| `acp_mode` | `modeState {currentModeId, availableModes[{id,name,description}]}` | `modeState` |
| `acp_model` | `model`, `modelState {currentModelId, availableModels[{id,name,description}]}` | `model`, `modelState` |
| `acp_effort` | `effortState {currentEffortId, availableEfforts[…]} \| null` (null = model has no effort levels) | `effortState` |
| `acp_usage` | `usage {used, size, cost?}` | `usage` |
| `acp_commands` | `commands [{name, description, input?}]` (slash commands) | `availableCommands` |
| `acp_mcp` | `mcpServers [{name, status, source?}]` (null until the first turn) | `mcpServers` |
| `acp_schedule` | `schedule SessionSchedule \| null` | `schedule` |
| `acp_title` | `title` (Claude's generated title; engine renames unlocked sessions) | — |
| `acp_reset` | `acpSessionId` | — |
| `exit` | `code` | adapter process exited (session becomes `suspended`) |

Status rules the UI relies on (engine-side, `acp-session.cjs`): `working` from
prompt until the SDK reports idle (fallback: 3 s of quiet after the turn with no
open tool calls); `waiting` while any permission/elicitation is open (outranks
everything); a detached background task keeps `working` (watchdog 20 min).

---

## 6. Data shapes

TypeScript definitions: `engine/src/acp/types.ts`, `engine/src/acp/agents.ts`,
`engine/src/acp/accounts.ts`; the app's copy with `host` added:
`src/shared/acp.ts`.

```ts
SessionMeta {
  id: string; name: string; titleLocked?: boolean; cwd: string; mode: 'acp';
  status: 'running' | 'suspended' | 'exited'; claudeStatus?: 'idle'|'working'|'waiting';
  schedule?: SessionSchedule; acpSessionId?: string | null;
  createdAt: string /*ISO*/; lastAttachedAt?: string | null; resumedAt?: string; exitCode?: number;
  controller?: boolean; agentId?: string; agentTask?: string; modeChosen?: boolean;
  accountId?: string | null;
  host?: string | null;            // added by the app, not the engine
}
SessionSchedule { loop?: {delaySeconds?, reason?, at? /*ms*/}; crons: {id, schedule /*cron, local*/, recurring, prompt?, at?}[] }
AcpSnapshot { events: AcpEvent[]; claudeStatus?; acpSessionId: string|null; modeState?; availableCommands?;
  model?; modelState?; effortState?; usage?; mcpServers?; schedule?; loading?: boolean; seqBase?: number }
AcpConversation { sessionId; title: string|null; mtime: number; size?: number; prompts?: number }
ProjectConversations { cwd; name; host?; conversations: AcpConversation[] }
AcpUsageDetail { account: {authMethod?, email?, orgName?, subscriptionType?, …} | null;
  usage: { five_hour?, seven_day?, seven_day_opus?, seven_day_sonnet?: {utilization, resets_at} | null,
           extra_usage?: {is_enabled, monthly_limit, used_credits, utilization, currency, disabled_reason} | null } | null }
AgentInfo { id; name; role; home; createdAt; frontSid?: string|null; setupDone: boolean;
  allowedFolders: string[]; allowGh: boolean; accountId: string|null; openTasks?: number }
AgentTask { id; title; sid: string|null; cwd; repo?; branch?; base?; worktree?; createdAt; finishedAt? }
ClaudeAccount { id; name; configDir; createdAt; loggedIn: boolean; email?: string|null }
SkillRef { id /*"<scope>:<dir>"*/; name; description; scope: 'host'|'project'; host?; projectPath?; dir;
  resources: {rel, size}[]; mtime; invalid? }
SkillFiles { files: {rel, size, binary, text?, base64?, truncated?}[] }
StudioRequest { id; callerSid; tool; args }      StudioResult { text; isError? }
```

Optional fields may be absent (tag 0 / missing key) rather than null: treat both alike.

---

## 7. The agent-studio MCP relay (app must answer)

The **controller** session on the local engine gets an MCP server
`agent-studio` (`engine/dist/studio-mcp.js`, spawned by Claude Code). Its tools
are relayed: MCP server → `studioRequest` → `onStudioRequest` on every attached
app → the app **claims** it (`studioClaim`; act only on `true`), does the work
across *all* hosts, and calls `studioRespond(id, {text, isError?})`.

Tools (schemas in `engine/src/studio-mcp.ts`; app implementation in
`src/main/studio-tools.ts`):

| tool | args | app does |
|---|---|---|
| `list_sessions` | lanes? (`needs_you`\|`running`\|`scheduled`\|`idle`), host? (`local`\|`user@host`) | list sessions on all hosts |
| `read_session` | `session_id`, turns? (1–20, default 3) | summarize recent turns of a session |
| `send_prompt` | `session_id`, `message`, wait?, timeout_seconds? | prompt another session |
| `wait_for_session` | `session_id`, timeout_seconds? (default 300, ≤1800) | wait for its turn to end |
| `create_session` | `cwd`, host?, name?, message?, wait?, timeout_seconds? | create a session on a host |
| `cancel_turn` | `session_id` | cancel its turn |

If no app is subscribed: immediate `{isError:true, text:"The Agent Studio desktop app is not connected to this host right now…"}`.

## 8. Agent task tools (engine answers; reference)

An agent's front chat gets an MCP server `agent` (same script, agent mode)
whose calls go to `agentRequest` and are handled in the engine on the agent's
host (`engine/src/acp/agent-tasks.ts`) — so they work on SSH hosts and with the
app closed. Only the agent's own front chat may call them (else
`Only an agent's own chat can use these tools.`).

`start_task {title, instructions, repo?|folder?, branch?, base?, wait?, timeout_seconds?}`
(repo = git URL cloned into `<home>/repos/` or an absolute path inside the home
or an allowed folder → worktree `<home>/work/<task-id>` on branch
`<agent-slug>/<task-id>` from origin's default branch or HEAD),
`list_tasks {include_finished?}`, `read_task {task_id, turns?}`,
`message_task {task_id, message, wait?, timeout_seconds?}`,
`wait_for_task {task_id, timeout_seconds?}`,
`finish_task {task_id, keep_worktree?, discard_changes?}` (refuses a dirty
worktree unless `discard_changes`; keeps the branch).

Engine side effects the app sees: task sessions appear in `list` with
`agentId` + `agentTask`, named `"<Agent> · <title>"`; when a task finishes a
turn or needs the user, the engine prompts the front chat with a
`[Agent Studio] …` notice whose first block carries
`_meta.agentStudio.notices` (rendered as task-update cards; parser
`src/renderer/src/acp/app-messages.ts`, fixtures `app-messages.json`).

## 9. Errors, edge cases, client obligations

- Errors are `[202]` with the Error's `message`; match on message text (there are
  no error codes). The app's "too old engine" detection: `/unknown command/i`.
- Unknown sid: `snapshot` → null, `kill`/`restart` → false, `rename` → null,
  `listConversations` → [], `prompt`/`cancel`/`setMode`… → resolve and do nothing.
- Fire-and-forget calls (`prompt`, `cancel`, `set*`, `newConversation`,
  `resumeConversation`, `permissionResponse`) resolve immediately; failures come
  as `acp_error` events.
- After `restart`, `updateAgent` (its `restart` list) and `setController`
  (its changed ids), **re-subscribe** `onSessionEvent` for affected sessions and
  re-snapshot.
- Daemon restart: running sessions are persisted as `suspended`; they resume on
  the next `snapshot`/`prompt`/subscribe. Idle detached sessions are also
  suspended after 2 h (`AGENT_STUDIO_IDLE_SUSPEND_MS`, 0 = off) — same resume path.
- Transport drop: reconnect (§1.5) and resync every attached session.
- An adapter that fails to start: `acp_error` "Failed to start Claude (ACP): …",
  session `suspended`.
- Sessions survive the app quitting (the daemon is detached).

## 10. Files the engine owns (per host)

```
~/.agent-studio/
  sessions.json            SessionMeta[] (written on every change)
  daemon.pid               current daemon pid
  agent-studio-*.sock      socket (macOS / no XDG)
  logs/engine.log(.1)      daemon log
  agents/<id>/             agent home: agent.json, ROLE.md, MEMORY.md, CLAUDE.md, tasks.json,
                           .claude/settings.json, state/, repos/, work/ (git repo, committed after turns)
  agents/.trash/           deleted agents
  agents/.import-<id>/     an import being built (renamed to agents/<id> when done)
  transfers/<token>.tgz    agent archives being exported or imported (swept after 6 h)
  agent-plugins/<id>/      per-agent skills plugin for task sessions
  accounts/<id>/           Claude config dir per account (account.json + Claude's own files)
~/.agent-studio-server/<ENGINE_ID>/   remote installs (+ natives/ cache)
~/.claude/projects/<cwd with non-alphanumerics → '-'>/<acpSessionId>.jsonl   Claude transcripts (read only)
```
