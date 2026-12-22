'use strict';

// Drives a Claude Code session over the Agent Client Protocol (ACP) instead of
// a raw PTY. Spawns the @agentclientprotocol/claude-agent-acp adapter as a
// stdio subprocess, speaks JSON-RPC to it via @agentclientprotocol/sdk's
// ClientSideConnection, and surfaces structured events to listeners using the
// same listener contract the PTY path uses (so SessionManager can treat both
// kinds of session alike).
//
// Events pushed to listeners (and replayed from history on attach):
//   { type: 'acp_user', blocks }                 — echo of the user's own prompt
//   { type: 'acp_update', update }               — raw ACP session/update payload
//   { type: 'acp_permission', requestId, request, resolved? } — pending tool permission
//   { type: 'acp_stop', stopReason }             — a prompt turn finished
//   { type: 'acp_status', claudeStatus }         — derived status change (not stored)
//   { type: 'acp_usage', usage }                 — latest context-window usage (not stored)
//   { type: 'acp_mcp', mcpServers }              — the session's MCP servers + status (not stored)
//   { type: 'acp_schedule', schedule }           — wake-ups this session has armed (not stored)
//   { type: 'acp_title', title }                 — Claude's generated conversation title (not stored)
//   { type: 'acp_error', message }               — adapter/turn error
//   { type: 'exit', code }                       — adapter subprocess exited

const { spawn } = require('child_process');
const { Writable, Readable } = require('stream');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { nanoid } = require('nanoid');
const { peekModelCatalog } = require('./model-catalog.cjs');
const { readProjectTitles } = require('./ai-titles.cjs');

const MAX_HISTORY = 5000; // cap retained thread events for replay
// …and their approximate total size. A session's history lives in the daemon
// for as long as the session does, so this is per-session resident memory.
const MAX_HISTORY_BYTES = 32 * 1024 * 1024;

// Updates whose text is merged into the previous stored event (see _mergeChunk).
const CHUNK_UPDATES = new Set(['agent_message_chunk', 'agent_thought_chunk', 'user_message_chunk']);
const CHUNK_UPDATE_KEYS = new Set(['sessionUpdate', 'content', 'messageId']);

// The text of a plain text-chunk event, or null if it isn't one (images, extra
// fields, …) — anything unusual is stored as-is rather than merged.
function chunkText(item) {
  const u = item && item.type === 'acp_update' && item.update;
  if (!u || !CHUNK_UPDATES.has(u.sessionUpdate)) return null;
  for (const k of Object.keys(u)) if (!CHUNK_UPDATE_KEYS.has(k)) return null;
  const c = u.content;
  if (!c || c.type !== 'text' || typeof c.text !== 'string') return null;
  for (const k of Object.keys(c)) if (k !== 'type' && k !== 'text') return null;
  return c.text;
}

// After a turn's prompt() resolves, the adapter keeps forwarding session updates
// for autonomous background work (task-notification followups / draining
// sub-agents — adapter issue #773). We reflect that as 'working'; this is how
// long the stream must stay quiet (with no tool calls outstanding) before we
// drop back to idle. This is only a FALLBACK: when the adapter forwards the SDK's
// authoritative session_state_changed events (see SDK_STATE_FILTER) they drive the
// status directly and this debounce stands down.
const BACKGROUND_IDLE_MS = 3000;

// Safety net that bounds how long the status may stay 'working' for an outstanding
// detached task. The normal path never relies on it: a background task's terminal
// task_notification (and the follow-up turn it triggers) clears the hold. It only
// fires when that terminal signal never arrives — a dropped message, or a task torn
// down without one. It re-arms (heartbeat) on every task lifecycle message, so an
// actively-reporting monitor/subagent keeps it at bay; but a plain run_in_background
// Bash task streams output to a file, not as heartbeats, so a long *silent* build
// only has this fixed window before we give up on it. Hence sized WELL ABOVE
// realistic background-task durations: the cost of firing too early (a spurious
// idle/"done" mid-task) is far worse — and hits the common case — than the cost of
// firing too late (a rare wedged status lingering a few extra minutes). Cancels and
// teardowns clear the tracking directly, so this is really just the lost-message net.
const BG_TASK_WATCHDOG_MS = 20 * 60 * 1000;

// Whether a settled background task's terminal status hands control back to the
// agent (starting a follow-up turn). 'completed'/'failed' deliver output and
// re-invoke; 'stopped'/'killed' (user/agent cancelled it) do not. This decides
// whether we wait for the follow-up turn's SDK idle to settle status, or settle now.
function reInvokes(status) { return status === 'completed' || status === 'failed'; }

// Ask the adapter (claude-agent-acp) to forward the SDK system messages we drive
// status from, as `_claude/sdkMessage` ext-notifications:
//
// - `session_state_changed` — its `state` ('idle' | 'running' | 'requires_action')
//   is the SDK's authoritative turn-over signal: 'idle' fires only after held-back
//   results flush and the background-AGENT loop exits, so it tells us when the
//   FOREGROUND turn (incl. draining sub-agents) has fully settled.
// - `task_started` / `task_notification` / `task_updated` — the lifecycle of
//   BACKGROUNDED tasks (a `run_in_background` Bash command, or any foreground task
//   sent to the background with Ctrl+B). These outlive the turn: the SDK reports the
//   session 'idle' the moment the foreground turn ends, but the detached task keeps
//   running and only later fires a `task_notification` (which re-invokes the agent).
//   Without them the status would read 'idle' while a background monitor/build is
//   still running. We keep the status 'working' until every started task settles.
//
// The adapter ignores task_* in its own switch, so this filter is the only way to
// see them. Unknown to older adapters, which ignore the meta and leave us on the
// debounce fallback (which never learns about detached tasks — a known limitation).
const SDK_STATE_FILTER = [
  { type: 'system', subtype: 'session_state_changed' },
  // Per-turn session metadata; we only read its mcp_servers (see _onInit).
  { type: 'system', subtype: 'init' },
  { type: 'system', subtype: 'task_started' },
  { type: 'system', subtype: 'task_notification' },
  { type: 'system', subtype: 'task_updated' },
  { type: 'system', subtype: 'task_progress' }, // heartbeat only — re-arms the watchdog
];

// The `_meta` every session-creation call passes so the adapter forwards SDK state
// (see SDK_STATE_FILTER). Shared so newSession/loadSession — including the
// conversation-switch paths — stamp it identically; a session created without it
// won't forward state, and if `_sdkStateAuthoritative` is already latched on the
// debounce fallback is suppressed too, stranding the status at 'working'.
const SDK_STATE_META = { claudeCode: { emitRawSDKMessages: SDK_STATE_FILTER } };

// The tools the agent uses to schedule its own future wake-ups: `/loop` without
// an interval self-paces with ScheduleWakeup, while `/loop <interval>` and
// one-shot reminders ("remind me at 3pm") go through CronCreate. Neither ACP nor
// the SDK reports this state — the SDK exposes a session's crons only in a Stop
// hook payload (`session_crons`) — so we derive it from the tool stream, which
// carries the tool name in `_meta.claudeCode.toolName` (see _trackSchedule).
const SCHEDULE_TOOLS = new Set(['ScheduleWakeup', 'CronCreate', 'CronDelete']);

// How long past its computed fire time a one-shot cron stays on the session
// before we assume it fired (they auto-delete on firing, so no CronDelete ever
// arrives to clear it). Crons only fire while the REPL is idle, so a job whose
// turn is busy fires late and the indicator clears a little early — preferable
// to a reminder badge that outlives the reminder.
const ONE_SHOT_GRACE_MS = 5 * 60 * 1000;

// Same idea for a self-paced /loop: each wake-up re-arms the next one, so a loop
// that has passed its wake time by this much has ended without a `stop: true`
// (interrupted, or the agent just stopped calling ScheduleWakeup). Sized above a
// long turn, since the re-arm only happens once the woken turn finishes.
const LOOP_STALE_MS = 15 * 60 * 1000;

// The job id CronCreate reports back ("Scheduled one-shot task 1f54979c (…)"),
// so a later CronDelete — which names the job by that id — removes the right
// entry. Falls back to the tool-call id when the wording changes on us.
function jobIdFromResult(text) {
  const m = /\b[0-9a-f]{8}\b/.exec(String(text || ''));
  return m ? m[0] : null;
}

