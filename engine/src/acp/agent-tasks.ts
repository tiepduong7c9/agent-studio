// What keeps an agent going without the user managing sessions for it:
//
// - Task tools. An agent's front chat gets an `agent` MCP server (studio-mcp.js
//   in agent mode) whose calls land here, in the engine on the agent's own host
//   — so they work on SSH hosts and while the desktop app is closed. start_task
//   makes a git worktree (cloning a URL into the home's repos/ first) and runs a
//   session in it; the rest read, message, wait for and finish those sessions.
// - Notices. When a task finishes a turn or stops for the user, the front chat
//   is told (queued until it is free), so the agent can follow up by itself.
// - Rotation. A front chat grows forever otherwise. Once its context passes a
//   threshold and it is idle, the agent is asked to flush what it needs into
//   MEMORY.md, then the session starts a fresh conversation (same session, new
//   Claude conversation; the old one stays in its conversation history).

import { execFile } from 'child_process';
import * as fs from 'fs';
import * as path from 'path';
import { nanoid } from 'nanoid';
import { isWithin, type AgentInfo, type AgentStore, type AgentTask } from './agents.js';
import type { AcpEvent, SessionMeta, StudioResult } from './types.js';
import { clip, formatTurns, latestTurn } from './transcript.js';
import { makeTaskNotice, noticeBody, noticesBlock, taskNoticeText, type TaskNotice } from './task-notice.js';

/** What the runtime needs from the SessionManager. */
export interface AgentHost {
  readonly agents: AgentStore;
  create(opts: { cwd: string; name: string; agentId: string; agentTask: string }): SessionMeta;
  meta(sid: string): SessionMeta | null;
  /** The live AcpSession, or null when the session is gone or asleep. */
  live(sid: string): any | null;
  /** Thread events, waking the session if it is asleep. */
  events(sid: string): AcpEvent[];
  prompt(sid: string, blocks: any[]): void;
  kill(sid: string): void;
  newConversation(sid: string): void;
}

type Outcome = 'done' | 'waiting' | 'exited' | 'timeout';

const DEFAULT_WAIT_S = 300;
const MAX_WAIT_S = 1800;

// Rotation thresholds, as a share of the context window: past SOON the front
// chat restarts after sitting idle for ROTATE_IDLE_MS; past NOW, at its next idle.
const ROTATE_SOON = Number(process.env.AGENT_STUDIO_ROTATE_SOON) || 0.6;
const ROTATE_NOW = Number(process.env.AGENT_STUDIO_ROTATE_NOW) || 0.85;
const ROTATE_IDLE_MS = Number(process.env.AGENT_STUDIO_ROTATE_IDLE_MS) || 10 * 60_000;

export const FLUSH_MESSAGE =
  '[Agent Studio] This conversation is getting long, so it will be restarted after this turn. Only ROLE.md, MEMORY.md and ' +
  'your task list carry over. Update MEMORY.md now with anything from this conversation you will need later: decisions, ' +
  'requests from the user that are still open, what each open task is for and where it stands. Then reply with one short line.';

const ok = (text: string): StudioResult => ({ text });
const err = (text: string): StudioResult => ({ text, isError: true });

interface ExecResult { code: number; stdout: string; stderr: string }
function run(cmd: string, args: string[], cwd: string, timeoutMs = 120_000): Promise<ExecResult> {
  return new Promise((resolve) => {
    execFile(cmd, args, { cwd, timeout: timeoutMs, maxBuffer: 8 * 1024 * 1024, env: { ...process.env, GIT_TERMINAL_PROMPT: '0' } },
      (e: any, stdout, stderr) => resolve({ code: e ? (typeof e.code === 'number' ? e.code : 1) : 0, stdout: String(stdout), stderr: String(stderr || e?.message || '') }));
  });
}
async function git(cwd: string, args: string[], timeoutMs?: number): Promise<string> {
  const r = await run('git', args, cwd, timeoutMs);
  if (r.code !== 0) throw new Error(`git ${args[0]} failed: ${(r.stderr || r.stdout).trim().split('\n').slice(-3).join(' ')}`);
  return r.stdout.trim();
}

const slugify = (s: string, max = 32): string =>
  s.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '').slice(0, max).replace(/-$/, '') || 'task';

const isAbsolute = (p: string): boolean => p.startsWith('/') || p.startsWith('~') || /^[A-Za-z]:[\\/]/.test(p);
const isGitUrl = (s: string): boolean => /^(https?|ssh|git|file):\/\//.test(s) || /^[\w.-]+@[\w.-]+:/.test(s);

