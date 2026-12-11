// ACP-only session manager for the engine daemon. Ported from ccremote's
// session-manager (the PTY paths dropped), it owns one AcpSession per session,
// mirrors Claude status onto persisted metadata, and exposes per-session event
// streams + a session-list change event as VS Code Events so the channel layer
// can forward them over IPC.

import { execFile } from 'child_process';
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { nanoid } from 'nanoid';
// CommonJS ACP driver, copied verbatim from ccremote; default export is the class.
import AcpSession from './acp-session.cjs';
import { Emitter, Event } from '../vendor/vs/base/common/event.js';
import { toDisposable, IDisposable } from '../vendor/vs/base/common/lifecycle.js';
import { STATE_DIR, SESSIONS_FILE, SOCKET_PATH } from '../constants.js';
import { listAllProjects } from './projects.js';
import { listSkills, readSkill } from './skills.js';
// CommonJS usage fetcher (account + rate-limit windows); esbuild interops the named export.
import { getUsageDetail } from './usage.cjs';
// CommonJS out-of-band title generator (subscription-OAuth call to /v1/messages).
import { generateTitle } from './title.cjs';
import { AgentStore, isWithin, kickoffMessage, type AgentInfo, type AgentSettings, type CreateAgentOptions, type IsolationLaunch } from './agents.js';
import { closeAgentSocket, serveAgentSocket } from './agent-socket.js';
import { AgentRuntime } from './agent-tasks.js';
import { AccountStore, configDirOf, copyTranscripts, type ClaudeAccount } from './accounts.js';
import type { AcpConversation, AcpEvent, AcpSnapshot, AcpUsageDetail, ClaudeStatus, CreateSessionOptions, ProjectConversations, SessionMeta, SessionSchedule, SkillFiles, SkillRef, StudioRequest, StudioResult } from './types.js';

const ADJECTIVES = ['amber', 'arctic', 'bold', 'brave', 'bright', 'calm', 'cool', 'crisp', 'dawn', 'deep', 'fast', 'fierce', 'gentle', 'golden', 'grand', 'hidden', 'jade', 'keen', 'lively', 'lucid', 'mellow', 'misty', 'noble', 'quiet', 'rapid', 'royal', 'shady', 'sharp', 'silent', 'silver', 'sleek', 'solar', 'still', 'sturdy', 'swift', 'teal', 'vivid', 'warm', 'wild', 'wise'];
const ANIMALS = ['bear', 'bison', 'boar', 'cobra', 'crane', 'crow', 'deer', 'dove', 'eagle', 'elk', 'falcon', 'finch', 'fox', 'goat', 'goose', 'hawk', 'heron', 'hound', 'jay', 'kite', 'lark', 'lion', 'lynx', 'mink', 'moose', 'newt', 'orca', 'otter', 'owl', 'panda', 'puma', 'quail', 'raven', 'robin', 'seal', 'shark', 'snipe', 'stag', 'swan', 'tiger', 'trout', 'viper', 'vole', 'wasp', 'weasel', 'whale', 'wolf', 'wren'];

function randomName(): string {
  const adj = ADJECTIVES[Math.floor(Math.random() * ADJECTIVES.length)];
  const animal = ANIMALS[Math.floor(Math.random() * ANIMALS.length)];
  return `${adj}-${animal}`;
}

// The agent-studio MCP server (dist/studio-mcp.js), bundled beside the daemon.
const STUDIO_MCP_SCRIPT = path.join(path.dirname(fileURLToPath(import.meta.url)), 'studio-mcp.js');
// How long a relayed tool call may wait for the app (wait_for_session can
// legitimately take up to its 30 min cap).
const STUDIO_REQUEST_TIMEOUT_MS = 35 * 60_000;
// A running session nobody is looking at or using keeps its adapter process
// (a Claude Code instance, a few hundred MB) and its thread history alive
// indefinitely. After this long idle and detached it's suspended — the same
// dormant state a daemon restart leaves sessions in, resumed from the
// transcript on next attach. AGENT_STUDIO_IDLE_SUSPEND_MS overrides it (0 = off).
const IDLE_SUSPEND_MS = (() => {
  const raw = process.env.AGENT_STUDIO_IDLE_SUSPEND_MS;
  const v = raw ? Number(raw) : NaN;
  return Number.isFinite(v) && v >= 0 ? v : 2 * 60 * 60_000;
})();
const IDLE_SWEEP_MS = Math.min(5 * 60_000, Math.max(1000, IDLE_SUSPEND_MS / 4));

interface SessionRecord {
  meta: SessionMeta;
  acp: any; // AcpSession instance (untyped CJS)
  statusListener?: (event: AcpEvent) => void;
  /** Last event, attach or detach (ms) — the idle sweep's clock. */
  lastActiveAt?: number;
  /** Event seq to continue from when a session suspended for idleness resumes,
   *  so an attached client doesn't drop the replay as already seen. */
  resumeSeq?: number;
}

