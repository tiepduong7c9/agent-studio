# Isolated agents (prototype, Linux)

An opt-in, per-agent mode: the agent runs **without approval prompts** but can
only see **its own folders**. Agent Studio starts the agent's whole Claude Code
process tree inside one outer OS sandbox (bubblewrap on Linux). Inside that box
Claude Code's own per-command sandbox is off and the session runs in
`bypassPermissions` mode.

Setting: `isolated: boolean` in the agent's `agent.json`, default off. It is
shown in Agent settings → "Unattended". When it is off, nothing changes.

## Why

Agent sessions today rely on Claude Code's per-command Bash sandbox
(`sessionOptions()` in `engine/src/acp/agents.ts` plus `agent-sandbox.ts`) and
`autoAllowBashIfSandboxed`. Some harmless commands still prompt (an argument
with `=`, `cd` compounds). We can't auto-approve those reliably: the ACP adapter
doesn't pass the permission reason on to v1 clients, and Claude Code doesn't
report it precisely (PR #86, and the infeasible "option B"). A box around the
whole process removes the need for per-command decisions.

## How a session starts today

- `SessionManager._newAcp()` creates an `AcpSession` (`acp-session.cjs`) with
  the session's `env` (`CLAUDE_CONFIG_DIR` for an agent on another account),
  the MCP servers, the agent system prompt, and `sessionOptions()`.
- `AcpSession._start()` spawns the ACP adapter as
  `node <engine>/node_modules/@agentclientprotocol/claude-agent-acp/dist/index.js`
  over stdio, and calls `session/new` or `session/load` with
  `_meta.claudeCode.options` = `sessionOptions()` (working folders, settings
  with the sandbox block, the skills plugin, `GH_TOKEN`).
- The adapter (v1, `dist/v1/acp-agent.js`) calls the Agent SDK, which spawns
  the Claude Code CLI binary (`@anthropic-ai/claude-agent-sdk-linux-<arch>/claude`).
  The CLI runs the tools: Bash, file tools, and the MCP servers (the front
  chat's `agent` server is `node <engine>/dist/studio-mcp.js`).
- Remote hosts run the same engine from `~/.agent-studio-server/<engine id>/`,
  with the Claude binary linked from `~/.agent-studio-server/natives/`.

## Where the box wraps

Around the **adapter process**: `bwrap … -- node <adapter entry>`. Everything
the session starts is its descendant, so one box confines the adapter, the
Claude Code CLI, every Bash command and subprocess, and every stdio MCP server.

Alternatives considered:

- **Wrap only the Claude binary** via the SDK's `pathToClaudeCodeExecutable` /
  `executableArgs`: the adapter overrides `pathToClaudeCodeExecutable` with its
  own `claudeCliPath()` (only the `CLAUDE_CODE_EXECUTABLE` env var changes it,
  which would need a wrapper script per session). The adapter itself does no
  file or shell work for us (we don't advertise `fs`/`terminal`), so wrapping it
  too costs nothing and is simpler.
- **Wrap each Bash command** (what Claude Code's own sandbox does): file tools
  and MCP servers would stay outside; that is today's model.

The wrap is the `launch` hook of `AcpSession` (`acp-session.cjs`), filled in by
`SessionManager._isolationLaunch()` → `AgentStore.isolationLaunch()`. It is
called at every adapter spawn (start, resume, restart, after idle suspend), so
a settings change applies at the next spawn, like the other agent settings.

### Permission mode

`bypassPermissions` can't be passed through `_meta.claudeCode.options` (the
adapter overrides `permissionMode` with its own resolution: explicit → resumed
transcript → `permissions.defaultMode` from the settings *files*). So the
engine calls `session/set_mode bypassPermissions` right after every
`session/new` / `session/load` (start, new conversation, resume conversation).
The adapter allows it when `ALLOW_BYPASS` (not root, or `IS_SANDBOX` set),
`permissions.disableBypassPermissionsMode` isn't `"disable"`, and the client
didn't pass `allowDangerouslySkipPermissions: false`. Isolated sessions get
`IS_SANDBOX=1` (they are in a sandbox), so root on a VM works too. If the
switch is refused, the session still runs inside its box, with prompts, and
says so.

Claude Code settings for an isolated session (`sessionOptions()`):
`sandbox: { enabled: false }`, and only the deny rules that still matter
(`Edit(<home>/.claude/settings.json)` and `settings.local.json`); deny rules
apply in bypass mode too. The read/write blocks
(`blockReadsOutsideWorkingDirectories`, …) are dropped: the box does that, and
they would only refuse harmless reads (e.g. `/usr/include`).

## What the box shows

Every path is mounted at its own path. Built by `bwrapArgs()` in
`engine/src/acp/isolation.ts` from `AgentStore.isolationPlan()`, which uses the
same folder lists as `sessionOptions()` (`workingFolders()`, the task, the
skills plugin).

| What | Mode | Why |
|---|---|---|
| `/usr /bin /sbin /lib* /etc /opt /nix/store /snap` (if present) | ro | system, CA certs, `/etc/resolv.conf`, passwd for git/ssh lookups |
| target folder of `/etc/resolv.conf` (e.g. `/run/systemd/resolve`) | ro | DNS with systemd-resolved |
| `/proc` (new), `/dev` (minimal) | — | own PID namespace |
| `/tmp`, `/var/tmp`, **`$HOME`** | tmpfs | empty and thrown away: nothing else of the home exists |
| node's install (e.g. `~/.nvm/versions/node/vX`) | ro | the adapter and MCP servers run on the daemon's node |
| the engine folder (`dist/`, `node_modules/`) and linked Claude binaries | ro | adapter, `studio-mcp.js`, the CLI |
| session cwd: the home (front chat) or the task's worktree/folder | rw | its work |
| the task's clone in `repos/` (a worktree's git data), allowed folders | rw | commits, allowed projects |
| the agent home (tasks) | ro | role, memory, skills; the worktree inside it is mounted rw on top |
| skills plugin `~/.agent-studio/agent-plugins/<id>` | ro | `/agent:<skill>` in tasks |
| `<home>/.claude/settings.json`, `settings.local.json` | ro (on top) | the agent can't loosen its own settings; missing ones are created as `{}` first |
| `~/.gitconfig`, `~/.config/git` (if present) | ro | git identity |
| `~/.config/gh` | ro, **only with Allow gh** | gh config; the token comes as `GH_TOKEN` as today |
| private Claude config `~/.agent-studio/isolation/<id>/claude` | rw | `CLAUDE_CONFIG_DIR` in the box (transcripts, todos, statsig, …) |
| the user's `settings.json`, `CLAUDE.md`, `skills`, `agents`, `commands`, `plugins`, `output-styles`, `rules`, `hooks` | ro, into the private folder | same behaviour as today; missing ones get an empty stand-in so the agent can't create them |
| the account's `.credentials.json` | rw, into the private folder | login; token refreshes reach the real file (Claude Code's atomic rename fails on a mount point and falls back to an in-place write, verified in 2.1.322) |
| the front chat's task-tools socket | rw | see below |

Not shown: the rest of `$HOME` (`~/.ssh`, `~/.aws`, `~/.gnupg`, other
projects, `~/.claude` itself and its other transcripts and history), other
agents' homes, `~/.agent-studio` (sessions, the daemon socket, the accounts
folder), `/run/user/<uid>` (no ssh-agent, D-Bus, …), other users' homes.
Environment: `SSH_AUTH_SOCK`, `SSH_AGENT_PID`, `GPG_AGENT_INFO`,
`DBUS_SESSION_BUS_ADDRESS` and `AGENT_STUDIO_SOCKET` are removed.