// Fire time of a one-shot cron, when its expression pins one: minute, hour,
// day-of-month and month are all literal for a "remind me at X" job, which is
// enough to date it (the year is implied — next occurrence, this year or next).
// Returns null for anything else, including recurring expressions.
function oneShotFireAt(expr) {
  const parts = String(expr || '').trim().split(/\s+/);
  if (parts.length !== 5) return null;
  const [minute, hour, dom, month] = parts.slice(0, 4).map((p) => (/^\d+$/.test(p) ? Number(p) : NaN));
  if (![minute, hour, dom, month].every(Number.isInteger)) return null;
  const now = new Date();
  for (const year of [now.getFullYear(), now.getFullYear() + 1]) {
    const at = new Date(year, month - 1, dom, hour, minute, 0, 0).getTime();
    if (at >= now.getTime() - ONE_SHOT_GRACE_MS) return at;
  }
  return null;
}

// The text of a tool_call update's content blocks — for the scheduling tools the
// adapter has no special rendering for, this is the raw tool result.
function toolResultText(update) {
  const out = [];
  for (const c of update.content || []) {
    if (c && c.type === 'content' && c.content && c.content.type === 'text') out.push(c.content.text);
  }
  return out.join('\n');
}

// Fields of a session/update that no client reads: the tool's raw input and
// output, and the adapter's _meta (which repeats the SDK tool response — e.g. a
// whole original file for an Edit). Only the live tracking above (_trackSchedule)
// looks at them, before this runs. Dropping them from what's stored and fanned
// out roughly halves a thread's retained history.
const UNUSED_UPDATE_FIELDS = ['rawInput', 'rawOutput', '_meta'];

function slimUpdate(update) {
  if (!update || typeof update !== 'object') return update;
  if (!UNUSED_UPDATE_FIELDS.some((k) => k in update)) return update;
  const out = { ...update };
  for (const k of UNUSED_UPDATE_FIELDS) delete out[k];
  return out;
}

// The SDK is ESM-only; agentnode is CommonJS. Load it lazily via dynamic import.
let _sdkPromise = null;
function loadSdk() {
  if (!_sdkPromise) _sdkPromise = import('@agentclientprotocol/sdk');
  return _sdkPromise;
}

// Absolute path to the adapter's entry module, resolved from our dependency.
function adapterEntry() {
  const pkgJson = require.resolve('@agentclientprotocol/claude-agent-acp/package.json');
  return path.join(path.dirname(pkgJson), 'dist', 'index.js');
}

class AcpSession {
  constructor({ cwd, env, seqStart = 0, mcpServers = [], systemPrompt = null, sessionOptions = null, initialMode = null }) {
    this.cwd = cwd;
    this._env = env || process.env;
    this._mcpServers = mcpServers;   // ACP McpServer[] every session/new + session/load passes
    // () => string | null: text appended to Claude Code's system prompt, read
    // fresh at every session/new + session/load (an agent's role and memory
    // change between conversations). null = Claude Code's prompt unchanged.
    this._systemPrompt = systemPrompt;
    // () => object | null: Claude Code options for the adapter's
    // _meta.claudeCode.options (an agent's working folders and the settings
    // that confine it to them), read fresh at every session/new + session/load.
    this._sessionOptions = sessionOptions;
    // () => string | null: the permission mode to put the session in after
    // every session/new + session/load (an agent's sessions: 'auto'), read
    // fresh each time. null = the adapter's choice (settings or transcript).
    this._initialMode = initialMode;
    this._modeUpdates = 0;           // current_mode_update notifications seen (see _applyInitialMode)
    this.listeners = new Set();     // shared with the SessionManager session record
    this.history = [];               // ordered thread events for replay on attach
    this._historySizes = [];         // approx JSON size of each history entry (parallel array)
    this._historyBytes = 0;          // sum of _historySizes
    this.claudeStatus = undefined;   // undefined = idle/never-prompted (green), like PTY
    this.acpSessionId = null;
    this.modeState = null;           // { currentModeId, availableModes:[{id,name,description}] }
    this.availableCommands = [];     // [{ name, description, input? }] — slash commands
    this.model = null;               // current model id (from configOptions, transcript fallback)
    this.modelState = null;          // { currentModelId, availableModels:[{id,name,description}] }
    this.effortState = null;         // { currentEffortId, availableEfforts:[{id,name,description}] } — null when the model has no effort levels
    this.usage = null;               // { used, size, cost? } — latest context-window occupancy
    this.mcpServers = null;          // [{ name, status, source? }] from the SDK's per-turn init — null until the first turn
    this.schedule = null;            // { loop?, crons: [] } — future wake-ups this session has armed (null = none); see _trackSchedule
    this._lastTitle = null;          // last ai-title emitted, to dedupe acp_title events
    this._titleWatcher = null;       // fs.watch on the project dir → picks up ai-title whenever Claude writes it
    this._titleDebounce = null;
    this.alive = false;
    this.isReady = false;            // true once initialize + new/loadSession has resolved (note: ready() is a method)
    this._resumeRequested = false;   // true when started via resume (history will replay)

    this._conn = null;
    this._child = null;
    this._ready = null;              // resolves once initialize + new/loadSession done
    this._loadSupported = false;
    this._pending = new Map();       // requestId -> resolve(outcome) — permission prompts
    this._pendingElicit = new Map(); // requestId -> resolve(response) — elicitation forms
    this._seq = seqStart;            // monotonic id per stored event (browser dedupes on it)
    this._seqBase = seqStart;        // first seq of this thread — a restarted adapter continues the old one's numbering
    this._promptInFlight = false;    // true while a prompt() turn owns the status
    this._hasPrompted = false;       // true once the user has sent a prompt this life (gates background-activity tracking off during resume replay)
    this._bgIdleTimer = null;        // debounce back to idle after post-turn background work drains
    this._openToolCalls = new Set(); // tool calls announced but not yet resolved
    this._sdkStateAuthoritative = false; // true once the adapter forwards SDK session_state_changed — then it drives status and the debounce stands down
    this._pendingRun = false;        // a prompt was sent but its SDK 'running' state hasn't arrived — gates out the prior turn's lagging 'idle'
    // Like _activeTasks, but the watchdog doesn't clear it: a silent background
    // task may still be running, so idle suspension must not kill its adapter.
    this._openTasks = new Set();
    this._activeTasks = new Set();    // task_ids started but not yet settled (see _onExtNotification) — a non-empty set means detached background work is still running, so a session 'idle' must not read as idle
    this._sdkIdle = false;            // last SDK session_state was 'idle' — so a background task settling to empty can finish the turn without waiting for another state event
    this._bgTaskWatchdog = null;      // bounds the 'working' hold if a tracked task's terminal notification never arrives (see BG_TASK_WATCHDOG_MS)
    this._scheduleCalls = new Map();  // toolCallId -> { name, input } for in-flight scheduling tools (the name only rides on the first update)
    this._scheduleSweep = null;       // fires when the earliest armed wake-up goes stale (see _armScheduleSweep)
  }

  // Spawn the adapter and establish the session. Returns the ACP sessionId.
  // Idempotent-ish: callers should await ready() rather than calling twice.
  // The fields every session/new + session/load sends.
  _sessionParams() {
    const params = { cwd: this.cwd, mcpServers: this._mcpServers, _meta: SDK_STATE_META };
    const text = typeof this._systemPrompt === 'function' ? this._systemPrompt() : null;
    if (text) params.systemPrompt = { mode: 'append', content: [{ type: 'text', text }] };
    const options = typeof this._sessionOptions === 'function' ? this._sessionOptions() : null;
    if (options) params._meta = { ...SDK_STATE_META, claudeCode: { ...SDK_STATE_META.claudeCode, options } };
    return params;
  }

  start({ resumeSessionId } = {}) {
    if (this._ready) return this._ready;
    // A resume replays the prior conversation as streamed updates after attach,
    // so the initial snapshot is empty; flag it so browsers can hold a loading
    // overlay instead of watching the thread scroll in.
    this._resumeRequested = !!resumeSessionId;
    this._ready = this._start({ resumeSessionId });
    return this._ready;
  }

  ready() {
    return this._ready || Promise.reject(new Error('ACP session not started'));
  }