export class SessionManager {
  private readonly _sessions = new Map<string, SessionRecord>();

  private readonly _onDidChangeSessions = new Emitter<SessionMeta[]>();
  /** Fires whenever the session list or any session's status changes. */
  readonly onDidChangeSessions: Event<SessionMeta[]> = this._onDidChangeSessions.event;

  // Agent-studio MCP tool calls waiting on the desktop app: an app claims one
  // (so two apps attached to this host never both act on it), then responds.
  // When the last app unsubscribes (it quit or its connection dropped), fail
  // whatever it was handling rather than leave those tool calls hanging.
  private readonly _onStudioRequest = new Emitter<StudioRequest>({ onDidRemoveLastListener: () => this._failStudioPending() });
  readonly onStudioRequest: Event<StudioRequest> = this._onStudioRequest.event;
  private readonly _studioPending = new Map<string, { claimed: boolean; resolve: (r: StudioResult) => void; timer: NodeJS.Timeout }>();

  readonly agents: AgentStore;
  readonly accounts = new AccountStore();
  private readonly _agentRuntime: AgentRuntime;
  /** Task-tools sockets of isolated front chats, by session id (see agent-socket.ts). */
  private readonly _agentSockets = new Map<string, { file: string; server: import('net').Server; ready: Promise<void> }>();

  constructor() {
    fs.mkdirSync(STATE_DIR, { recursive: true });
    this.agents = new AgentStore();
    this._agentRuntime = new AgentRuntime({
      agents: this.agents,
      create: (opts) => this.create(opts),
      meta: (sid) => { const r = this._sessions.get(sid); return r ? { ...r.meta } : null; },
      live: (sid) => { const r = this._sessions.get(sid); return r && r.meta.status === 'running' ? r.acp : null; },
      events: (sid) => this._ensureRunning(sid)?.acp.history ?? [],
      prompt: (sid, blocks) => this.prompt(sid, blocks),
      kill: (sid) => { this.kill(sid); },
      newConversation: (sid) => this.newConversation(sid),
    });
    this._loadPersisted();
    if (IDLE_SUSPEND_MS > 0) setInterval(() => this._suspendIdle(), IDLE_SWEEP_MS).unref();
  }

  // ── lifecycle ─────────────────────────────────────────────────────────────

  create(opts: CreateSessionOptions): SessionMeta {
    const id = nanoid(8);
    let name = opts.name;
    if (!name) {
      const base = randomName();
      const taken = new Set([...this._sessions.values()].map((s) => s.meta.name));
      name = taken.has(base) ? `${base}-${id.slice(0, 4)}` : base;
    }
    const cwd = path.resolve(opts.cwd.replace(/^~(?=$|\/)/, os.homedir()));

    const meta: SessionMeta = {
      id, name, mode: 'acp', status: 'running',
      // A name the caller chose is theirs to keep; an auto-generated one yields
      // to Claude's title once it lands.
      titleLocked: !!opts.name,
      cwd, acpSessionId: null, claudeStatus: undefined,
      createdAt: new Date().toISOString(), lastAttachedAt: null,
      ...(opts.agentId ? { agentId: opts.agentId } : {}),
      ...(opts.agentId && opts.agentTask ? { agentTask: opts.agentTask } : {}),
    };
    const acp = this._newAcp(meta);
    const rec: SessionRecord = { meta, acp };
    this._registerStatusMirror(rec);
    this._sessions.set(id, rec);

    acp.start()
      .then(() => { meta.acpSessionId = acp.acpSessionId; this._changed(); })
      .catch((err: any) => {
        acp._emit({ type: 'acp_error', message: `Failed to start Claude (ACP): ${err?.message || err}` });
        meta.status = 'suspended';
        this._changed();
      });

    this._changed();
    return { ...meta };
  }

  // Re-spawn a suspended session's adapter and load its prior conversation.
  private _resume(rec: SessionRecord, seqStart = 0): boolean {
    if (rec.meta.status !== 'suspended') return rec.meta.status === 'running';
    const { meta } = rec;
    const acp = this._newAcp(meta, seqStart);
    rec.acp = acp;
    meta.status = 'running';
    meta.resumedAt = new Date().toISOString();
    delete meta.exitCode;
    this._registerStatusMirror(rec);
    acp.start({ resumeSessionId: meta.acpSessionId })
      .then(() => { delete rec.resumeSeq; meta.acpSessionId = acp.acpSessionId; this._changed(); })
      .catch((err: any) => {
        acp._emit({ type: 'acp_error', message: `Failed to resume Claude (ACP): ${err?.message || err}` });
        // Keep counting from here on the next try, past the error just sent.
        if (rec.resumeSeq !== undefined) rec.resumeSeq = acp._seq ?? rec.resumeSeq;
        meta.status = 'suspended';
        this._changed();
      });
    this._changed();
    return true;
  }