function expandHome(p: string): string {
  return p.replace(/^~(?=$|[\\/])/, process.env.HOME || '');
}

/** Per-front-chat state the runtime keeps in memory. */
interface FrontState {
  usage?: { used: number; size: number } | null;
  /** 'flushing' = the flush prompt was sent; restart at the next idle. */
  rotation?: 'flushing';
  rotateTimer?: NodeJS.Timeout;
}

export class AgentRuntime {
  private readonly _notices = new Map<string, TaskNotice[]>(); // agentId → queued notices
  private readonly _front = new Map<string, FrontState>(); // front sid → state
  /** Task sessions an agent tool is waiting on, whose stop it reports itself. */
  private readonly _awaited = new Set<string>();
  /** Last claudeStatus seen per task session, to spot the end of a turn. */
  private readonly _taskStatus = new Map<string, string | undefined>();

  constructor(private readonly host: AgentHost) {}

  // ── event hooks (called from the SessionManager's status mirror) ───────────

  onEvent(meta: SessionMeta, event: AcpEvent): void {
    if (!meta.agentId) return;
    if (meta.agentTask) this._onTaskEvent(meta, event);
    else this._onFrontEvent(meta, event);
  }

  onSessionGone(meta: SessionMeta): void {
    this._taskStatus.delete(meta.id);
    const f = this._front.get(meta.id);
    if (f?.rotateTimer) clearTimeout(f.rotateTimer);
    this._front.delete(meta.id);
    if (meta.agentId && meta.agentTask) {
      const t = this.host.agents.tasks(meta.agentId).find((x) => x.id === meta.agentTask);
      if (t && t.sid === meta.id) this.host.agents.updateTask(meta.agentId, t.id, { sid: null });
    }
  }

  private _onTaskEvent(meta: SessionMeta, event: AcpEvent): void {
    if (event.type !== 'acp_status' && event.type !== 'exit') return;
    const prev = this._taskStatus.get(meta.id);
    const next = event.type === 'exit' ? 'exit' : event.claudeStatus;
    this._taskStatus.set(meta.id, next);
    if (prev !== 'working' || next === 'working' || this._awaited.has(meta.id)) return;
    const task = this.host.agents.tasks(meta.agentId!).find((t) => t.id === meta.agentTask);
    if (!task || task.finishedAt) return;
    const status = next === 'waiting' ? 'waiting' : next === 'exit' ? 'exited' : 'done';
    const turn = latestTurn(this.host.live(meta.id)?.history ?? []);
    this._queueNotice(meta.agentId!, makeTaskNotice({ taskId: task.id, title: task.title, status, turn }));
  }

  private _onFrontEvent(meta: SessionMeta, event: AcpEvent): void {
    const st = this._front.get(meta.id) ?? {};
    this._front.set(meta.id, st);
    if (event.type === 'acp_usage') {
      st.usage = event.usage ? { used: event.usage.used, size: event.usage.size } : null;
    } else if (event.type === 'acp_user') {
      if (st.rotateTimer) { clearTimeout(st.rotateTimer); st.rotateTimer = undefined; }
    } else if (event.type === 'acp_reset') {
      st.usage = null;
    } else if (event.type === 'acp_status' && event.claudeStatus === 'idle') {
      // Let the status settle (and the adapter's usage update land) first.
      setTimeout(() => this._frontIdle(meta.id), 500);
    }
  }

  /** The front chat is free: deliver notices, else consider rotating. */
  private _frontIdle(sid: string): void {
    const meta = this.host.meta(sid);
    const acp = this.host.live(sid);
    if (!meta?.agentId || !acp || !this._isFree(acp)) return;
    if (this._deliverNotices(meta.agentId)) return;
    const st = this._front.get(sid) ?? {};
    if (st.rotation === 'flushing') {
      st.rotation = undefined;
      st.usage = null;
      process.stderr.write(`${new Date().toISOString()} agent ${meta.agentId}: starting a fresh conversation in ${sid}\n`);
      this.host.newConversation(sid);
      return;
    }
    const u = st.usage;
    if (!u || !u.size) return;
    const share = u.used / u.size;
    if (share >= ROTATE_NOW) return this._startRotation(sid);
    if (share >= ROTATE_SOON && !st.rotateTimer) {
      st.rotateTimer = setTimeout(() => {
        st.rotateTimer = undefined;
        const a = this.host.live(sid);
        if (a && this._isFree(a) && st.rotation !== 'flushing') this._startRotation(sid);
      }, ROTATE_IDLE_MS);
      st.rotateTimer.unref?.();
    }
  }