  // Env for the adapter subprocess. On top of the caller's env we expand the
  // model picker to every model this account can run (fetched live from
  // /v1/models) via CLAUDE_MODEL_CONFIG.availableModels. The adapter otherwise
  // gates model selection to a curated few, so without this the older models
  // can't be picked. Aliases (opus/sonnet/haiku/fable) are preserved by the
  // adapter; the extra IDs surface the legacy versions. Best-effort: a
  // user-provided CLAUDE_MODEL_CONFIG is respected untouched, and if the catalog
  // can't be fetched we spawn with the unmodified env (adapter's default list).
  _spawnEnv() {
    const env = { ...this._env };
    // Respect a user-provided config: if it already pins an allowlist, leave it
    // alone; if it's malformed, don't touch it; otherwise merge our catalog in
    // (below) so an unrelated CLAUDE_MODEL_CONFIG key doesn't disable the feature.
    let existing;
    if (env.CLAUDE_MODEL_CONFIG) {
      try { existing = JSON.parse(env.CLAUDE_MODEL_CONFIG); }
      catch (_) { return env; }
      if (existing && existing.availableModels !== undefined) return env;
    }
    // Non-blocking: read the cached catalog synchronously so expanding the model
    // list never delays session spawn. The daemon warms this at startup (and the
    // peek warms it in the background on a miss), so it's normally ready; the
    // only cost of a cold miss is that this one session shows the adapter's
    // built-in list until the cache fills for the next session.
    try {
      const models = peekModelCatalog(env);
      if (models && models.length) {
        const cfg = (existing && typeof existing === 'object') ? existing : {};
        cfg.availableModels = models.map((m) => m.id);
        env.CLAUDE_MODEL_CONFIG = JSON.stringify(cfg);
      }
    } catch (_) { /* fall back to the adapter's built-in list */ }
    return env;
  }

  async _start({ resumeSessionId }) {
    const { ClientSideConnection, ndJsonStream } = await loadSdk();

    const child = spawn(process.execPath, [adapterEntry()], {
      cwd: this.cwd,
      env: this._spawnEnv(),
      stdio: ['pipe', 'pipe', 'pipe'],
    });
    this._child = child;
    this.alive = true;

    child.stderr.on('data', (d) => process.stderr.write(`[acp ${this.acpSessionId || '?'}] ${d}`));
    child.on('exit', (code) => {
      this.alive = false;
      clearTimeout(this._bgIdleTimer);
      clearTimeout(this._bgTaskWatchdog); // don't let a settle timer fire on a dead session
      this._activeTasks.clear();
      this._openTasks.clear();
      this._clearSchedule();              // armed wake-ups died with the process
      this._emit({ type: 'exit', code: code == null ? 0 : code });
      this.listeners.clear();
      // Reject any in-flight permission prompts so the adapter side unblocks.
      for (const [, fn] of this._pending) fn({ outcome: { outcome: 'cancelled' } });
      this._pending.clear();
      // Same for any open elicitation form (AskUserQuestion / MCP elicitation).
      for (const [, fn] of this._pendingElicit) fn({ action: 'cancel' });
      this._pendingElicit.clear();
    });

    const stream = ndJsonStream(
      Writable.toWeb(child.stdin),
      Readable.toWeb(child.stdout),
    );

    const client = {
      sessionUpdate: async (params) => { this._onUpdate(params); },
      requestPermission: async (params) => this._onPermission(params),
      // AskUserQuestion (and MCP server elicitations) surface here as a form the
      // user fills in. Advertised via clientCapabilities.elicitation.form below;
      // without that capability the adapter disables AskUserQuestion entirely.
      // acp sdk 1.4 dropped the `unstable_` prefix on the legacy client hooks and
      // only registers `elicitation/create` when the name it looks for is present,
      // so keep both spellings until the floor is 1.4.
      createElicitation: async (params) => this._onElicitation(params),
      unstable_createElicitation: async (params) => this._onElicitation(params),
      // Only fires for url-mode elicitations, which we don't advertise — kept as
      // a no-op so the adapter never invokes an undefined client method.
      completeElicitation: async () => {},
      unstable_completeElicitation: async () => {},
      // Adapter-forwarded raw SDK messages (session_state_changed + the task_*
      // lifecycle, via SDK_STATE_FILTER). This is the authoritative status signal
      // when the adapter supports it.
      extNotification: async (method, params) => { this._onExtNotification(method, params); },
      // fs/* and terminal/* intentionally omitted — we do not advertise those
      // capabilities, so the Claude SDK runs file edits and bash internally and
      // reports them to us as tool_call updates.
    };

    this._conn = new ClientSideConnection(() => client, stream);

    const init = await this._conn.initialize({
      protocolVersion: 1,
      clientCapabilities: {
        fs: { readTextFile: false, writeTextFile: false },
        terminal: false,
        // Enable AskUserQuestion / form elicitations (adapter >= 0.46). An empty
        // object means "supported"; we handle it in unstable_createElicitation.
        elicitation: { form: {} },
      },
      clientInfo: { name: 'agent-studio', version: require('../../package.json').version },
    });
    this._loadSupported = !!(init.agentCapabilities && init.agentCapabilities.loadSession);

    // A session that was never prompted has no transcript on disk yet, so the
    // adapter can't load it ("Resource not found") — e.g. restarting a fresh
    // session, or making one the controller. There's nothing to restore, so
    // start a new conversation instead of failing the resume.
    let loaded = false;
    if (resumeSessionId && this._loadSupported) {
      try {
        const res = await this._conn.loadSession({ ...this._sessionParams(), sessionId: resumeSessionId });
        this.acpSessionId = resumeSessionId;
        if (res && res.modes) this.modeState = res.modes;
        if (res) this._applyConfigOptions(res.configOptions);
        loaded = true;
      } catch (err) {
        const msg = (err && (err.message || (err.data && err.data.message))) || String(err);
        if (!/not found/i.test(msg)) throw err;
      }
    }
    if (!loaded) {
      const res = await this._conn.newSession(this._sessionParams());
      this.acpSessionId = res.sessionId;
      if (res.modes) this.modeState = res.modes;
      this._applyConfigOptions(res.configOptions);
    }
    await this._applyInitialMode();
    this._emitMode();
    this._emitModel();
    this._emitEffort();
    this._refreshModel();
    this._refreshTitle();
    this._watchTitle();
    this.isReady = true;
    return this.acpSessionId;
  }

  _emit(event) {
    for (const fn of this.listeners) {
      try { fn(event); } catch (_) {}
    }
  }

  _pushHistory(item) {
    // Tag every stored event with a monotonic sequence id. The same event is
    // fanned out to every attached browser; keying dedup on seq means multiple
    // attachments to one session never double-render the thread.
    if (item.seq === undefined) item.seq = this._seq++;
    if (this._mergeChunk(item)) return;
    this.history.push(item);
    // Approximate retained size. Events are JSON over the wire anyway, so this
    // is roughly what a snapshot will serialize to.
    let bytes = 0;
    try { bytes = JSON.stringify(item).length; } catch (_) {}
    this._historySizes.push(bytes);
    this._historyBytes += bytes;
    this._trimHistory();
  }

  // Streamed text arrives a token or so per update. Rather than keep each one
  // as its own event, fold a text chunk into the stored event before it when
  // both are the same kind of chunk; the client concatenates consecutive chunks
  // anyway, so the rebuilt thread is identical. The merged event takes the
  // newest chunk's seq: a client that attaches mid-stream keeps only live
  // events above the snapshot's highest seq, so it neither loses nor repeats
  // text. Only stored history is merged — live events still go out per chunk.
  _mergeChunk(item) {
    const text = chunkText(item);
    if (text === null) return false;
    const i = this.history.length - 1;
    const last = this.history[i];
    if (!last || chunkText(last) === null || last.update.sessionUpdate !== item.update.sessionUpdate) return false;
    if (last.update.messageId !== item.update.messageId) return false;
    // The stored event may be the very object that was emitted live; copy it
    // once before mutating so we never alter an event after it was sent. Only
    // such copies carry firstSeq, so it marks one we may append to.
    let merged = last;
    if (last.firstSeq === undefined) {
      // firstSeq keeps the first chunk's seq: the client keys the thread
      // item's id off it, matching what a live client saw.
      merged = { ...last, firstSeq: last.seq, update: { ...last.update, content: { ...last.update.content } } };
      this.history[i] = merged;
    }
    merged.update.content.text += text;
    merged.seq = item.seq;
    const grew = JSON.stringify(text).length - 2;
    this._historySizes[i] += grew;
    this._historyBytes += grew;
    this._trimHistory();
    return true;
  }