  private _ensureRunning(id: string): SessionRecord | null {
    const rec = this._sessions.get(id);
    if (!rec) return null;
    if (rec.meta.status === 'suspended') {
      // resumeSeq is set by an idle suspend and cleared once the resume succeeds.
      this._resume(rec, rec.resumeSeq ?? 0);
    }
    return rec.meta.status === 'running' ? rec : null;
  }

  // ── queries ───────────────────────────────────────────────────────────────

  list(): SessionMeta[] {
    // An agent's sessions carry its Claude account, so the app can show that
    // account's usage for them. Looked up once per agent per call.
    const accountOf = new Map<string, string | null>();
    return [...this._sessions.values()].map((s) => {
      const agentId = s.meta.agentId;
      if (!agentId) return { ...s.meta };
      if (!accountOf.has(agentId)) accountOf.set(agentId, this.agents.get(agentId)?.accountId ?? null);
      return { ...s.meta, accountId: accountOf.get(agentId) ?? null };
    });
  }

  // All Claude projects on this host with their resumable conversations, read
  // from ~/.claude/projects/ — independent of the sessions this daemon manages.
  listProjects(): Promise<ProjectConversations[]> {
    return listAllProjects();
  }

  // Every skill on this host: personal (~/.claude/skills) + each project's
  // .claude/skills (plus `extraCwd`'s, even if it has no conversations yet).
  // Read straight off disk, independent of managed sessions.
  listSkills(extraCwd?: string): Promise<SkillRef[]> {
    return listSkills(extraCwd);
  }

  // A skill's files (SKILL.md + resources) for the viewer/editor. `dir` is an
  // absolute skill directory reported by listSkills; readSkill confines it to a
  // real .claude/skills root.
  readSkill(dir: string): Promise<SkillFiles> {
    return readSkill(dir);
  }

  // Account + subscription-usage windows for one of this host's Claude logins:
  // `accountId` (accounts.ts), else — or when it no longer exists, as a session
  // then runs on it too (see _childEnv) — the host user's own. Fetched
  // out-of-band (the ACP adapter doesn't forward rate-limit windows); returns
  // nulls when credentials/endpoint are unavailable.
  async getUsage(accountId?: string | null): Promise<AcpUsageDetail> {
    const account = accountId ? this.accounts.get(accountId) : null;
    const env = account ? { ...process.env, CLAUDE_CONFIG_DIR: account.configDir } : process.env;
    const detail: AcpUsageDetail = await getUsageDetail(env);
    // `claude auth status` may be missing or fail; the account's own record
    // still knows its email.
    if (account?.email && !detail.account?.email) {
      detail.account = { ...(detail.account ?? {}), email: account.email };
    }
    return detail;
  }

  snapshot(id: string): AcpSnapshot | null {
    const rec = this._ensureRunning(id);
    if (!rec) return null;
    rec.meta.lastAttachedAt = new Date().toISOString();
    return rec.acp.snapshot();
  }

  // Per-session event stream. Resuming a suspended session on first subscription
  // means the caller sees the replayed history stream in after it fetches the
  // snapshot; the client dedupes by event seq.
  onSessionEvent(id: string): Event<AcpEvent> {
    const rec = this._ensureRunning(id);
    if (!rec) return Event.None;
    const forward = (e: AcpEvent) => emitter.fire(e);
    const emitter = new Emitter<AcpEvent>({
      onWillAddFirstListener: () => { rec.acp.listeners.add(forward); rec.lastActiveAt = Date.now(); },
      onDidRemoveLastListener: () => { rec.acp.listeners.delete(forward); rec.lastActiveAt = Date.now(); },
    });
    return emitter.event;
  }

  // ── ACP operations ──────────────────────────────────────────────────────────

  prompt(id: string, blocks: any[]): void {
    const rec = this._ensureRunning(id);
    rec?.acp.prompt(blocks).catch(() => {});
  }
  // cancel / resolvePermission act on a live turn only — a no-op on a dormant
  // (suspended) adapter is correct, so they don't force a resume.
  cancel(id: string): void { this._sessions.get(id)?.acp.cancel(); }
  resolvePermission(id: string, requestId: string, optionId: string | null): void {
    this._sessions.get(id)?.acp.resolvePermission(requestId, optionId);
  }
  resolveElicitation(id: string, requestId: string, response: unknown): void {
    this._sessions.get(id)?.acp.resolveElicitation(requestId, response);
  }
  // State-changing ops resume a suspended session first, so selecting a mode/model
  // or starting/switching a conversation before the first prompt (e.g. right after
  // a daemon restart) reaches a started adapter instead of being silently dropped.
  setMode(id: string, modeId: string): void { this._ensureRunning(id)?.acp.setMode(modeId); }
  setModel(id: string, modelId: string): void { this._ensureRunning(id)?.acp.setModel(modelId); }
  setEffort(id: string, effortId: string): void { this._ensureRunning(id)?.acp.setEffort(effortId); }
  listConversations(id: string): Promise<AcpConversation[]> {
    const rec = this._sessions.get(id);
    return rec ? rec.acp.listConversations() : Promise.resolve([]);
  }
  newConversation(id: string): void { this._ensureRunning(id)?.acp.newConversation().catch(() => {}); }
  resumeConversation(id: string, sessionId: string): void {
    this._ensureRunning(id)?.acp.resumeConversation(sessionId).catch(() => {});
  }