  private _startRotation(sid: string): void {
    const st = this._front.get(sid) ?? {};
    this._front.set(sid, st);
    if (st.rotateTimer) { clearTimeout(st.rotateTimer); st.rotateTimer = undefined; }
    st.rotation = 'flushing';
    this.host.prompt(sid, [{ type: 'text', text: FLUSH_MESSAGE }]);
  }

  /** Restart the agent's front chat now (with a memory flush first). */
  rotateNow(agentId: string): boolean {
    const sid = this.host.agents.get(agentId)?.frontSid;
    const acp = sid ? this.host.live(sid) : null;
    if (!sid || !acp || !this._isFree(acp)) return false;
    this._startRotation(sid);
    return true;
  }

  private _isFree(acp: any): boolean {
    return !acp._promptInFlight && acp.claudeStatus !== 'working' && acp.claudeStatus !== 'waiting' && !acp._pending?.size && !acp._pendingElicit?.size;
  }

  private _queueNotice(agentId: string, notice: TaskNotice): void {
    // A newer notice from the same task replaces one still queued.
    const q = (this._notices.get(agentId) ?? []).filter((n) => n.taskId !== notice.taskId);
    q.push(notice);
    this._notices.set(agentId, q);
    this._deliverNotices(agentId);
  }

  /** Sends queued notices to the front chat if it is free. True if sent. */
  private _deliverNotices(agentId: string): boolean {
    const q = this._notices.get(agentId);
    if (!q?.length) return false;
    const sid = this.host.agents.get(agentId)?.frontSid;
    if (!sid || !this.host.meta(sid)) return false; // no front chat: keep until one opens
    const acp = this.host.live(sid);
    // A front chat that is asleep is woken by the prompt.
    if (acp && !this._isFree(acp)) return false;
    if (this._front.get(sid)?.rotation === 'flushing') return false;
    this._notices.delete(agentId);
    this.host.prompt(sid, [noticesBlock(q)]);
    return true;
  }

  /** A front chat (re)opened: hand it anything queued while it was closed. */
  frontOpened(agentId: string): void {
    setTimeout(() => this._deliverNotices(agentId), 1000);
  }

  // ── tools ────────────────────────────────────────────────────────────────

  async handle(callerSid: string, tool: string, args: Record<string, any>): Promise<StudioResult> {
    const caller = this.host.meta(callerSid);
    const agent = caller?.agentId && !caller.agentTask ? this.host.agents.get(caller.agentId) : null;
    if (!agent) return err("Only an agent's own chat can use these tools.");
    try {
      switch (tool) {
        case 'start_task': return await this._startTask(agent, args);
        case 'list_tasks': return this._listTasks(agent, args);
        case 'read_task': return this._readTask(agent, args);
        case 'message_task': return await this._messageTask(agent, args);
        case 'wait_for_task': return await this._waitForTask(agent, args);
        case 'finish_task': return await this._finishTask(agent, args);
        default: return err(`Unknown tool: ${tool}`);
      }
    } catch (e: any) {
      return err(e?.message || String(e));
    }
  }

  private _task(agent: AgentInfo, id: unknown): AgentTask {
    const t = this.host.agents.tasks(agent.id).find((x) => x.id === id);
    if (!t) throw new Error(`No task "${id}". Use list_tasks to see your tasks.`);
    return t;
  }

  private _status(t: AgentTask): string {
    if (t.finishedAt) return 'finished';
    const m = t.sid ? this.host.meta(t.sid) : null;
    if (!m) return 'session closed';
    if (m.claudeStatus === 'working') return 'working';
    if (m.claudeStatus === 'waiting') return 'waiting for the user';
    if (m.status === 'suspended') return 'idle (asleep)';
    return 'idle';
  }