  // Bound history by both event count and approximate bytes, dropping the
  // oldest events first (a client replays a long thread from its tail).
  _trimHistory() {
    let drop = Math.max(0, this.history.length - MAX_HISTORY);
    let bytes = this._historyBytes;
    for (let k = 0; k < drop; k++) bytes -= this._historySizes[k];
    // Always keep the newest event, however large.
    while (bytes > MAX_HISTORY_BYTES && drop < this.history.length - 1) bytes -= this._historySizes[drop++];
    if (!drop) return;
    this.history.splice(0, drop);
    this._historySizes.splice(0, drop);
    this._historyBytes = bytes;
  }

  /** History size, for the daemon's periodic memory log. */
  historyStats() {
    return { events: this.history.length, bytes: this._historyBytes };
  }

  _setStatus(status) {
    if (this.claudeStatus === status) return;
    this.claudeStatus = status;
    this._emit({ type: 'acp_status', claudeStatus: status });
  }

  _emitMode() {
    this._emit({ type: 'acp_mode', modeState: this.modeState });
  }

  _emitModel() {
    this._emit({ type: 'acp_model', model: this.model, modelState: this.modelState });
  }

  _emitEffort() {
    this._emit({ type: 'acp_effort', effortState: this.effortState });
  }

  _emitUsage() {
    this._emit({ type: 'acp_usage', usage: this.usage });
  }

  // The SDK re-emits init at the start of every turn. Its mcp_servers is the
  // full list the session loaded (user/project/plugin config plus the ones we
  // pass), each with its status at that moment — so a server still connecting
  // shows 'pending' until the next turn. Emit only on change.
  _onInit(msg) {
    if (!Array.isArray(msg.mcp_servers)) return;
    const servers = msg.mcp_servers
      .filter((s) => s && typeof s.name === 'string')
      .map((s) => ({ name: s.name, status: String(s.status || 'unknown'), ...(s.source ? { source: String(s.source) } : {}) }));
    if (JSON.stringify(servers) === JSON.stringify(this.mcpServers)) return;
    this.mcpServers = servers;
    this._emit({ type: 'acp_mcp', mcpServers: servers });
  }

  // Pull the model + effort selectors out of the adapter's configOptions (the
  // authoritative source for the current values and the selectable ones).
  // Options may be a flat array or grouped (`{ group, options }`); flatten either
  // shape. The effort option only exists for models that support effort levels,
  // so it's cleared to null when absent (the UI hides its selector then).
  _applyConfigOptions(configOptions) {
    if (!Array.isArray(configOptions)) return;
    const flatten = (opt) => {
      const flat = [];
      for (const o of (opt.options || [])) {
        if (o && Array.isArray(o.options)) flat.push(...o.options);
        else if (o) flat.push(o);
      }
      return flat.map(o => ({ id: o.value, name: o.name, description: o.description == null ? null : o.description }));
    };

    const modelOpt = configOptions.find(o => o && o.type === 'select' && (o.id === 'model' || o.category === 'model'));
    if (modelOpt) {
      this.modelState = { currentModelId: modelOpt.currentValue, availableModels: flatten(modelOpt) };
      if (modelOpt.currentValue) this.model = modelOpt.currentValue;
    }

    const effortOpt = configOptions.find(o => o && o.type === 'select' && (o.id === 'effort' || o.category === 'thought_level'));
    this.effortState = effortOpt
      ? { currentEffortId: effortOpt.currentValue, availableEfforts: flatten(effortOpt) }
      : null;
  }

  _onUpdate(params) {
    const update = params.update;
    // Mode changes (incl. ones the agent makes autonomously) update state and
    // are surfaced as a transient acp_mode event rather than a thread entry.
    if (update && update.sessionUpdate === 'current_mode_update') {
      if (this.modeState) this.modeState.currentModeId = update.currentModeId;
      this._modeUpdates++;
      this._emitMode();
      return;
    }
    // Config option changes (incl. model switches the agent makes autonomously)
    // refresh the model state and surface it as a transient acp_model event.
    if (update && update.sessionUpdate === 'config_option_update') {
      this._applyConfigOptions(update.configOptions);
      this._emitModel();
      this._emitEffort();
      return;
    }
    // Slash-command catalog — metadata, surfaced as acp_commands (not a thread entry).
    if (update && update.sessionUpdate === 'available_commands_update') {
      this.availableCommands = update.availableCommands || [];
      this._emit({ type: 'acp_commands', commands: this.availableCommands });
      return;
    }
    // Context-window usage — the adapter emits this after each turn (and resets it
    // to 0 on compaction). Kept as transient session state (like mode/model) and
    // surfaced as acp_usage rather than a thread entry.
    if (update && update.sessionUpdate === 'usage_update') {
      this.usage = { used: update.used, size: update.size, cost: update.cost || null };
      this._emitUsage();
      return;
    }
    this._trackToolCall(update);
    this._trackSchedule(update);
    const item = { type: 'acp_update', update: slimUpdate(update) };
    this._pushHistory(item);
    this._emit(item);
    this._noteBackgroundActivity();
  }

  // Maintain the set of tool calls that have been announced but not yet resolved,
  // so the background-idle debounce can tell "still working" from "gone quiet".
  _trackToolCall(update) {
    if (!update) return;
    const kind = update.sessionUpdate;
    if (kind !== 'tool_call' && kind !== 'tool_call_update') return;
    const id = update.toolCallId;
    if (id == null) return;
    const st = update.status;
    if (st === 'completed' || st === 'failed' || st === 'cancelled') this._openToolCalls.delete(id);
    else if (kind === 'tool_call' || st) this._openToolCalls.add(id);
  }

  // Watch the tool stream for the scheduling tools (SCHEDULE_TOOLS) and keep
  // `schedule` in step with them, so a session that will wake itself later can
  // say so. Only a 'completed' call counts — a rejected or failed one armed
  // nothing — and its arguments come from the earlier update that carried
  // `rawInput`, since the terminal one usually only carries the result.
  _trackSchedule(update) {
    if (!update) return;
    const kind = update.sessionUpdate;
    if (kind !== 'tool_call' && kind !== 'tool_call_update') return;
    const id = update.toolCallId;
    if (id == null) return;
    const known = this._scheduleCalls.get(id);
    const meta = update._meta && update._meta.claudeCode;
    const name = (meta && meta.toolName) || (known && known.name);
    if (!name || !SCHEDULE_TOOLS.has(name)) return;
    const call = known || { name, input: null };
    // Input streams in: keep the latest, most complete version of it.
    if (update.rawInput && typeof update.rawInput === 'object') call.input = update.rawInput;
    const st = update.status;
    if (st === 'completed') {
      this._scheduleCalls.delete(id);
      this._applySchedule(name, call.input || {}, id, toolResultText(update));
    } else if (st === 'failed' || st === 'cancelled') {
      this._scheduleCalls.delete(id);
    } else {
      this._scheduleCalls.set(id, call);
    }
  }

  // Fold one settled scheduling call into `schedule`.
  _applySchedule(name, input, toolCallId, resultText) {
    const loop = this.schedule ? this.schedule.loop : undefined;
    const crons = this.schedule ? this.schedule.crons.slice() : [];
    if (name === 'ScheduleWakeup') {
      if (input.stop) return this._setSchedule({ crons }); // the loop ended itself
      const delaySeconds = Number(input.delaySeconds);
      const timed = Number.isFinite(delaySeconds) && delaySeconds > 0;
      return this._setSchedule({
        loop: {
          ...(timed ? { delaySeconds, at: Date.now() + delaySeconds * 1000 } : {}),
          ...(input.reason ? { reason: String(input.reason).slice(0, 200) } : {}),
        },
        crons,
      });
    }
    if (name === 'CronCreate') {
      const expr = String(input.cron || '').trim();
      const recurring = input.recurring !== false;
      const id = jobIdFromResult(resultText) || toolCallId;
      const at = recurring ? null : oneShotFireAt(expr);
      const entry = {
        id,
        schedule: expr,
        recurring,
        ...(input.prompt ? { prompt: String(input.prompt).slice(0, 200) } : {}),
        ...(at ? { at } : {}),
      };
      return this._setSchedule({ loop, crons: [...crons.filter((c) => c.id !== id), entry] });
    }
    // CronDelete
    const id = String(input.id || '');
    return this._setSchedule({ loop, crons: crons.filter((c) => c.id !== id) });
  }