  rename(id: string, name: string): SessionMeta | null {
    const rec = this._sessions.get(id);
    if (!rec) return null;
    rec.meta.name = name;
    rec.meta.titleLocked = true;
    this._changed();
    return { ...rec.meta };
  }

  // Ask Claude to recap the conversation into a fresh title, out-of-band (no turn
  // injected into the session). Adopts the result like a manual rename — it
  // becomes user-owned, so Claude's own auto-titles won't override it. Returns
  // the updated meta, or null if the session is gone or a title couldn't be made
  // (empty conversation, missing/expired credentials, API failure).
  async regenerateTitle(id: string): Promise<SessionMeta | null> {
    const rec = this._sessions.get(id);
    if (!rec) return null;
    const title = await generateTitle({
      cwd: rec.meta.cwd, acpSessionId: rec.meta.acpSessionId, configDir: rec.acp._env?.CLAUDE_CONFIG_DIR,
      // An isolated session's login is in its account's folder (see _newAcp).
      authDir: rec.acp._catalogEnv ? (rec.acp._catalogEnv.CLAUDE_CONFIG_DIR ?? null) : undefined,
    });
    if (!title) return null;
    // Re-check: the session may have been killed while the request was in flight.
    if (!this._sessions.has(id)) return null;
    rec.meta.name = title;
    rec.meta.titleLocked = true;
    this._changed();
    return { ...rec.meta };
  }

  kill(id: string): boolean {
    const rec = this._sessions.get(id);
    if (!rec) return false;
    try { rec.acp.kill(); } catch { /* ignore */ }
    this._sessions.delete(id);
    this._closeAgentSocket(id);
    // An agent outlives its sessions: forget the session, keep the agent.
    const agentId = rec.meta.agentId;
    if (agentId && this.agents.get(agentId)?.frontSid === id) this.agents.setFrontSid(agentId, null);
    if (agentId) this._agentRuntime.onSessionGone(rec.meta);
    this._changed();
    return true;
  }

  // Restart a session's adapter to pick up host-side config that's only read at
  // adapter spawn — most usefully newly-added MCP servers, which the Claude ACP
  // adapter loads from the host's config files (not injected by us). Kills the
  // current adapter child and re-spawns it via the resume path, so the prior
  // conversation is reloaded by acpSessionId and history is preserved. Any
  // in-flight turn is dropped by the kill.
  restart(id: string): boolean {
    const rec = this._sessions.get(id);
    if (!rec) return false;
    // Detach this adapter's status mirror before killing it: the child's 'exit'
    // fires asynchronously, and its listener would otherwise flip the freshly
    // resumed session's status back to 'suspended' after _resume set 'running'.
    if (rec.statusListener) { try { rec.acp.listeners.delete(rec.statusListener); } catch { /* ignore */ } }
    // Carry the event seq over: an attached browser dedupes on it, so a fresh
    // adapter counting from 0 again would have its replay and every new event
    // dropped as already-seen until it passed the old thread's last seq.
    const seqStart = rec.acp._seq ?? 0;
    try { rec.acp.kill(); } catch { /* ignore */ }
    rec.meta.status = 'suspended';
    delete rec.meta.claudeStatus;
    delete rec.meta.schedule;
    return this._resume(rec, seqStart);
  }

  // Suspend every live session (daemon shutdown): the adapters exit but the
  // conversations remain resumable by acpSessionId on next attach.
  suspendAll(): void {
    for (const rec of this._sessions.values()) {
      if (rec.meta.status === 'running') {
        try { rec.acp.kill(); } catch { /* ignore */ }
        rec.meta.status = 'suspended';
        delete rec.meta.claudeStatus;
        delete rec.meta.schedule;
      }
    }
    this._persist();
  }

  /** Per-session retained-history sizes, largest first, for the daemon's memory log. */
  memoryStats(): { total: number; running: number; events: number; bytes: number; top: { id: string; name: string; status: string; events: number; bytes: number }[] } {
    const rows = [...this._sessions.values()].map((r) => {
      const h = r.acp?.historyStats?.() ?? { events: 0, bytes: 0 };
      return { id: r.meta.id, name: r.meta.name, status: r.meta.status, events: h.events, bytes: h.bytes };
    });
    rows.sort((a, b) => b.bytes - a.bytes);
    return {
      total: rows.length,
      running: rows.filter((r) => r.status === 'running').length,
      events: rows.reduce((n, r) => n + r.events, 0),
      bytes: rows.reduce((n, r) => n + r.bytes, 0),
      top: rows.slice(0, 5),
    };
  }

  // ── idle suspension ─────────────────────────────────────────────────────────