  private async _startTask(agent: AgentInfo, a: Record<string, any>): Promise<StudioResult> {
    const title = String(a.title || '').trim();
    const instructions = String(a.instructions || '').trim();
    if (!title) return err('title is required.');
    if (!instructions) return err('instructions are required: a full brief for the task.');
    const repoArg = typeof a.repo === 'string' ? a.repo.trim() : '';
    const folderArg = typeof a.folder === 'string' ? a.folder.trim() : '';
    if (repoArg && folderArg) return err('Give either repo or folder, not both.');

    const id = `${slugify(title, 24)}-${nanoid(4).toLowerCase().replace(/[^a-z0-9]/g, 'x')}`;
    const task: AgentTask = { id, title, sid: null, cwd: '', createdAt: new Date().toISOString() };

    if (repoArg) {
      const repo = await this._repo(agent, repoArg);
      const base = typeof a.base === 'string' && a.base.trim() ? a.base.trim() : await this._defaultBase(repo);
      const wanted = typeof a.branch === 'string' && a.branch.trim() ? a.branch.trim() : '';
      const branch = wanted || `${slugify(agent.name, 16)}/${id}`;
      const dir = path.join(agent.home, 'work', id);
      fs.mkdirSync(path.dirname(dir), { recursive: true });
      const exists = wanted ? (await run('git', ['rev-parse', '--verify', '--quiet', `refs/heads/${wanted}`], repo)).code === 0 : false;
      await git(repo, exists ? ['worktree', 'add', dir, wanted] : ['worktree', 'add', '-b', branch, dir, base]);
      Object.assign(task, { cwd: dir, repo, branch, base, worktree: true });
    } else if (folderArg) {
      if (!isAbsolute(folderArg)) return err('folder must be an absolute path.');
      const dir = path.resolve(expandHome(folderArg));
      this._checkAllowed(agent, dir);
      if (!fs.existsSync(dir)) return err(`Folder ${dir} does not exist.`);
      task.cwd = dir;
    } else {
      task.cwd = path.join(agent.home, 'work', id);
      fs.mkdirSync(task.cwd, { recursive: true });
    }

    // Saved before the session starts: its system prompt reads the task back.
    this.host.agents.saveTasks(agent.id, [...this.host.agents.tasks(agent.id), task]);
    const meta = this.host.create({ cwd: task.cwd, name: `${agent.name} · ${title}`, agentId: agent.id, agentTask: id });
    this.host.agents.updateTask(agent.id, id, { sid: meta.id });

    const where = task.worktree ? `in a new worktree ${task.cwd} (branch ${task.branch} from ${task.base})` : `in ${task.cwd}`;
    const head = `Started task ${id} ("${title}") ${where}.`;
    if (!a.wait) {
      this.host.prompt(meta.id, [{ type: 'text', text: instructions }]);
      return ok(`${head} You'll get a message here when it finishes its turn or needs the user.`);
    }
    const seconds = waitSeconds(a.timeout_seconds);
    const outcome = await this._send(meta.id, instructions, seconds);
    return ok(`${head}\n\n${this._outcomeText({ ...task, sid: meta.id }, outcome, seconds)}`);
  }

  /** A local repository path, or a URL cloned (or fetched) into the home's repos/. */
  private async _repo(agent: AgentInfo, spec: string): Promise<string> {
    if (isGitUrl(spec)) {
      const name = slugify(spec.replace(/\.git$/, '').split(/[/:]/).filter(Boolean).pop() || 'repo', 40);
      const dir = path.join(agent.home, 'repos', name);
      if (fs.existsSync(path.join(dir, '.git'))) {
        const origin = (await run('git', ['remote', 'get-url', 'origin'], dir)).stdout.trim();
        if (origin && origin !== spec) throw new Error(`${dir} is already a clone of ${origin}, not ${spec}.`);
        await git(dir, ['fetch', '--prune', 'origin'], 10 * 60_000);
      } else {
        fs.mkdirSync(path.dirname(dir), { recursive: true });
        await git(path.dirname(dir), ['clone', spec, dir], 30 * 60_000);
      }
      return dir;
    }
    if (!isAbsolute(spec)) throw new Error('repo must be a git URL or an absolute path to a repository.');
    const dir = path.resolve(expandHome(spec));
    this._checkAllowed(agent, dir);
    if (!fs.existsSync(dir)) throw new Error(`${dir} does not exist.`);
    try { return await git(dir, ['rev-parse', '--show-toplevel']); } catch { throw new Error(`${dir} is not a git repository.`); }
  }

  /** Local paths must lie in the agent's home or one of its allowed folders. */
  private _checkAllowed(agent: AgentInfo, dir: string): void {
    if (isWithin(dir, agent.home) || agent.allowedFolders.some((f) => isWithin(dir, f))) return;
    const list = agent.allowedFolders.length ? agent.allowedFolders.join(', ') : 'none';
    throw new Error(`${dir} is not in your allowed folders (${list}). Ask the user to add it in your agent settings.`);
  }