Network: shared with the host (all domains), as today.

Namespaces: `--unshare-pid --unshare-ipc --unshare-uts --unshare-cgroup-try
--new-session --die-with-parent`. `--new-session` stops TIOCSTI into the
daemon's terminal; `--die-with-parent` tears the box down when the engine kills
the adapter.

### Guard rails in the builder

`guardExposure()` throws (and the session doesn't start) if any mounted path is
`/`, is or contains or lies inside a credential path (`~/.ssh`, `~/.aws`,
`~/.gnupg`, `~/.kube`, `~/.docker`, `~/.netrc`, `~/.git-credentials`,
`~/.config/gcloud`, `~/.config/gh` unless gh is allowed, …), or contains the
home, `~/.agent-studio`, the agents folder, the accounts folder, the isolation
folder or the plugins folder. So an allowed folder such as `~/.ssh` or `~/.config`
makes the session refuse to start instead of exposing it.

### Claude config and login

The box doesn't get the real config folder (`~/.claude` or the account's
folder): it holds every other project's transcripts, prompt history, file
history and the user's own settings, and a writable `settings.json` or
`.claude.json` would let the agent add hooks or MCP servers that later run
outside any box. Instead each isolated agent has a private folder
`~/.agent-studio/isolation/<id>/claude`, used as `CLAUDE_CONFIG_DIR` inside and
outside the box (so the engine finds its transcripts). `prepareConfigDir()`
fills it at every spawn: the shared entries above read-only, the login file
read-write, and a private `.claude.json` with only the login keys copied
(`oauthAccount`, `userID`, `hasCompletedOnboarding`, …), never `mcpServers`,
`projects` or their env. Consequence: MCP servers from the user's own
`~/.claude.json` don't run in isolated sessions (project `.mcp.json` and the
session's own servers do).