  // Store + broadcast the schedule, normalising "nothing armed" to null so the
  // UI has a single emptiness test. Deduped, since the sweep re-derives state
  // that is often unchanged.
  _setSchedule({ loop, crons }) {
    const next = loop || crons.length ? { ...(loop ? { loop } : {}), crons } : null;
    if (JSON.stringify(next) === JSON.stringify(this.schedule)) return;
    this.schedule = next;
    this._armScheduleSweep();
    this._emit({ type: 'acp_schedule', schedule: this.schedule });
  }

  // Drop wake-ups that have come and gone (see ONE_SHOT_GRACE_MS / LOOP_STALE_MS).
  _sweepSchedule() {
    if (!this.schedule) return;
    const now = Date.now();
    const stale = (at) => at && at + ONE_SHOT_GRACE_MS < now;
    this._setSchedule({
      loop: this.schedule.loop && this.schedule.loop.at && this.schedule.loop.at + LOOP_STALE_MS < now
        ? undefined
        : this.schedule.loop,
      crons: this.schedule.crons.filter((c) => !stale(c.at)),
    });
  }

  // Wake at the earliest staleness deadline so the indicator clears itself
  // without needing another event. Never arms for a deadline already past: the
  // sweep drops those on sight, so re-arming would spin.
  _armScheduleSweep() {
    clearTimeout(this._scheduleSweep);
    if (!this.schedule) return;
    const deadlines = this.schedule.crons.filter((c) => c.at).map((c) => c.at + ONE_SHOT_GRACE_MS);
    if (this.schedule.loop && this.schedule.loop.at) deadlines.push(this.schedule.loop.at + LOOP_STALE_MS);
    if (!deadlines.length) return;
    const wait = Math.min(...deadlines) - Date.now();
    if (wait <= 0) return;
    this._scheduleSweep = setTimeout(() => this._sweepSchedule(), wait + 1000);
    if (this._scheduleSweep.unref) this._scheduleSweep.unref();
  }

  // Everything armed lives in the adapter process's memory (CronCreate is
  // explicit that nothing is written to disk), so a conversation switch or a
  // dead adapter means none of it survives.
  _clearSchedule() {
    clearTimeout(this._scheduleSweep);
    this._scheduleCalls.clear();
    this._setSchedule({ crons: [] });
  }

  // The adapter settles prompt() at the user turn's terminal result, then keeps
  // forwarding updates while it drains autonomous background work (issue #773).
  // Treat that trailing output as 'working' so the status doesn't read idle while
  // the thread is still moving, and (re)arm a debounce back to idle. Gated so it
  // never fires during resume replay (no prompt yet) or while a live turn owns
  // the status.
  _noteBackgroundActivity() {
    if (this._sdkStateAuthoritative) return; // SDK session_state_changed drives status; don't guess from stream traffic
    if (!this._hasPrompted || this._promptInFlight) return;
    if (this.claudeStatus === 'waiting') return; // a pending prompt outranks background work
    this._setStatus('working');
    this._armBackgroundIdle();
  }

  _armBackgroundIdle() {
    if (this._sdkStateAuthoritative) return; // authoritative idle arrives as an event; no debounce needed
    clearTimeout(this._bgIdleTimer);
    this._bgIdleTimer = setTimeout(() => {
      // Still work outstanding — keep polling rather than lying about idle.
      if (this._openToolCalls.size > 0) { this._armBackgroundIdle(); return; }
      this._settleIdle();
    }, BACKGROUND_IDLE_MS);
  }

  // The one place status lands on idle from a timer/settle path. A live turn
  // (_promptInFlight) or any non-'working' status (an open 'waiting' prompt) outranks
  // a settle. Kept single so every deferred idle transition shares the same guard.
  _settleIdle() {
    if (this._promptInFlight || this.claudeStatus !== 'working') return;
    this._setStatus('idle');
  }

  // Adapter ext-notifications. We subscribe (SDK_STATE_FILTER) to the SDK's
  // session_state_changed — the authoritative foreground-turn status — plus the
  // task_* lifecycle, which tracks DETACHED background work that outlives the turn.
  // The first message we see promotes us off the debounce fallback for this life.
  _onExtNotification(method, params) {
    if (method !== '_claude/sdkMessage') return;
    const msg = params && params.message;
    if (!msg || msg.type !== 'system') return;

    // init is session metadata, not lifecycle: handle it before the promotion
    // below, so its arrival alone never stands the status debounce down.
    if (msg.subtype === 'init') {
      this._onInit(msg);
      return;
    }

    if (!this._sdkStateAuthoritative) {
      this._sdkStateAuthoritative = true;
      clearTimeout(this._bgIdleTimer); // hand off from the heuristic
    }

    switch (msg.subtype) {
      case 'session_state_changed':
        this._onSdkState(msg.state);
        return;
      case 'task_started':
        this._onTaskStarted(msg);
        return;
      case 'task_progress':
        // Pure heartbeat: proof the tracked task is still alive, re-arming the watchdog.
        this._heartbeatBgTasks();
        return;
      case 'task_notification':
        this._onTaskSettled(msg.task_id, reInvokes(msg.status));
        return;
      case 'task_updated': {
        const st = msg.patch && msg.patch.status;
        // A terminal in-place patch settles the task; anything else (running, paused,
        // is_backgrounded) is a heartbeat that the task is still alive.
        if (st === 'completed' || st === 'failed' || st === 'killed') this._onTaskSettled(msg.task_id, reInvokes(st));
        else this._heartbeatBgTasks();
        return;
      }
    }
  }

  _onSdkState(state) {
    if (state === 'running') {
      this._pendingRun = false;
      this._sdkIdle = false;
      clearTimeout(this._bgTaskWatchdog); // a live turn owns the status now
      // Ignore replay-time 'running' before the user has driven the session: on
      // resume/attach the SDK can stream a running→idle pair for the loaded state,
      // and a working→idle transition would read as a finished turn and fire a
      // false 'done' notification. (Mirrors the _hasPrompted gate on the heuristic
      // path.) A permission/elicitation form ('waiting') also outranks 'running'.
      if (this._hasPrompted && this.claudeStatus !== 'waiting') this._setStatus('working');
    } else if (state === 'idle') {
      // A prompt was just sent but hasn't started running yet: this 'idle' is the
      // PREVIOUS turn's trailing state draining out (the SDK queues the new turn
      // behind it), so ignore it — honoring it would flap idle→working the instant
      // the new turn starts. The turn's own 'running' clears the gate.
      if (this._pendingRun) return;
      this._sdkIdle = true;
      // Don't clobber an open permission/elicitation prompt: 'waiting' outranks a
      // stray/lagging 'idle' (a genuinely-finished turn has no prompt open).
      if (this.claudeStatus === 'waiting') return;
      // A detached background task (run_in_background Bash / a Ctrl+B'd task) is
      // still running past the turn's end: the foreground is idle but the agent
      // WILL be re-invoked when the task settles. Stay 'working' — its follow-up
      // turn's SDK idle settles us. The watchdog bounds this in case that never comes.
      if (this._activeTasks.size > 0) { this._setStatus('working'); this._armBgTaskWatchdog(); return; }
      this._promptInFlight = false;
      this._setStatus('idle');
    }
    // 'requires_action' is surfaced by the concrete permission/elicitation request
    // (which sets 'waiting'); we don't act on it here.
  }

  // A task began. Ambient/housekeeping tasks (skip_transcript) — title generation,
  // memory recall, compaction — are short-lived side work, not the user's turn;
  // counting them risks stranding the status at 'working', so ignore them.
  _onTaskStarted(msg) {
    if (!msg.task_id || msg.skip_transcript) return;
    this._activeTasks.add(msg.task_id);
    this._openTasks.add(msg.task_id);
    this._heartbeatBgTasks();
  }