  /** Why a running session must stay up, or null if it can be suspended. */
  private _busyReason(rec: SessionRecord, now: number): string | null {
    const acp = rec.acp;
    if (rec.meta.status !== 'running' || !acp?.alive || !acp.isReady) return 'not running';
    if (now - (rec.lastActiveAt ?? now) < IDLE_SUSPEND_MS) return 'recently active';
    for (const l of acp.listeners) if (l !== rec.statusListener) return 'attached';
    if (acp.claudeStatus === 'working' || acp.claudeStatus === 'waiting') return 'busy';
    if (acp._promptInFlight || acp._activeTasks?.size || acp._openTasks?.size || acp._pending?.size || acp._pendingElicit?.size) return 'busy';
    // Armed wake-ups (a /loop, a cron) live in the adapter process.
    if (acp.schedule || rec.meta.schedule) return 'scheduled';
    return null;
  }

  private _suspendIdle(): void {
    const now = Date.now();
    let changed = false;
    for (const rec of this._sessions.values()) {
      if (this._busyReason(rec, now) !== null) continue;
      const { meta } = rec;
      // Detach the status mirror first so the adapter's async 'exit' can't
      // touch the meta, then swap in a dormant AcpSession so the old one (and
      // its history) can be collected. Resume works as after a daemon restart.
      if (rec.statusListener) { try { rec.acp.listeners.delete(rec.statusListener); } catch { /* ignore */ } }
      rec.resumeSeq = rec.acp._seq ?? 0;
      try { rec.acp.kill(); } catch { /* ignore */ }
      rec.acp = this._newAcp(meta);
      this._registerStatusMirror(rec);
      meta.status = 'suspended';
      delete meta.claudeStatus;
      delete meta.schedule;
      changed = true;
      process.stderr.write(`${new Date().toISOString()} suspended idle session ${meta.id} (${meta.name})\n`);
    }
    if (changed) this._changed();
  }

  // ── internals ───────────────────────────────────────────────────────────────

  // Keep an internal listener on the acp session that mirrors status/reset/exit
  // onto persisted metadata and broadcasts session-list changes.
  private _registerStatusMirror(rec: SessionRecord): void {
    const { meta, acp } = rec;
    rec.lastActiveAt = Date.now();
    const listener = (event: AcpEvent) => {
      rec.lastActiveAt = Date.now();
      if (meta.agentId) this._agentRuntime.onEvent(meta, event);
      if (event.type === 'acp_status') {
        const next = event.claudeStatus as ClaudeStatus | undefined;
        if (meta.claudeStatus !== next) {
          if (next === undefined) delete meta.claudeStatus; else meta.claudeStatus = next;
          this._changed();
        }
      } else if (event.type === 'acp_schedule') {
        // Wake-ups the session armed for itself (a /loop, a cron). Mirrored onto
        // the meta so the session list can flag it without attaching, and — like
        // claudeStatus — never restored from disk, since the jobs live only in
        // the adapter process.
        const next = event.schedule as SessionSchedule | null | undefined;
        if (next) meta.schedule = next; else delete meta.schedule;
        this._changed();
      } else if (event.type === 'acp_title') {
        // Claude generated a conversation title — adopt it as the session name
        // unless the user has claimed the name themselves.
        const title = String(event.title || '').trim();
        if (title && !meta.titleLocked && meta.name !== title) {
          meta.name = title;
          this._changed();
        }
      } else if (event.type === 'acp_stop' && meta.agentId && !meta.agentTask) {
        // Snapshot the agent's home (ROLE.md, MEMORY.md, state/) after each
        // turn, so what it changed can be reviewed and rolled back.
        void this.agents.commit(meta.agentId, `After a turn in ${meta.name}`);
      } else if (event.type === 'acp_reset') {
        meta.acpSessionId = event.acpSessionId;
        delete meta.claudeStatus;
        delete meta.schedule;
        this._changed();
      } else if (event.type === 'exit') {
        if (meta.status === 'running') meta.status = 'suspended';
        delete meta.claudeStatus;
        delete meta.schedule;
        this._changed();
      }
    };
    acp.listeners.add(listener);
    rec.statusListener = listener;
  }

  // A dormant AcpSession for a session's meta. An agent's sessions append the
  // agent's rules, role and memory to the system prompt, read fresh at every
  // session/new and session/load.
  private _newAcp(meta: SessionMeta, seqStart = 0): any {
    const { agentId, agentTask } = meta;
    return new AcpSession({
      cwd: meta.cwd,
      env: this._childEnv(meta.id, agentId),
      // The model list is fetched with the account's real login (an isolated
      // session's private config folder only gets it mounted inside its box).
      catalogEnv: this._childEnv(meta.id, agentId, { real: true }),
      seqStart,
      mcpServers: this._mcpServers(meta),
      systemPrompt: agentId ? () => this.agents.systemPrompt(agentId, agentTask) : null,
      sessionOptions: agentId ? () => this.agents.sessionOptions(agentId, agentTask) : null,
      launch: agentId ? (argv: string[]) => this._isolationLaunch(meta, argv) : null,
    });
  }