  /** origin's default branch when there is an origin, else the current HEAD. */
  private async _defaultBase(repo: string): Promise<string> {
    const head = (await run('git', ['symbolic-ref', '--quiet', '--short', 'refs/remotes/origin/HEAD'], repo)).stdout.trim();
    if (head) return head;
    const branch = (await run('git', ['symbolic-ref', '--quiet', '--short', 'HEAD'], repo)).stdout.trim();
    return branch || 'HEAD';
  }

  private _listTasks(agent: AgentInfo, a: Record<string, any>): StudioResult {
    const all = this.host.agents.tasks(agent.id);
    const list = a.include_finished ? all : all.filter((t) => !t.finishedAt);
    if (!list.length) return ok(all.length ? 'No open tasks.' : 'No tasks yet.');
    return ok(list.map((t) => {
      const where = t.branch ? `${t.cwd} · branch ${t.branch}` : t.cwd;
      return `- ${t.id} — "${t.title}" — ${this._status(t)} — ${where}`;
    }).join('\n'));
  }

  private _readTask(agent: AgentInfo, a: Record<string, any>): StudioResult {
    const t = this._task(agent, a.task_id);
    const head = `Task ${t.id} ("${t.title}") — ${this._status(t)}`;
    if (!t.sid || !this.host.meta(t.sid)) return ok(`${head}. Its session is closed, so there is nothing to read.`);
    const turns = typeof a.turns === 'number' ? Math.min(20, Math.max(1, Math.round(a.turns))) : 3;
    const events = this.host.events(t.sid);
    if (!events.length) return ok(`${head}. Its session is waking up; try again in a few seconds.`);
    return ok(`${head}\n\n${formatTurns(events, turns)}`);
  }

  private async _messageTask(agent: AgentInfo, a: Record<string, any>): Promise<StudioResult> {
    const t = this._task(agent, a.task_id);
    const message = String(a.message || '').trim();
    if (!message) return err('message is required.');
    if (t.finishedAt) return err(`Task ${t.id} is finished. Start a new task instead.`);
    const m = t.sid ? this.host.meta(t.sid) : null;
    if (!t.sid || !m) return err(`Task ${t.id}'s session was closed. Start a new task (you can pass its branch, ${t.branch ?? 'if any'}, to continue the work).`);
    if (m.claudeStatus === 'working') return err(`Task ${t.id} is in the middle of a turn. You'll get a message when it finishes; or call wait_for_task.`);
    if (m.claudeStatus === 'waiting') return err(`Task ${t.id} is waiting for the user to answer a prompt in Agent Studio. Ask the user to look at it.`);
    if (!a.wait) {
      this.host.prompt(t.sid, [{ type: 'text', text: message }]);
      return ok(`Sent to task ${t.id}. You'll get a message here when it finishes its turn or needs the user.`);
    }
    const seconds = waitSeconds(a.timeout_seconds);
    return ok(this._outcomeText(t, await this._send(t.sid, message, seconds), seconds));
  }

  private async _waitForTask(agent: AgentInfo, a: Record<string, any>): Promise<StudioResult> {
    const t = this._task(agent, a.task_id);
    if (!t.sid || !this.host.meta(t.sid)) return ok(`Task ${t.id} — ${this._status(t)}.`);
    const seconds = waitSeconds(a.timeout_seconds);
    const m = this.host.meta(t.sid)!;
    let outcome: Outcome;
    if (m.claudeStatus === 'waiting') outcome = 'waiting';
    else if (m.claudeStatus !== 'working') outcome = 'done';
    else outcome = await this._follow(t.sid, seconds, true);
    return ok(this._outcomeText(t, outcome, seconds));
  }