  // A task settled. 'completed'/'failed' re-invoke the agent, so we leave status
  // 'working' and let the follow-up turn's SDK idle settle it — settling here would
  // race the re-invocation and fire a false "done". 'stopped'/'killed' won't
  // re-invoke, so once the last one settles while the foreground is already idle,
  // land on idle. The watchdog stays armed either way to bound a follow-up (or
  // notification) that never arrives.
  _onTaskSettled(taskId, taskReInvokes) {
    if (taskId != null) this._openTasks.delete(taskId);
    if (taskId == null || !this._activeTasks.delete(taskId)) return;
    if (!this._sdkIdle) return; // a live turn owns the status; its own idle will settle
    if (this._activeTasks.size > 0 || taskReInvokes) { this._armBgTaskWatchdog(); return; }
    clearTimeout(this._bgTaskWatchdog);
    this._settleIdle();
  }

  // Re-arm the watchdog on any sign the tracked background work is still alive, but
  // only while we're actually holding 'working' for it at an SDK idle — task chatter
  // during a live turn must not arm it (the turn owns the status).
  _heartbeatBgTasks() {
    if (this._sdkIdle && this._activeTasks.size > 0) this._armBgTaskWatchdog();
  }

  _armBgTaskWatchdog() {
    clearTimeout(this._bgTaskWatchdog);
    this._bgTaskWatchdog = setTimeout(() => {
      // No task lifecycle activity for the whole window: the terminal notification
      // was lost (cancelled/interrupted turn, dropped message) or the task is truly
      // silent. Drop the stale tracking so a stale id can't re-assert 'working' on
      // every future SDK idle, and settle if the foreground is idle.
      this._activeTasks.clear();
      this._settleIdle();
    }, BG_TASK_WATCHDOG_MS);
  }

  // Puts a fresh or reloaded session in the mode its owner asked for (an
  // agent's sessions: 'auto'). The adapter can't be told the mode up front: it
  // takes it from the transcript on a load, and Claude Code ignores `auto` as
  // permissions.defaultMode in project settings. So switch after every
  // session/new + session/load. When the mode can't be had, the session stays
  // in Manual ('default') and the reason is logged:
  // - not in the session's mode list (turned off with disableAutoMode, e.g. by
  //   the organization's managed settings): left as the adapter started it,
  //   which is 'default' unless the user's settings say otherwise;
  // - the model doesn't support auto: the adapter falls back to acceptEdits
  //   (reported as a current_mode_update); switched on to 'default'.
  async _applyInitialMode() {
    const want = typeof this._initialMode === 'function' ? this._initialMode() : null;
    if (!want || !this._conn || !this.acpSessionId || !this.modeState) return;
    const tag = `[acp ${this.acpSessionId}]`;
    if (this.modeState.currentModeId === want) return;
    const available = (this.modeState.availableModes || []).some((m) => m.id === want);
    if (!available) {
      console.warn(`${tag} ${want} mode is not available (turned off by settings); staying in ${this.modeState.currentModeId}`);
      return;
    }
    const seen = this._modeUpdates;
    try {
      await this._conn.setSessionMode({ sessionId: this.acpSessionId, modeId: want });
    } catch (err) {
      console.warn(`${tag} could not switch to ${want} mode: ${err && err.message ? err.message : err}; staying in ${this.modeState.currentModeId}`);
      return;
    }
    // A fallback arrives as a current_mode_update before the response.
    if (this._modeUpdates === seen) this.modeState.currentModeId = want;
    const got = this.modeState.currentModeId;
    if (got === want || got === 'default') return;
    console.warn(`${tag} ${want} mode is not available for this model (adapter chose ${got}); using default`);
    try {
      await this._conn.setSessionMode({ sessionId: this.acpSessionId, modeId: 'default' });
      this.modeState.currentModeId = 'default';
    } catch (err) {
      console.warn(`${tag} could not switch to default mode: ${err && err.message ? err.message : err}`);
    }
  }

  async setMode(modeId) {
    await this.ready();
    if (!this._conn || !this.acpSessionId) return;
    try {
      await this._conn.setSessionMode({ sessionId: this.acpSessionId, modeId });
      if (this.modeState) this.modeState.currentModeId = modeId;
      this._emitMode();
    } catch (err) {
      this._emit({ type: 'acp_error', message: `Failed to set mode: ${err && err.message ? err.message : err}` });
    }
  }

  // Friendly display name for a model id, from the catalog (falls back to the id).
  _modelName(id) {
    const m = this.modelState && this.modelState.availableModels.find(x => x.id === id);
    return (m && m.name) || id;
  }

  async setModel(modelId) {
    await this.ready();
    if (!this._conn || !this.acpSessionId) return;
    const before = this.model;
    try {
      // The response carries the full configOptions set (changing the model can
      // shift the available modes/effort levels), so re-apply from it.
      const res = await this._conn.setSessionConfigOption({ sessionId: this.acpSessionId, configId: 'model', value: modelId });
      if (res && res.configOptions) this._applyConfigOptions(res.configOptions);
      else { if (this.modelState) this.modelState.currentModelId = modelId; this.model = modelId; }
      this._emitModel();
      // The available effort levels depend on the model, so surface any change.
      this._emitEffort();
      // Mark the switch inline in the thread so it shows where it happened and
      // survives re-attach — only when the model actually changed.
      if (this.model && this.model !== before) {
        const notice = { type: 'acp_notice', notice: 'model', text: `Switched to ${this._modelName(this.model)}` };
        this._pushHistory(notice);
        this._emit(notice);
      }
    } catch (err) {
      this._emit({ type: 'acp_error', message: `Failed to set model: ${err && err.message ? err.message : err}` });
    }
  }

  // Friendly display name for an effort id, from the catalog (falls back to the id).
  _effortName(id) {
    const e = this.effortState && this.effortState.availableEfforts.find(x => x.id === id);
    return (e && e.name) || id;
  }

  async setEffort(effortId) {
    await this.ready();
    if (!this._conn || !this.acpSessionId) return;
    const before = this.effortState && this.effortState.currentEffortId;
    try {
      const res = await this._conn.setSessionConfigOption({ sessionId: this.acpSessionId, configId: 'effort', value: effortId });
      if (res && res.configOptions) this._applyConfigOptions(res.configOptions);
      else if (this.effortState) this.effortState.currentEffortId = effortId;
      this._emitEffort();
      const now = this.effortState && this.effortState.currentEffortId;
      if (now && now !== before) {
        const notice = { type: 'acp_notice', notice: 'effort', text: `Effort set to ${this._effortName(now)}` };
        this._pushHistory(notice);
        this._emit(notice);
      }
    } catch (err) {
      this._emit({ type: 'acp_error', message: `Failed to set effort: ${err && err.message ? err.message : err}` });
    }
  }

  _onPermission(params) {
    const requestId = nanoid(8);
    const item = { type: 'acp_permission', requestId, request: params };
    this._pushHistory(item);
    this._setStatus('waiting');
    this._emit(item);
    return new Promise((resolve) => {
      this._pending.set(requestId, resolve);
    });
  }

  // Called when the browser answers a permission prompt. optionId === null
  // (or undefined) means cancelled.
  resolvePermission(requestId, optionId) {
    const fn = this._pending.get(requestId);
    if (!fn) return;
    this._pending.delete(requestId);
    // Mark resolved in history so a re-attach doesn't render a live prompt again.
    for (const h of this.history) {
      if (h.type === 'acp_permission' && h.requestId === requestId) {
        h.resolved = optionId || '__cancelled__';
      }
    }
    if (optionId) fn({ outcome: { outcome: 'selected', optionId } });
    else fn({ outcome: { outcome: 'cancelled' } });
    this._afterPromptAnswered();
  }

  // An approval/form was answered. Another one still open keeps us 'waiting'
  // (parallel tool calls can ask at once). Otherwise back to working; the turn
  // continues, and if it was actually finished the next prompt result flips us
  // to idle.
  _afterPromptAnswered() {
    if (this._pending.size || this._pendingElicit.size) { this._setStatus('waiting'); return; }
    this._setStatus('working');
    // A permission raised by drained background work (after prompt() resolved)
    // has no in-flight turn to return us to idle — arm the debounce ourselves.
    if (!this._promptInFlight) this._armBackgroundIdle();
  }