  /** For an isolated agent's session: the box to start its adapter in (null
   *  when the agent isn't isolated). Rejects when the box can't be built, and
   *  the session then fails to start with that message. */
  private async _isolationLaunch(meta: SessionMeta, argv: string[]): Promise<IsolationLaunch | null> {
    const agentId = meta.agentId!;
    if (!this.agents.get(agentId)?.isolated) return null;
    const real = this._childEnv(meta.id, agentId, { real: true });
    const realConfigDir = configDirOf(real);
    const realClaudeJson = real.CLAUDE_CONFIG_DIR ? path.join(realConfigDir, '.claude.json') : path.join(os.homedir(), '.claude.json');
    let socket: string | null = null;
    if (!meta.agentTask) {
      let s = this._agentSockets.get(meta.id);
      if (!s) {
        const file = this.agents.isolationSocket(agentId, meta.id);
        const { server, ready } = serveAgentSocket(file, (tool, args) => this._agentRuntime.handle(meta.id, tool, args));
        s = { file, server, ready };
        this._agentSockets.set(meta.id, s);
      }
      await s.ready.catch((err) => {
        this._closeAgentSocket(meta.id);
        throw new Error(`Isolated mode can't start: the task-tools socket failed (${err?.message || err}). The session was not started.`);
      });
      socket = s.file;
    }
    return this.agents.isolationLaunch(agentId, meta.agentTask, { argv, realConfigDir, realClaudeJson, socket });
  }

  private _closeAgentSocket(sid: string): void {
    const s = this._agentSockets.get(sid);
    if (!s) return;
    this._agentSockets.delete(sid);
    closeAgentSocket(s.server, s.file);
  }

  // ── agents ──────────────────────────────────────────────────────────────────

  /** This host's agents. frontSid is cleared when that session is gone. */
  listAgents(): AgentInfo[] {
    return this.agents.list().map((a) => ({
      ...a,
      frontSid: a.frontSid && !this._sessions.has(a.frontSid) ? null : a.frontSid,
      openTasks: this.agents.tasks(a.id).filter((t) => !t.finishedAt).length,
    }));
  }

  /** Creates an agent and its front chat, and starts the setup interview. */
  createAgent(opts: CreateAgentOptions): { agent: AgentInfo; session: SessionMeta } {
    const agent = this.agents.create(opts);
    const session = this._startFrontChat(agent);
    return { agent: { ...agent, frontSid: session.id }, session };
  }

  /** The agent's front chat, starting a new one if it has none. */
  openAgent(id: string): SessionMeta {
    const agent = this.agents.get(id);
    if (!agent) throw new Error(`Unknown agent ${id}`);
    this.agents.ensureHome(id);
    const rec = agent.frontSid ? this._sessions.get(agent.frontSid) : undefined;
    return rec ? { ...rec.meta } : this._startFrontChat(agent);
  }

  /** Updates the agent's settings (allowed folders, gh). A session only picks
   *  them up when its adapter starts, so returns the agent's live sessions that are free to
   *  restart now; the caller restarts them (it re-wires their events), like
   *  setController. A session mid-turn keeps the old folders until it restarts. */
  updateAgent(id: string, settings: AgentSettings): { agent: AgentInfo; restart: string[] } {
    if (settings.accountId && !this.accounts.get(settings.accountId)) throw new Error('That Claude account no longer exists.');
    const before = this.agents.get(id);
    const agent = this.agents.updateSettings(id, settings);
    // Another account, or isolated mode on or off, means another config
    // folder: take the agent's transcripts along so its sessions resume where they were.
    const from = before ? this._agentConfigDir(before) : null;
    const to = this._agentConfigDir(agent);
    if (from && path.resolve(from) !== path.resolve(to)) {
      const cwds = new Set([...this._sessions.values()].filter((r) => r.meta.agentId === id).map((r) => r.meta.cwd));
      cwds.add(agent.home);
      for (const cwd of cwds) copyTranscripts(cwd, from, to);
      // Sessions carry their agent's account (see list()): re-announce them.
      this._changed();
    }
    if (before && before.isolated !== agent.isolated) {
      process.stderr.write(`${new Date().toISOString()} [isolation] ${agent.name} (${id}): isolated mode ${agent.isolated ? 'on' : 'off'}\n`);
    }
    const restart: string[] = [];
    for (const rec of this._sessions.values()) {
      if (rec.meta.agentId !== id || rec.meta.status !== 'running') continue;
      if (rec.acp._promptInFlight || rec.meta.claudeStatus === 'working' || rec.meta.claudeStatus === 'waiting') continue;
      restart.push(rec.meta.id);
    }
    return { agent, restart };
  }

  // ── Claude accounts ─────────────────────────────────────────────────────────