  private async _finishTask(agent: AgentInfo, a: Record<string, any>): Promise<StudioResult> {
    const t = this._task(agent, a.task_id);
    if (t.finishedAt) return ok(`Task ${t.id} was already finished.`);
    const notes: string[] = [];
    if (t.worktree && fs.existsSync(t.cwd) && !a.keep_worktree) {
      const dirty = (await run('git', ['status', '--porcelain'], t.cwd)).stdout.trim();
      if (dirty && !a.discard_changes) {
        return err(`Task ${t.id}'s worktree has uncommitted changes:\n${clip(dirty, 1500)}\nCommit them (message_task), or pass discard_changes: true to throw them away.`);
      }
    }
    // Marked finished first, so ending its session doesn't send a notice.
    this.host.agents.updateTask(agent.id, t.id, { finishedAt: new Date().toISOString() });
    if (t.sid && this.host.meta(t.sid)) this.host.kill(t.sid);
    if (t.worktree && t.repo) {
      if (t.base) {
        const ahead = (await run('git', ['rev-list', '--count', `${t.base}..${t.branch}`], t.repo)).stdout.trim();
        if (ahead) notes.push(`Branch ${t.branch} is kept, ${ahead} commit${ahead === '1' ? '' : 's'} ahead of ${t.base}.`);
      }
      if (a.keep_worktree) notes.push(`The worktree is kept at ${t.cwd}.`);
      else if (fs.existsSync(t.cwd)) {
        const r = await run('git', ['worktree', 'remove', '--force', t.cwd], t.repo);
        notes.push(r.code === 0 ? 'Removed its worktree.' : `Couldn't remove its worktree: ${r.stderr.trim()}`);
      }
    }
    this.host.agents.updateTask(agent.id, t.id, { sid: null });
    return ok([`Finished task ${t.id} ("${t.title}").`, ...notes].join(' '));
  }

  // ── waiting ──────────────────────────────────────────────────────────────

  /** Prompts `sid` and waits for that turn to end. */
  private async _send(sid: string, text: string, seconds: number): Promise<Outcome> {
    this._awaited.add(sid);
    try {
      // prompt() wakes an asleep session synchronously (a new AcpSession), and
      // it emits nothing until later, so following right after misses nothing.
      this.host.prompt(sid, [{ type: 'text', text }]);
      return await this._follow(sid, seconds, false, text);
    } finally {
      this._awaited.delete(sid);
    }
  }

  /** Follows a session until its turn ends. With `sentText`, only once that
   *  message has shown up, so a status from before it can't end the wait. */
  private _follow(sid: string, seconds: number, started: boolean, sentText?: string): Promise<Outcome> {
    const acp = this.host.live(sid);
    if (!acp) return Promise.resolve('exited');
    this._awaited.add(sid);
    return new Promise<Outcome>((resolve) => {
      let following = started;
      let stopTimer: NodeJS.Timeout | undefined;
      const done = (o: Outcome) => {
        clearTimeout(timer);
        clearTimeout(stopTimer);
        acp.listeners.delete(listener);
        if (!sentText) this._awaited.delete(sid);
        resolve(o);
      };
      const listener = (e: AcpEvent) => {
        if (!following) {
          if (e.type === 'acp_user' && sentText !== undefined && Array.isArray(e.blocks) && e.blocks[0]?.text === sentText) following = true;
          else if (e.type === 'exit') done('exited');
          return;
        }
        if (e.type === 'acp_status') {
          if (e.claudeStatus === 'waiting') done('waiting');
          else if (e.claudeStatus === 'idle') done('done');
        } else if ((e.type === 'acp_permission' || e.type === 'acp_elicitation') && !e.resolved) {
          done('waiting');
        } else if (e.type === 'acp_stop' || e.type === 'acp_error') {
          clearTimeout(stopTimer);
          stopTimer = setTimeout(() => done('done'), 3000);
        } else if (e.type === 'exit') {
          done('exited');
        }
      };
      const timer = setTimeout(() => done('timeout'), seconds * 1000);
      acp.listeners.add(listener);
    });
  }

  private _outcomeText(t: AgentTask, outcome: Outcome, seconds: number): string {
    const events = t.sid ? this.host.live(t.sid)?.history ?? [] : [];
    const status = outcome === 'waiting' ? 'waiting' : outcome === 'exited' ? 'exited' : 'done';
    const notice = makeTaskNotice({ taskId: t.id, title: t.title, status, turn: latestTurn(events) });
    if (outcome !== 'timeout') return taskNoticeText(notice);
    return `Task ${t.id} ("${t.title}"): still working after ${seconds}s (you'll get a message when it finishes; or call wait_for_task).\n\n${noticeBody(notice)}`;
  }
}

function waitSeconds(v: unknown): number {
  const n = typeof v === 'number' && Number.isFinite(v) ? v : DEFAULT_WAIT_S;
  return Math.min(MAX_WAIT_S, Math.max(1, Math.round(n)));
}