  // Answer every open approval/form as cancelled. Used when the turn they belong
  // to is over (cancelled, finished or errored without them, thread reset): the
  // adapter no longer waits on them, so left open they'd pin the status at
  // 'waiting' — and 'waiting' makes us ignore the SDK's idle — until the next
  // prompt. Returns whether anything was open.
  _cancelOpenPrompts() {
    if (!this._pending.size && !this._pendingElicit.size) return false;
    for (const [id, fn] of this._pending) {
      for (const h of this.history) if (h.type === 'acp_permission' && h.requestId === id) h.resolved = '__cancelled__';
      fn({ outcome: { outcome: 'cancelled' } });
    }
    this._pending.clear();
    for (const [id, fn] of this._pendingElicit) {
      for (const h of this.history) if (h.type === 'acp_elicitation' && h.requestId === id) h.resolved = { action: 'cancel' };
      fn({ action: 'cancel' });
    }
    this._pendingElicit.clear();
    return true;
  }

  // After _cancelOpenPrompts(): land where the status would have been without
  // the stale prompt. With the turn over, an SDK idle already seen (and ignored
  // because we were 'waiting') settles us now; otherwise go back to working and
  // let the turn's own idle / the debounce settle it.
  _settleAfterStalePrompts() {
    if (this._pending.size || this._pendingElicit.size) return;
    if (this.claudeStatus !== 'waiting' && this.claudeStatus !== 'working') return;
    if (!this._promptInFlight && this._sdkStateAuthoritative && this._sdkIdle && !this._activeTasks.size) {
      this._setStatus('idle');
      return;
    }
    if (this.claudeStatus === 'waiting') {
      this._setStatus('working');
      if (!this._promptInFlight) this._armBackgroundIdle();
    }
  }

  // The agent is asking the user to fill in a form — AskUserQuestion, or an MCP
  // server elicitation. params is an ACP CreateElicitationRequest (form mode):
  // { mode:'form', message, requestedSchema, toolCallId?, ... }. Surface it like
  // a permission prompt and resolve once the browser answers, returning a
  // CreateElicitationResponse ({ action:'accept', content } | 'decline' | 'cancel').
  _onElicitation(params) {
    const requestId = nanoid(8);
    const item = { type: 'acp_elicitation', requestId, request: params };
    this._pushHistory(item);
    this._setStatus('waiting');
    this._emit(item);
    return new Promise((resolve) => {
      this._pendingElicit.set(requestId, resolve);
    });
  }

  // Called when the browser submits/skips the form. response is a
  // CreateElicitationResponse; a missing/invalid one is treated as a cancel.
  resolveElicitation(requestId, response) {
    const fn = this._pendingElicit.get(requestId);
    if (!fn) return;
    this._pendingElicit.delete(requestId);
    const res = response && response.action ? response : { action: 'cancel' };
    // Record the resolution so a re-attach renders the answered state, not a live form.
    for (const h of this.history) {
      if (h.type === 'acp_elicitation' && h.requestId === requestId) h.resolved = res;
    }
    fn(res);
    this._afterPromptAnswered();
  }

  // blocks: ACP ContentBlock[] (e.g. [{ type: 'text', text: '...' }])
  async prompt(blocks) {
    await this.ready();
    if (!this._conn || !this.acpSessionId) throw new Error('ACP session not ready');

    const userItem = { type: 'acp_user', blocks };
    this._pushHistory(userItem);
    this._emit(userItem);

    this._hasPrompted = true;
    this._promptInFlight = true;
    this._pendingRun = true;         // until the SDK reports this turn 'running', gate out the prior turn's lagging 'idle'
    this._sdkIdle = false;
    clearTimeout(this._bgIdleTimer);
    clearTimeout(this._bgTaskWatchdog); // a fresh turn owns the status; the watchdog re-arms at its next idle if tasks are still outstanding
    this._openToolCalls.clear();
    this._setStatus('working');
    try {
      const res = await this._conn.prompt({ sessionId: this.acpSessionId, prompt: blocks });
      const stop = { type: 'acp_stop', stopReason: res.stopReason };
      this._pushHistory(stop);
      this._emit(stop);
      this._promptInFlight = false;
      // Authoritative path: the SDK's session_state_changed 'idle' (which fires only
      // once all background work has drained) settles the status. Clear the run gate
      // so a local command that never reports 'running' still honors its trailing idle.
      this._pendingRun = false;
      // An interrupted turn can come back while one of its approvals is still
      // open (the adapter stops waiting on it): close it so 'waiting' doesn't
      // outlive the turn.
      if (res.stopReason === 'cancelled') {
        this._cancelOpenPrompts();
        this._settleAfterStalePrompts();
      }
      // Fallback path (older adapter, no SDK state forwarded): prompt() resolves at
      // the turn's terminal result but the adapter keeps draining background work
      // (issue #773). Don't flip straight to idle — that edge fires a premature
      // "done" and flaps back to 'working' when trailing output arrives. Stay
      // 'working' and arm the debounce so we settle to idle exactly once, when the
      // stream goes quiet. (No-op when the SDK signal is authoritative.)
      this._armBackgroundIdle();
      this._scheduleModelRefresh();
      this._scheduleTitleRefresh();
      return res;
    } catch (err) {
      const errItem = { type: 'acp_error', message: err && err.message ? err.message : String(err) };
      this._pushHistory(errItem);
      this._emit(errItem);
      this._promptInFlight = false;
      this._pendingRun = false;
      this._setStatus('idle');
      throw err;
    }
  }

  cancel() {
    // The user is interrupting the turn: any tasks we're tracking are being torn down
    // with it, and their terminal notifications may never arrive. Drop the tracking
    // and the watchdog so status can't wedge at 'working' after the cancel.
    this._activeTasks.clear();
    this._openTasks.clear();
    clearTimeout(this._bgTaskWatchdog);
    if (this._conn && this.acpSessionId) {
      Promise.resolve(this._conn.cancel({ sessionId: this.acpSessionId })).catch(() => {});
    }
    // ACP: after session/cancel the client answers every open permission request
    // as cancelled. Left open, an approval would keep the session 'waiting'
    // ("Needs you") after the user stopped the turn.
    if (this._cancelOpenPrompts()) this._settleAfterStalePrompts();
  }

  // ── Conversation management (Claude-style new / resume) ───────────────────
  // Clears the live thread and tells listeners to start fresh.
  _resetThread() {
    this._cancelOpenPrompts();       // the conversation they belonged to is gone
    this.history = [];
    this._historySizes = [];
    this._historyBytes = 0;
    this._seq = 0;
    this._seqBase = 0;
    clearTimeout(this._bgIdleTimer);
    clearTimeout(this._bgTaskWatchdog);
    this._openToolCalls.clear();
    this._activeTasks.clear();
    this._openTasks.clear();
    this._sdkIdle = false;
    this._promptInFlight = false;
    this._pendingRun = false;
    this._hasPrompted = false;
    // _sdkStateAuthoritative stays: the same adapter/child keeps forwarding SDK state.
    this.claudeStatus = undefined;
    this.model = null;
    this._clearSchedule();           // crons/wake-ups belong to the conversation we just left
    this._lastTitle = null;          // new conversation → let its own title surface
    this._emit({ type: 'acp_reset', acpSessionId: this.acpSessionId });
  }

  // Start a brand new conversation in the same cwd (like running `claude`).
  async newConversation() {
    await this.ready();
    if (!this._conn) return;
    const res = await this._conn.newSession(this._sessionParams());
    this.acpSessionId = res.sessionId;
    if (res.modes) this.modeState = res.modes;
    this._resetThread();
    this._applyConfigOptions(res.configOptions); // after reset — reset nulls this.model
    await this._applyInitialMode();
    this._emitMode();
    this._emitModel();
  }

  // Resume a prior conversation by id (like `claude --resume`); the adapter
  // streams the whole conversation back, which rebuilds the thread.
  async resumeConversation(sessionId) {
    await this.ready();
    if (!this._conn) return;
    this.acpSessionId = sessionId;
    this._resetThread();
    try {
      const res = await this._conn.loadSession({ ...this._sessionParams(), sessionId });
      if (res && res.modes) this.modeState = res.modes;
      if (res) this._applyConfigOptions(res.configOptions);
      await this._applyInitialMode();
      if (res && res.modes) this._emitMode();
      if (res) this._emitModel();
      this._refreshModel();
      this._refreshTitle();
    } catch (err) {
      this._emit({ type: 'acp_error', message: `Failed to resume conversation: ${err && err.message ? err.message : err}` });
    }
  }

  // The transcript's assistant line (with the model) is flushed slightly after
  // the prompt result returns, so retry a couple times after a turn.
  _scheduleModelRefresh() {
    this._refreshModel();
    setTimeout(() => this._refreshModel(), 1000);
    setTimeout(() => this._refreshModel(), 3000);
  }