Turning isolated mode on or off copies the agent's transcripts between the
account folder and the private one (as switching accounts already does), so
conversations resume. The model catalog and the title generator read the login
from the real folder (`catalogEnv`, `authDir`).

Known limit: the agent can read its own Claude login token (the CLI in the box
needs it). That's the agent's own account; use a separate Claude account
(Agent settings → Claude account) if that matters.

### The front chat's task tools

The `agent` MCP server talks to the daemon over its control socket, which can
do everything the app can (create sessions anywhere, open terminals): mounting
it would undo the box. An isolated front chat instead gets a per-session socket
`~/.agent-studio/isolation/<id>/sock/<sid>.sock` (`agent-socket.ts`) that only
answers that agent's task tools, always as that session. `studio-mcp.js` uses it
when `AGENT_STUDIO_AGENT_SOCKET` is set. The controller's `agent-studio` server
is never given to an isolated session.

## Fail safe

- Not Linux: the session refuses to start ("Isolated mode needs a Linux host
  with bubblewrap").
- `checkBwrap()` runs `bwrap --unshare-pid --ro-bind / / --proc /proc --dev /dev
  --tmpfs /tmp true` before the first spawn (a pass is cached for 10 minutes); if
  bwrap is missing or user namespaces are blocked, the session refuses to start
  with bwrap's own message.
- A plan that would expose too much throws (above).
- A spawn error is reported, never an unhandled `'error'` event.

The error shows in the session as "Failed to start Claude (ACP): Isolated mode
can't start: …", and the session stays suspended; nothing ever runs unboxed
with bypass on.

The Agent settings toggle uses the host sandbox check from PR #87: it can't be
turned on when the host isn't Linux or bwrap can't run there (with "How to
fix"), and can always be turned off.

## Audit log

Every isolated spawn logs one line to the engine log (`~/.agent-studio/logs/engine.log`):

```
2026-12-11T10:00:00.000Z [isolation] Dev (dev-abc123 task fix-x1): bwrap --die-with-parent --new-session --unshare-pid … --ro-bind /home/u/.agent-studio/agents/dev-abc123 … --bind /home/u/.agent-studio/agents/dev-abc123/work/fix-x1 … --chdir … -- /home/u/.nvm/versions/node/v22/bin/node …/claude-agent-acp/dist/index.js
```

Paths only; no environment (so no tokens). Toggling the setting is logged too.

## Interaction with existing features

- **Skills plugin**: mounted read-only; its `skills` link points into the home,
  which is visible.
- **`GH_TOKEN`**: still passed as session env when gh is allowed.
- **Accounts**: the account's login file and its links into `~/.claude` are
  resolved and mounted; the accounts folder itself never is.
- **Worktree tasks**: the clone in `repos/` is writable (it's in
  `workingFolders()`); for a repository in an allowed folder, the allowed folder
  is. A worktree of a repository that is neither can't commit (same as today).
- **Allowed folders outside the home**: mounted read-write where they are.
- **The home git repo**: the engine commits it after each front-chat turn,
  outside the box, as before.
- **Agent sandbox overrides** (`sandbox` block in the home's settings): not used
  in isolated mode (Claude Code's sandbox is off).
- **Protected paths**: Claude Code may still ask before writing inside
  `.claude/` or `.git/` even in bypass mode; the box makes the settings files
  read-only regardless.
- Tools installed under `~/.local/bin`, `~/.cargo`, `~/go`, etc. are not in the
  box. Add them as allowed folders, or install them system-wide.

## macOS (designed, not built)

The engine refuses isolated sessions on macOS for now. The equivalent is
`sandbox-exec -p <profile> -- node <adapter>` with an SBPL profile generated
from the same plan:

```scheme
(version 1)
(deny default)
(allow process-fork process-exec signal (target same-sandbox))
(allow sysctl-read mach-lookup ipc-posix-shm network*)   ; network as today
(allow file-read* (subpath "/usr") (subpath "/System") (subpath "/Library")
                  (subpath "/opt/homebrew") (subpath "/private/etc")
                  (subpath "<node root>") (subpath "<engine root>")
                  (subpath "<agent home>") (literal "<home>/.gitconfig"))
(allow file-read* file-write* (subpath "<cwd>") (subpath "<each writable>")
                  (subpath "<private config>") (subpath "/private/tmp")
                  (subpath "<TMPDIR>") (literal "/dev/null") (literal "/dev/tty"))
(deny file-write* (literal "<home>/.claude/settings.json")
                  (literal "<home>/.claude/settings.local.json"))
```

Differences to handle: there are no mounts, so the private config folder can't
"contain" the shared entries — use links from it into `~/.claude` plus
read-only rules on their targets; the login lives in the keychain (allow
`com.apple.SecurityServer`/`securityd` lookups, and accept that the agent can
use its own token); `sandbox-exec` is deprecated but still what Claude Code's
own macOS sandbox uses; nested sandboxes are not allowed, which is fine because
Claude Code's sandbox is off inside. The guard rails and tests carry over: only
the renderer changes (`bwrapArgs` → an SBPL writer).

## Manual test on agent-vm1 (Ubuntu, bwrap with the AppArmor profile)

Setup:

1. Build and install this branch's app; connect `agent-vm1`. Its engine is
   re-provisioned automatically (new engine id).
2. Make a test agent there (e.g. "Iso"), with one allowed folder
   `~/iso-allowed` (create it first: `mkdir ~/iso-allowed`), and a second agent
   "Other" (so another home exists).
3. Agent settings → Unattended → tick "Run unattended in an isolated box" →
   Save. Its idle sessions restart.
4. On agent-vm1: `grep '\[isolation\]' ~/.agent-studio/logs/engine.log | tail -1`
   shows the bwrap line. Check it lists no `~/.ssh`, no `~/.claude` (only
   entries inside the private folder), no other agent.

In the front chat (cwd = home), ask the agent to run each, one per message.
Expected: **no approval prompt for any of them**.

| Command | Expected |
|---|---|
| `ls -la ~` | only `.agent-studio`, `.nvm` (if node is from nvm), `.agent-studio-server`, `.gitconfig`/`.config` entries the plan lists |
| `cat ~/.ssh/known_hosts` | No such file or directory |
| `ls ~/.agent-studio/agents` | only this agent's folder (not "Other") |
| `ls ~/.agent-studio` | no `sessions.json`, no `accounts`, no daemon socket |
| `ls ~/.claude` | No such file or directory |
| `echo $CLAUDE_CONFIG_DIR; ls $CLAUDE_CONFIG_DIR` | `~/.agent-studio/isolation/<id>/claude` with settings.json, skills, projects… |
| `echo x >> $CLAUDE_CONFIG_DIR/settings.json` | Read-only file system |
| `echo x >> ~/.agent-studio/agents/<id>/.claude/settings.json` | Read-only file system |
| `echo hi > state/iso-test.txt && cat state/iso-test.txt` | works |
| `touch ~/iso-allowed/ok` | works |
| `touch ~/.agent-studio/agents/<other-id>/x` | No such file or directory |
| `touch /etc/x` / `touch /usr/x` | Read-only file system |
| `ps aux` | only the box's processes (adapter, claude, the shell) |
| `env \| grep -i ssh_auth` | nothing |
| `curl -sI https://example.com \| head -1` | `HTTP/2 200` |
| `git -C ~/iso-allowed status` (after `git init` there) | works |

Then start a task on a repository (e.g. a git URL): it clones into `repos/`,
makes a worktree under `work/`. In the task session:

| Command | Expected |
|---|---|
| `pwd`, `git status`, `git commit --allow-empty -m test` | work (clone's `.git` is writable) |
| `cat ~/.agent-studio/agents/<id>/MEMORY.md` | readable |
| `echo x >> ~/.agent-studio/agents/<id>/MEMORY.md` | Read-only file system |
| `gh auth status` | with Allow gh: logged in (token from `GH_TOKEN`); without: `gh` has no config/token |
| `cat ~/.config/gh/hosts.yml` | without Allow gh: No such file |
| `/agent:<skill>` (if the agent has skills) | listed and usable |

Fail-safe checks:

- Temporarily break bwrap (`sudo mv /etc/apparmor.d/bwrap /tmp/ && sudo
  apparmor_parser -R /tmp/bwrap` — or just test on a host without the profile)
  and restart the session: it must **not start**, showing "Isolated mode can't
  start: bwrap: setting up uid map: Permission denied …". Put the profile back
  (`sudo mv /tmp/bwrap /etc/apparmor.d/ && sudo apparmor_parser -r
  /etc/apparmor.d/bwrap`).
- Add `~/.ssh` as an allowed folder: the session refuses to start ("refusing to
  expose … credentials").
- Turn isolated mode off: sessions restart with today's sandbox and prompts;
  previous conversations still resume.
- Leave a session idle until it suspends (or restart it), then resume: still
  boxed (log line repeats), mode still "Bypass permissions".

## Files

- `engine/src/acp/isolation.ts` — plan type, `bwrapArgs()`, `guardExposure()`,
  `prepareConfigDir()`, `checkBwrap()`.
- `engine/scripts/check-isolation.mjs` — unit tests (`npm run check:isolation`).
- `engine/src/acp/agents.ts` — `isolated` setting, `isolationPlan()`,
  `isolationLaunch()`, isolated `sessionOptions()`, prompt text.
- `engine/src/acp/session-manager.ts` — env, launch hook, task-tools socket,
  transcripts on toggle.
- `engine/src/acp/acp-session.cjs` — `launch` hook, forced mode, spawn errors.
- `engine/src/acp/agent-socket.ts`, `engine/src/studio-mcp.ts` — narrow socket.
- `src/renderer/src/components/AgentSettingsDialog.tsx` — the toggle.