  listAccounts(): ClaudeAccount[] { return this.accounts.list(); }
  createAccount(name: string): ClaudeAccount { return this.accounts.create(name); }
  accountLoginCommand(id: string): string { return this.accounts.loginCommand(id); }
  /** Refuses while an agent uses it. */
  removeAccount(id: string): boolean {
    const users = this.agents.list().filter((a) => a.accountId === id).map((a) => a.name);
    if (users.length) throw new Error(`Still used by ${users.join(', ')}. Move ${users.length === 1 ? 'it' : 'them'} to another account first.`);
    return this.accounts.remove(id);
  }

  /** An agent's task tool call (see agent-tasks.ts). */
  agentRequest(callerSid: string, tool: string, args: Record<string, unknown>): Promise<StudioResult> {
    return this._agentRuntime.handle(callerSid, tool, args || {});
  }

  /** Restart the agent's front chat now, after a memory flush. */
  rotateAgent(id: string): boolean {
    return this._agentRuntime.rotateNow(id);
  }

  /** Ends the agent's sessions and moves its home to agents/.trash.
   *  Task worktrees move along with the home (uncommitted work included); the
   *  repos outside the home they were made from then get `git worktree prune`,
   *  so they don't keep entries for folders that are gone. Branches are kept. */
  async deleteAgent(id: string): Promise<boolean> {
    const agent = this.agents.get(id);
    if (!agent) return false;
    const outside = [...new Set(
      this.agents.tasks(id)
        .filter((t) => t.worktree && t.repo && !isWithin(t.repo, agent.home))
        .map((t) => t.repo!),
    )];
    for (const rec of [...this._sessions.values()]) {
      if (rec.meta.agentId === id) this.kill(rec.meta.id);
    }
    // Its isolated-mode folder goes with it (kill closed the sockets in it).
    if (!this.agents.remove(id)) return false;
    await Promise.all(outside.filter((repo) => fs.existsSync(repo)).map((repo) =>
      new Promise<void>((resolve) => {
        execFile('git', ['worktree', 'prune'], { cwd: repo, timeout: 30_000, env: { ...process.env, GIT_TERMINAL_PROMPT: '0' } },
          (e) => {
            if (e) console.error(`[agents] git worktree prune in ${repo} failed: ${e.message}`);
            resolve();
          });
      })));
    return true;
  }

  private _startFrontChat(agent: AgentInfo): SessionMeta {
    const session = this.create({ cwd: agent.home, name: agent.name, agentId: agent.id });
    this.agents.setFrontSid(agent.id, session.id);
    // A new agent opens with its setup interview; the kickoff gets it talking.
    if (!agent.setupDone) this.prompt(session.id, [{ type: 'text', text: kickoffMessage(agent) }]);
    else this._agentRuntime.frontOpened(agent.id);
    return session;
  }

  /** A session's env. An isolated agent's sessions use its private config
   *  folder (inside and outside the box, so transcripts are found); `real`
   *  gives the account's own folder instead. */
  private _childEnv(sid: string, agentId?: string, opts: { real?: boolean } = {}): NodeJS.ProcessEnv {
    const extraBins = [
      path.dirname(process.execPath),
      path.join(os.homedir(), '.local', 'bin'),
      path.join(os.homedir(), '.npm-global', 'bin'),
    ];
    const parts = [...extraBins, process.env.PATH || ''].filter(Boolean);
    const env: NodeJS.ProcessEnv = { ...process.env, PATH: parts.join(path.delimiter), AGENT_STUDIO_SID: sid };
    // An agent set to another Claude account runs on that account's config folder.
    const agent = agentId ? this.agents.get(agentId) : null;
    const account = agent?.accountId ? this.accounts.get(agent.accountId) : null;
    if (account) env.CLAUDE_CONFIG_DIR = account.configDir;
    if (agent?.isolated && !opts.real) env.CLAUDE_CONFIG_DIR = this.agents.isolatedConfigDir(agent.id);
    return env;
  }

  /** The Claude config folder an agent's sessions keep transcripts in. */
  private _agentConfigDir(agent: AgentInfo): string {
    if (agent.isolated) return this.agents.isolatedConfigDir(agent.id);
    return configDirOf(agent.accountId ? { CLAUDE_CONFIG_DIR: this.accounts.get(agent.accountId)?.configDir } : {});
  }