  // The current model isn't exposed over ACP — read the latest assistant
  // message's model from the conversation transcript and emit acp_model.
  async _refreshModel() {
    if (!this.acpSessionId) return;
    try {
      const file = path.join(this._projectDir(), `${this.acpSessionId}.jsonl`);
      const stat = await fs.promises.stat(file).catch(() => null);
      if (!stat || !stat.size) return;
      const start = Math.max(0, stat.size - 1024 * 1024);
      const fd = await fs.promises.open(file, 'r');
      const buf = Buffer.alloc(stat.size - start);
      await fd.read(buf, 0, buf.length, start);
      await fd.close();
      const lines = buf.toString('utf8').split('\n');
      for (let i = lines.length - 1; i >= 0; i--) {
        if (!lines[i].includes('"model"')) continue;
        let o;
        try { o = JSON.parse(lines[i]); } catch (_) { continue; }
        if (o.type === 'assistant' && o.message && o.message.model && o.message.model !== '<synthetic>') {
          if (o.message.model !== this.model) {
            this.model = o.message.model;
            if (this.modelState) this.modelState.currentModelId = this.model;
            this._emitModel();
          }
          return;
        }
      }
    } catch (_) {
      // best-effort
    }
  }

  // Claude Code generates the conversation title asynchronously (a separate
  // background summarization), so it can land well after a turn ends. Poll a few
  // times AND watch the project dir so we catch it whenever it's written.
  _scheduleTitleRefresh() {
    this._refreshTitle();
    setTimeout(() => this._refreshTitle(), 2000);
    setTimeout(() => this._refreshTitle(), 6000);
    setTimeout(() => this._refreshTitle(), 15000);
    this._watchTitle();
  }

  // Watch the project's log dir; any write (Claude persisting the ai-title line)
  // triggers a debounced re-read. One watcher per session; retried until the dir
  // exists (it's created lazily on the first conversation).
  _watchTitle() {
    if (this._titleWatcher || !this.alive) return;
    const dir = this._projectDir();
    let watcher;
    try {
      watcher = fs.watch(dir, () => {
        clearTimeout(this._titleDebounce);
        this._titleDebounce = setTimeout(() => this._refreshTitle(), 400);
      });
    } catch (_) {
      // Dir not there yet — retry shortly while the session is alive.
      if (this.alive) setTimeout(() => this._watchTitle(), 1500);
      return;
    }
    watcher.on('error', () => {});
    this._titleWatcher = watcher;
  }

  // Read the AI-generated title for the current conversation from the project
  // logs and surface it as acp_title when it first appears or changes.
  async _refreshTitle() {
    if (!this.acpSessionId) return;
    try {
      const { titles } = await readProjectTitles(this._projectDir());
      const title = titles.get(this.acpSessionId);
      if (title && title !== this._lastTitle) {
        this._lastTitle = title;
        this._emit({ type: 'acp_title', title });
      }
    } catch (_) {
      // best-effort
    }
  }

  // Claude stores per-project conversation logs under <config dir>/projects/<enc cwd>,
  // the config dir being ~/.claude unless the session runs on another account.
  _projectDir() {
    const enc = this.cwd.replace(/[^a-zA-Z0-9]/g, '-');
    return path.join(this._env.CLAUDE_CONFIG_DIR || path.join(os.homedir(), '.claude'), 'projects', enc);
  }

  async listConversations() {
    // Prefer the AI-generated title Claude Code shows in its own pickers (TUI /
    // VS Code); see ai-titles.cjs. Sessions without one (degenerate/aborted)
    // fall back to the opening prompt.
    const { files, titles } = await readProjectTitles(this._projectDir());
    const out = [];
    for (const { sessionId, full, mtime, size, prompts } of files) {
      out.push({ sessionId, title: titles.get(sessionId) || await this._readTitle(full), mtime, size, prompts });
    }
    out.sort((a, b) => b.mtime - a.mtime);
    return out;
  }

  // Pull the first genuine human-typed text out of a user message's content,
  // skipping synthetic context blocks the harness injects (<ide_opened_file>,
  // <command-message>, <system-reminder>, …) and tool_result blocks. The real
  // prompt is often the second text block of the first user message, after one
  // of those wrappers — so scan all blocks rather than taking just the first.
  static _firstHumanText(content) {
    const ok = (s) => typeof s === 'string' && s.trim() && !s.trim().startsWith('<');
    if (ok(content)) return content.trim();
    if (Array.isArray(content)) {
      for (const b of content) {
        if (b && b.type === 'text' && ok(b.text)) return b.text.trim();
      }
    }
    return '';
  }

  // Flatten a user message's text blocks, wrappers included — used to look for
  // the command envelope, which _firstHumanText deliberately throws away.
  static _allText(content) {
    if (typeof content === 'string') return content;
    if (Array.isArray(content)) {
      return content
        .filter((b) => b && b.type === 'text' && typeof b.text === 'string')
        .map((b) => b.text)
        .join('\n');
    }
    return '';
  }

  // A session opened with a slash command (/pr-review 4161) never has a typed
  // prompt: its first turn is the command envelope, which _firstHumanText
  // skips. Title it by the command so the row isn't blank.
  static _commandTitle(content) {
    const text = AcpSession._allText(content);
    const name = /<command-name>([^<]+)<\/command-name>/.exec(text);
    if (!name) return null;
    const args = /<command-args>([^<]*)<\/command-args>/.exec(text);
    const arg = args ? args[1].trim() : '';
    return `/${name[1].trim().replace(/^\//, '')}${arg ? ` ${arg}` : ''}`.replace(/\s+/g, ' ').slice(0, 80);
  }

  // Read just the head of a log to derive a human title (first real user line).
  async _readTitle(file) {
    let fd;
    try {
      fd = await fs.promises.open(file, 'r');
      // 256 KB: the opening prompt is sometimes preceded by a large injected
      // context block (pasted text, an attachment), so a small head can cut off
      // the first user line mid-JSON and miss the title entirely.
      const buf = Buffer.alloc(262144);
      const { bytesRead } = await fd.read(buf, 0, buf.length, 0);
      const text = buf.slice(0, bytesRead).toString('utf8');
      let command = null;
      for (const line of text.split('\n')) {
        if (!line.trim()) continue;
        let o;
        try { o = JSON.parse(line); } catch (_) { continue; }
        if (o.type === 'summary' && o.summary) return String(o.summary).slice(0, 80);
        if (o.type === 'user' && o.message) {
          if (!command) command = AcpSession._commandTitle(o.message.content);
          // isMeta turns are harness-injected (the local-command caveat, a
          // skill's "Base directory for this skill: …" preamble) — plain text,
          // so the '<' rule misses them and every skill run reads the same.
          if (o.isMeta === true) continue;
          const t = AcpSession._firstHumanText(o.message.content);
          if (t) return t.replace(/\s+/g, ' ').slice(0, 80);
        }
      }
      if (command) return command;
    } catch (_) {
      // ignore — title is best-effort
    } finally {
      if (fd) await fd.close().catch(() => {});
    }
    return null;
  }

  // Snapshot for attach replay.
  snapshot() {
    return {
      events: this.history,
      claudeStatus: this.claudeStatus,
      acpSessionId: this.acpSessionId,
      modeState: this.modeState,
      availableCommands: this.availableCommands,
      model: this.model,
      modelState: this.modelState,
      effortState: this.effortState,
      usage: this.usage,
      mcpServers: this.mcpServers,
      schedule: this.schedule,
      // True while a resume is still replaying history; the snapshot is empty
      // now and the conversation will stream in via subsequent acp_event frames.
      loading: this._resumeRequested && !this.isReady,
      // Events below this seq belong to a previous adapter (before a restart);
      // the browser drops any it still holds rather than mixing two threads.
      seqBase: this._seqBase,
    };
  }

  kill() {
    this.alive = false;
    clearTimeout(this._bgIdleTimer);
    clearTimeout(this._bgTaskWatchdog);
    this._activeTasks.clear();
    this._openTasks.clear();
    this._clearSchedule();
    clearTimeout(this._titleDebounce);
    try { if (this._titleWatcher) this._titleWatcher.close(); } catch (_) {}
    this._titleWatcher = null;
    try { if (this._child) this._child.kill(); } catch (_) {}
  }
}

module.exports = AcpSession;