  // The MCP servers a session gets. Only the controller session gets
  // agent-studio, which lets its agent list, read, prompt, and start sessions
  // across all hosts (see studio-mcp.ts) — one session, so agents can't drive
  // each other in loops or spawn sessions that spawn more. It runs under the
  // daemon's own node and talks back over the daemon socket, so it needs no
  // ports. Only the engine the desktop app runs on its own machine offers it
  // (ensureDaemon's studioMcp sets AGENT_STUDIO_MCP=1).
  //
  // An agent's front chat gets `agent`, the same script in agent mode: its task
  // tools, answered by this engine (agentRequest), so on any host.
  private _mcpServers(meta: SessionMeta): any[] {
    if (!fs.existsSync(STUDIO_MCP_SCRIPT)) return [];
    const server = (name: string, extra: { name: string; value: string }[] = []) => {
      const env = [
        { name: 'AGENT_STUDIO_SID', value: meta.id },
        { name: 'AGENT_STUDIO_SOCKET', value: SOCKET_PATH },
        ...extra,
      ];
      // The daemon may be Electron running as node; the server must be too.
      if (process.env.ELECTRON_RUN_AS_NODE) env.push({ name: 'ELECTRON_RUN_AS_NODE', value: '1' });
      return { name, command: process.execPath, args: [STUDIO_MCP_SCRIPT], env };
    };
    const servers: any[] = [];
    // An isolated agent's box never sees the daemon socket: no controller
    // server, and its `agent` server talks over the narrow task-tools socket.
    const isolated = !!meta.agentId && !!this.agents.get(meta.agentId)?.isolated;
    if (meta.controller && process.env.AGENT_STUDIO_MCP === '1' && !isolated) servers.push(server('agent-studio'));
    if (meta.agentId && !meta.agentTask) {
      const extra = [{ name: 'AGENT_STUDIO_AGENT_ID', value: meta.agentId }];
      if (isolated) {
        const s = server('agent', [...extra, { name: 'AGENT_STUDIO_AGENT_SOCKET', value: this.agents.isolationSocket(meta.agentId, meta.id) }]);
        s.env = s.env.filter((e: { name: string }) => e.name !== 'AGENT_STUDIO_SOCKET');
        servers.push(s);
      } else servers.push(server('agent', extra));
    }
    return servers;
  }

  /** Make `id` the controller session (null = none), clearing any other. The
   *  role only reaches an adapter at spawn, so returns the ids whose role
   *  changed; the caller restarts the live ones (it re-wires their events). */
  setController(id: string | null): string[] {
    if (id && !this._sessions.has(id)) throw new Error(`Unknown session ${id}`);
    const changed: string[] = [];
    for (const rec of this._sessions.values()) {
      const want = rec.meta.id === id;
      if (!!rec.meta.controller === want) continue;
      if (want) rec.meta.controller = true;
      else delete rec.meta.controller;
      changed.push(rec.meta.id);
    }
    if (changed.length) this._changed();
    return changed;
  }

  // ── agent-studio MCP relay ────────────────────────────────────────────────
  // A session's MCP server calls studioRequest; the desktop app, subscribed to
  // onStudioRequest, claims and answers it. The app does the work because only
  // it is connected to every host.

  studioRequest(callerSid: string, tool: string, args: Record<string, unknown>): Promise<StudioResult> {
    if (!this._onStudioRequest.hasListeners()) {
      return Promise.resolve({
        isError: true,
        text: 'The Agent Studio desktop app is not connected to this host right now, so sessions cannot be controlled. Open Agent Studio (and connect this host) and try again.',
      });
    }
    const id = nanoid(10);
    return new Promise<StudioResult>((resolve) => {
      const timer = setTimeout(() => {
        this._studioPending.delete(id);
        resolve({ isError: true, text: 'Agent Studio did not answer in time.' });
      }, STUDIO_REQUEST_TIMEOUT_MS);
      this._studioPending.set(id, { claimed: false, resolve, timer });
      this._onStudioRequest.fire({ id, callerSid, tool, args: args || {} });
    });
  }

  /** First caller wins; later apps get false and must not act on the request. */
  studioClaim(id: string): boolean {
    const p = this._studioPending.get(id);
    if (!p || p.claimed) return false;
    p.claimed = true;
    return true;
  }

  private _failStudioPending(): void {
    for (const id of [...this._studioPending.keys()]) {
      this.studioRespond(id, { isError: true, text: 'Agent Studio disconnected before it could finish this.' });
    }
  }

  studioRespond(id: string, result: StudioResult): void {
    const p = this._studioPending.get(id);
    if (!p) return;
    this._studioPending.delete(id);
    clearTimeout(p.timer);
    p.resolve(result);
  }

  private _changed(): void {
    this._persist();
    this._onDidChangeSessions.fire(this.list());
  }

  private _persist(): void {
    try {
      const data = [...this._sessions.values()].map((s) => s.meta);
      fs.writeFileSync(SESSIONS_FILE, JSON.stringify(data, null, 2));
    } catch { /* best effort */ }
  }

  private _loadPersisted(): void {
    try {
      if (!fs.existsSync(SESSIONS_FILE)) return;
      const saved: SessionMeta[] = JSON.parse(fs.readFileSync(SESSIONS_FILE, 'utf8'));
      for (const meta of saved) {
        if (this._sessions.has(meta.id)) continue;
        if (meta.status === 'running') meta.status = 'suspended'; // was live when daemon stopped
        delete meta.claudeStatus;
        delete meta.schedule;
        // Recreate a dormant AcpSession; it spawns lazily on first attach (_resume).
        const acp = this._newAcp(meta);
        const rec: SessionRecord = { meta, acp };
        this._registerStatusMirror(rec);
        this._sessions.set(meta.id, rec);
      }
    } catch { /* ignore malformed state */ }
  }
}
