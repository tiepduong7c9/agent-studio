// Agents: persistent, named Claude workers that outlive any one conversation.
//
// An agent is a home folder on this host, ~/.agent-studio/agents/<id>/:
//   agent.json  — id, name, one-line role, the current front-chat session
//   ROLE.md     — its job and standing rules, written with the user in a setup
//                 interview; absent until that interview finishes
//   MEMORY.md   — durable notes the agent keeps itself
//   state/      — working files, e.g. for recurring jobs
// The home is a small git repo, committed after each turn, so changes to the
// role and memory can be reviewed and rolled back.
//
// The agent talks to the user through a "front chat": an ordinary session whose
// cwd is the home and whose system prompt carries the agent rules plus ROLE.md
// and MEMORY.md (re-read at every session start). Without a ROLE.md the prompt
// is the setup interview instead.
//
// Real work happens in tasks (agent-tasks.ts): the front chat starts one with
// its `agent` MCP tools, and each task is its own session — in a fresh git
// worktree under work/ when it is about a repository (cloned into repos/ when
// given a URL). Tasks are listed in tasks.json.

import { execFile, execFileSync } from 'child_process';
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { nanoid } from 'nanoid';
import { STATE_DIR } from '../constants.js';
import { ensureHomeSettings, GH_DENY, homeInstructions, taskPermissions } from './agent-home.js';

export const AGENTS_DIR = path.join(STATE_DIR, 'agents');
const TRASH_DIR = path.join(AGENTS_DIR, '.trash');
/** Per-agent skills plugins for task sessions (see skillsPlugin): outside the
 *  homes, so an agent can't change what its plugin loads. */
const PLUGINS_DIR = path.join(STATE_DIR, 'agent-plugins');
/** Plugin skills are namespaced: the agent's skill `x` is /agent:x in a task. */
const SKILLS_PLUGIN_NAME = 'agent';

/** MEMORY.md beyond this is cut off in the prompt (the agent is told to prune). */
const MEMORY_PROMPT_CAP = 16_000;
const ROLE_PROMPT_CAP = 24_000;

export interface AgentInfo {
  id: string;
  name: string;
  /** One-line description the user gave at creation ('' when none). */
  role: string;
  /** Absolute home folder on this host. */
  home: string;
  createdAt: string;
  /** The session the user talks to the agent in, when one exists. */
  frontSid?: string | null;
  /** False until the setup interview has written ROLE.md. */
  setupDone: boolean;
  /** Folders on this host the agent's sessions may use besides its home. */
  allowedFolders: string[];
  /** Its sessions may use the GitHub CLI with the host user's gh login. */
  allowGh: boolean;
  /** The Claude account (accounts.ts) its sessions run on; null = the host user's own. */
  accountId: string | null;
  /** Tasks not finished yet (set by SessionManager.listAgents). */
  openTasks?: number;
}

/** Settings the user can change after creation. */
export interface AgentSettings {
  allowedFolders?: string[];
  allowGh?: boolean;
  /** null = the host user's own Claude login. */
  accountId?: string | null;
}

/** agent.json. */
export interface AgentFile {
  id: string;
  name: string;
  role: string;
  createdAt: string;
  frontSid?: string | null;
  allowedFolders?: string[];
  allowGh?: boolean;
  accountId?: string | null;
  /** Set on an agent imported from an archive (agent-transfer.ts). */
  importedFrom?: { host: string; id: string; exportedAt: string; importedAt: string };
}

/** A new agent id: a slug of the name and a random suffix. */
export function newAgentId(name: string): string {
  const slug = name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '').slice(0, 24) || 'agent';
  return `${slug}-${nanoid(6).toLowerCase().replace(/[^a-z0-9]/g, 'x')}`;
}

/** The host user's gh token, passed to agents allowed to use gh as GH_TOKEN
 *  (their sessions may run under another account's config, and gh may keep the
 *  token in a keychain), cached for a few minutes. Null without gh. */
let ghTokenCache: { token: string | null; at: number } | null = null;
function ghToken(): string | null {
  if (ghTokenCache && Date.now() - ghTokenCache.at < 5 * 60_000) return ghTokenCache.token;
  let token: string | null = null;
  const PATH = ['/opt/homebrew/bin', '/usr/local/bin', '/usr/bin', '/bin', path.join(os.homedir(), '.local', 'bin'), process.env.PATH || ''].join(path.delimiter);
  try {
    token = execFileSync('gh', ['auth', 'token'], { encoding: 'utf8', timeout: 10_000, env: { ...process.env, PATH }, stdio: ['ignore', 'pipe', 'ignore'] }).trim() || null;
  } catch { /* gh missing or logged out */ }
  ghTokenCache = { token, at: Date.now() };
  return token;
}

/** Absolute, normalized, without a trailing slash; ~ expanded. */
export function normalizeFolder(p: string): string {
  const expanded = p.trim().replace(/^~(?=$|[\\/])/, os.homedir());
  return path.resolve(expanded).replace(/[\\/]+$/, '') || '/';
}

/** True if `p` is `dir` or inside it. */
export function isWithin(p: string, dir: string): boolean {
  const rel = path.relative(dir, p);
  return rel === '' || (!!rel && !rel.startsWith('..') && !path.isAbsolute(rel));
}

/** A piece of work the agent handed to its own session (see agent-tasks.ts). */
export interface AgentTask {
  id: string;
  title: string;
  /** The task's session; null once finished or closed. */
  sid: string | null;
  cwd: string;
  /** For a worktree task: the repository it was made from, its branch and base. */
  repo?: string;
  branch?: string;
  base?: string;
  worktree?: boolean;
  createdAt: string;
  finishedAt?: string;
}

export interface CreateAgentOptions extends AgentSettings {
  name: string;
  role?: string;
}

function readText(file: string): string {
  try { return fs.readFileSync(file, 'utf8'); } catch { return ''; }
}

function cap(text: string, max: number, what: string): string {
  if (text.length <= max) return text;
  return `${text.slice(0, max)}\n\n[… ${what} is cut off here: it is over ${max} characters. Shorten it.]`;
}

/** True if a session in `cwd` already loads the home's .claude/skills as
 *  project skills: Claude Code looks in the cwd and its parents up to the
 *  repository root, so that is a cwd inside the home with no repository of its
 *  own below the home (a plain task folder, not a worktree). */
function reachesHomeSkills(cwd: string, home: string): boolean {
  if (!cwd || !isWithin(cwd, home)) return false;
  for (let dir = cwd; dir !== home; dir = path.dirname(dir)) {
    if (fs.existsSync(path.join(dir, '.git'))) return false;
    if (path.dirname(dir) === dir) return false;
  }
  return true;
}

function git(cwd: string, args: string[]): Promise<void> {
  return new Promise((resolve) => {
    execFile('git', args, { cwd, timeout: 15_000 }, () => resolve());
  });
}

export class AgentStore {
  constructor() {
    fs.mkdirSync(AGENTS_DIR, { recursive: true });
  }

  homeOf(id: string): string {
    return path.join(AGENTS_DIR, id);
  }

  list(): AgentInfo[] {
    let ids: string[] = [];
    try { ids = fs.readdirSync(AGENTS_DIR).filter((d) => !d.startsWith('.')); } catch { /* none */ }
    return ids.map((id) => this.get(id)).filter((a): a is AgentInfo => !!a)
      .sort((a, b) => a.createdAt.localeCompare(b.createdAt));
  }

  get(id: string): AgentInfo | null {
    if (!/^[\w-]+$/.test(id)) return null;
    const home = this.homeOf(id);
    let file: AgentFile;
    try { file = JSON.parse(fs.readFileSync(path.join(home, 'agent.json'), 'utf8')); } catch { return null; }
    return {
      id,
      name: file.name,
      role: file.role || '',
      home,
      createdAt: file.createdAt,
      frontSid: file.frontSid ?? null,
      setupDone: readText(path.join(home, 'ROLE.md')).trim().length > 0,
      allowedFolders: Array.isArray(file.allowedFolders) ? file.allowedFolders : [],
      allowGh: !!file.allowGh,
      accountId: file.accountId ?? null,
    };
  }

  create(opts: CreateAgentOptions): AgentInfo {
    const name = opts.name.trim();
    if (!name) throw new Error('An agent needs a name.');
    const id = newAgentId(name);
    const home = this.homeOf(id);
    fs.mkdirSync(path.join(home, 'state'), { recursive: true });
    const allowedFolders = this.checkFolders(opts.allowedFolders ?? []);
    const file: AgentFile = { id, name, role: (opts.role || '').trim(), createdAt: new Date().toISOString(), frontSid: null, allowedFolders, allowGh: !!opts.allowGh, accountId: opts.accountId ?? null };
    fs.writeFileSync(path.join(home, 'agent.json'), JSON.stringify(file, null, 2) + '\n');
    fs.writeFileSync(path.join(home, 'MEMORY.md'), `# ${name}'s memory\n`);
    fs.writeFileSync(path.join(home, 'state', '.gitkeep'), '');
    this.ensureHome(id);
    void git(home, ['init', '-q']).then(() => this.commit(id, 'Create agent'));
    return this.get(id)!;
  }

  /** Files every home needs; also brings agents made by older engines up to date.
   *  Never overwrites: the user may have edited them. */
  ensureHome(id: string): void {
    const home = this.homeOf(id);
    const write = (rel: string, text: string) => {
      const fp = path.join(home, rel);
      if (fs.existsSync(fp)) return;
      fs.mkdirSync(path.dirname(fp), { recursive: true });
      fs.writeFileSync(fp, text);
    };
    // Clones and task worktrees are not part of the agent's own history;
    // CLAUDE.md and .claude/settings.json are, so edits to them are tracked.
    write('.gitignore', 'repos/\nwork/\n');
    // Where the agent may work, as instructions (see agent-home.ts).
    write('CLAUDE.md', homeInstructions());
    // Its permissions: created, or missing keys added to the user's file.
    try { ensureHomeSettings(home); } catch (e) {
      console.warn(`[agents] can't update the settings of ${id}: ${(e as Error).message}`);
    }
  }

  tasks(id: string): AgentTask[] {
    try {
      const list = JSON.parse(fs.readFileSync(path.join(this.homeOf(id), 'tasks.json'), 'utf8'));
      return Array.isArray(list) ? list : [];
    } catch { return []; }
  }

  saveTasks(id: string, tasks: AgentTask[]): void {
    try {
      fs.writeFileSync(path.join(this.homeOf(id), 'tasks.json'), JSON.stringify(tasks, null, 2) + '\n');
    } catch { /* agent gone */ }
  }

  updateTask(id: string, taskId: string, patch: Partial<AgentTask>): AgentTask | null {
    const tasks = this.tasks(id);
    const t = tasks.find((x) => x.id === taskId);
    if (!t) return null;
    Object.assign(t, patch);
    this.saveTasks(id, tasks);
    return t;
  }

  setFrontSid(id: string, sid: string | null): void {
    this._patchFile(id, { frontSid: sid });
  }

  /** Updates the agent's settings. Throws for a folder that is missing. */
  updateSettings(id: string, settings: AgentSettings): AgentInfo {
    if (!this.get(id)) throw new Error(`Unknown agent ${id}`);
    const patch: Partial<AgentFile> = {};
    if (settings.allowedFolders) patch.allowedFolders = this.checkFolders(settings.allowedFolders);
    if (settings.allowGh !== undefined) patch.allowGh = !!settings.allowGh;
    if (settings.accountId !== undefined) patch.accountId = settings.accountId || null;
    this._patchFile(id, patch);
    return this.get(id)!;
  }

  /** Normalized, de-duplicated folders; throws for one that is missing or too broad. */
  checkFolders(folders: string[]): string[] {
    const out: string[] = [];
    for (const f of folders) {
      if (typeof f !== 'string' || !f.trim()) continue;
      const dir = normalizeFolder(f);
      if (dir === '/' || dir === os.homedir()) throw new Error(`${dir} is too broad: pick a project folder.`);
      let st: fs.Stats | null = null;
      try { st = fs.statSync(dir); } catch { /* missing */ }
      if (!st?.isDirectory()) throw new Error(`${dir} is not a folder on this host.`);
      if (!out.includes(dir)) out.push(dir);
    }
    return out;
  }

  private _patchFile(id: string, patch: Partial<AgentFile>): void {
    const fp = path.join(this.homeOf(id), 'agent.json');
    try {
      const file: AgentFile = JSON.parse(fs.readFileSync(fp, 'utf8'));
      Object.assign(file, patch);
      fs.writeFileSync(fp, JSON.stringify(file, null, 2) + '\n');
    } catch { /* agent gone */ }
  }

  /** The folders a session of the agent may use: its own working folder, the
   *  allowed folders, and for a task made from a clone in the home, that clone. */
  workingFolders(id: string, taskId?: string): string[] {
    const agent = this.get(id);
    if (!agent) return [];
    const extra = [...agent.allowedFolders];
    const task = taskId ? this.tasks(id).find((t) => t.id === taskId) : undefined;
    if (task?.repo && isWithin(task.repo, agent.home) && !extra.includes(task.repo)) extra.push(task.repo);
    return extra;
  }

  /** Claude Code options for the agent's sessions (sent as the adapter's
   *  _meta.claudeCode.options), read when a session starts or resumes:
   *  the allowed folders as working directories, the gh token when gh is
   *  allowed, and a few flag settings. What restricts the session lives in the
   *  home (see agent-home.ts): .claude/settings.json and CLAUDE.md, brought up
   *  to date here first. The session runs in auto mode (acp-session.cjs).
   *
   *  The front chat's cwd is the home, so Claude Code loads the home's settings
   *  itself. A task's cwd is its worktree, so it gets the home's permissions as
   *  flag settings instead (taskPermissions: path rules made absolute, the
   *  self-edit and credential deny rules always in). Both get a Read deny for
   *  the gh login when the agent isn't allowed gh. A gh deny the user wrote
   *  into the home's own files still applies to the front chat (it loads
   *  them itself); the engine never removes the user's rules there.
   *
   *  The agent's home is readable (never writable, beyond the working folders
   *  inside it) by every session of the agent, without prompts: tasks are
   *  told to read the role, memory and the agent's skills, and a read outside
   *  the working directories would otherwise ask (in Manual mode, or go to
   *  auto mode's review). So a Read allow rule for the home, not a working
   *  directory: the write block still refuses file edits there.
   *  The agent's own skills (<home>/.claude/skills) load in tasks through a
   *  small local plugin (see skillsPlugin); the front chat, whose cwd is the
   *  home, and plain task folders in the home load them as project skills
   *  already, so they get no plugin. */
  sessionOptions(id: string, taskId?: string): Record<string, unknown> | null {
    const agent = this.get(id);
    if (!agent) return null;
    this.ensureHome(id);
    const folders = this.workingFolders(id, taskId);
    const task = taskId ? this.tasks(id).find((t) => t.id === taskId) : undefined;
    const plugin = task && !reachesHomeSkills(task.cwd, agent.home) ? this.skillsPlugin(id) : null;
    // Read-only paths: the home, and the skills plugin of a task, in both
    // spellings (as written and with links resolved).
    const readOnly = [agent.home, ...(plugin ? [plugin] : [])];
    const readSpellings = [...new Set(readOnly.flatMap((p) => {
      try { return [p, fs.realpathSync(p)]; } catch { return [p]; }
    }))];
    const readAllow = readSpellings.map((p) => `Read(/${p}/**)`);
    const token = agent.allowGh ? ghToken() : null;
    const base: Record<string, unknown> = task ? taskPermissions(agent.home) : {};
    const list = (v: unknown) => (Array.isArray(v) ? v as string[] : []);
    const allow = [...new Set([...list(base.allow), ...readAllow])];
    // The gh login is denied unless the agent may use gh (a setting, so added
    // here rather than written to the home).
    const deny = agent.allowGh
      ? list(base.deny).filter((r) => r !== GH_DENY)
      : [...new Set([...list(base.deny), GH_DENY])];
    return {
      additionalDirectories: folders,
      ...(plugin ? { plugins: [{ type: 'local', path: plugin }] } : {}),
      ...(token ? { env: { GH_TOKEN: token } } : {}),
      settings: {
        permissions: { ...base, allow, ...(deny.length ? { deny } : {}) },
      },
    };
  }

  /** A local Claude Code plugin that carries the agent's own skills
   *  (<home>/.claude/skills) into its task sessions, whose cwd is a worktree
   *  and so don't load the home's project skills. It lives outside the home,
   *  where the agent can't write: a manifest and a `skills` link to the home's
   *  folder, so the skills stay the agent's own and edits show up at the next
   *  session start. They are offered as /agent:<skill>. Null when the agent
   *  has no skills (or the plugin can't be made). */
  skillsPlugin(id: string): string | null {
    const skills = path.join(this.homeOf(id), '.claude', 'skills');
    const dir = path.join(PLUGINS_DIR, id);
    try {
      if (!fs.statSync(skills).isDirectory()) throw new Error('not a folder');
    } catch {
      fs.rmSync(dir, { recursive: true, force: true });
      return null;
    }
    try {
      fs.mkdirSync(path.join(dir, '.claude-plugin'), { recursive: true });
      const manifest = path.join(dir, '.claude-plugin', 'plugin.json');
      const text = JSON.stringify({ name: SKILLS_PLUGIN_NAME, description: "The agent's own skills, from its home's .claude/skills." }, null, 2) + '\n';
      if (readText(manifest) !== text) fs.writeFileSync(manifest, text);
      const link = path.join(dir, 'skills');
      let current: string | null = null;
      try { current = fs.readlinkSync(link); } catch { /* missing, or not a link */ }
      if (current !== skills) {
        fs.rmSync(link, { recursive: true, force: true });
        fs.symlinkSync(skills, link, process.platform === 'win32' ? 'junction' : 'dir');
      }
      return dir;
    } catch (e) {
      console.warn(`[agents] can't set up the skills plugin for ${id}: ${(e as Error).message}`);
      return null;
    }
  }

  /** Moves the home to agents/.trash rather than deleting it outright. */
  remove(id: string): boolean {
    const home = this.homeOf(id);
    if (!this.get(id)) return false;
    fs.mkdirSync(TRASH_DIR, { recursive: true });
    fs.renameSync(home, path.join(TRASH_DIR, `${id}-${Date.now()}`));
    fs.rmSync(path.join(PLUGINS_DIR, id), { recursive: true, force: true });
    return true;
  }

  /** Commits whatever changed in the home (best effort; needs git on PATH). */
  async commit(id: string, message: string): Promise<void> {
    const home = this.homeOf(id);
    if (!fs.existsSync(path.join(home, '.git'))) return;
    await git(home, ['add', '-A']);
    await git(home, ['-c', 'user.name=Agent Studio', '-c', 'user.email=agent-studio@localhost', 'commit', '-q', '-m', message]);
  }

  /** What the agent's sessions append to Claude Code's system prompt: the
   *  front chat's, or with `taskId` the prompt of one of its task sessions. */
  systemPrompt(id: string, taskId?: string): string | null {
    const agent = this.get(id);
    if (!agent) return null;
    const role = readText(path.join(agent.home, 'ROLE.md')).trim();
    const memory = readText(path.join(agent.home, 'MEMORY.md')).trim();
    const roleBlock = `<role file="${path.join(agent.home, 'ROLE.md')}">\n${cap(role, ROLE_PROMPT_CAP, 'ROLE.md')}\n</role>`;
    const memoryBlock = `<memory file="${path.join(agent.home, 'MEMORY.md')}">\n${cap(memory, MEMORY_PROMPT_CAP, 'MEMORY.md')}\n</memory>`;

    if (taskId) {
      const task = this.tasks(id).find((t) => t.id === taskId);
      return [taskRules(agent, task), role ? roleBlock : '', memoryBlock].filter(Boolean).join('\n\n');
    }

    const parts = [agentRules(agent)];
    parts.push(role ? roleBlock : setupInterview(agent));
    parts.push(memoryBlock);
    const open = this.tasks(id).filter((t) => !t.finishedAt);
    if (open.length) {
      parts.push(`<open_tasks note="as of when this conversation started; list_tasks has their live status">\n${open.map(describeTask).join('\n')}\n</open_tasks>`);
    }
    return parts.join('\n\n');
  }
}

/** The first message of a new agent's front chat, sent as the user. */
export function kickoffMessage(agent: AgentInfo): string {
  return agent.role
    ? `Hi ${agent.name}. I'd like you to be: ${agent.role}. Let's set you up.`
    : `Hi ${agent.name}. Let's set you up.`;
}

function agentRules(agent: AgentInfo): string {
  return `# You are ${agent.name}, an agent in Agent Studio

You are a persistent agent, not a one-off session. The user created you for an ongoing job and talks to you here, in your front chat.
${agent.role ? `The user described you as: ${agent.role}\n` : ''}
Your home folder is ${agent.home}, which is also your working directory. It holds:
- ROLE.md: your job and standing rules, agreed with the user. Do not change it on your own initiative. When the user gives you a new standing rule or changes your job, show the exact edit you would make to ROLE.md and apply it only once they agree.
- MEMORY.md: your own durable notes, included below. Conversations with you are restarted from time to time, and only ROLE.md and MEMORY.md carry over, so anything you need to remember must be in MEMORY.md. When you learn something worth keeping (a preference, a decision, where something lives, a fact about the user's projects or people), update MEMORY.md straight away. Keep it short and current: rewrite or delete entries that are stale instead of only appending, and keep it well under 200 lines. Don't store secrets in it.
- state/: put working files and state for recurring jobs here (for example what you last checked or reported), not in the conversation.
- CLAUDE.md and .claude/settings.json: where you may work and your permissions, set by the user. Follow them; don't change them.
Your home is a git repository that Agent Studio commits after each turn, so don't commit there yourself.

${folderRules(agent)}

${shellRules()}

${showingRules()}

## Doing work: tasks
This chat is for talking with the user and keeping track of things. Do real work — changing code, investigating a bug, anything that takes more than a few quick steps — in a task, using your \`agent\` tools (start_task and the rest), not in this chat:
- A task is a separate session that works on one thing. For a git repository (a folder path or a URL), it gets its own worktree on a new branch, so tasks never touch the user's checkout or each other. A URL is cloned into your home's repos/ folder the first time and fetched after that.
- Write the task's instructions as a full brief: it starts with your role and memory but none of this conversation.
- You can run several tasks at once. You get a message here when a task finishes its turn or needs the user; then read it with read_task, reply with message_task, or report to the user.
- Once a task's work is pushed, merged or abandoned, close it with finish_task. Its branch is kept.
- The user can open any task session and talk to it directly.
Simple questions and quick lookups you can answer here directly.

Messages starting with "[Agent Studio]" come from the app, not the user.`;
}

function folderRules(agent: AgentInfo): string {
  const list = agent.allowedFolders.length
    ? agent.allowedFolders.map((f) => `- ${f}`).join('\n')
    : '(none yet)';
  return `## Folders you may use
Besides your home, the user has allowed these folders on this machine:
${list}
You and your tasks work only there: file tools refuse to edit other paths, reads of keys and logins are denied, and you must not read or change anything else, with any tool or shell command — not keys and credentials (~/.ssh, ~/.aws, …), not the user's other projects or personal folders, not other agents' homes. Don't search the disk for projects. Repositories given as git URLs are fine: start_task clones them into your home. If you need another folder, ask the user to add it in your agent settings (right-click you in Agent Studio's Team list, then "Agent settings…").
${agent.allowGh
    ? 'The GitHub CLI (gh) is available to you and your tasks, logged in as the user; still follow your role on what needs their approval (pushing, opening or merging pull requests, commenting).'
    : "The GitHub CLI (gh) is not enabled for you. If you need it, ask the user to turn on \"Allow GitHub CLI\" in your agent settings."}`;
}

/** How to shape shell commands so auto mode can approve them. Claude Code
 *  (2.1.322) checks file reads in a command against the Read deny rules (keys
 *  and logins); a relative path after a `cd` it can't follow (other than the
 *  one-line `cd <dir> && …` form) makes that check ask, and auto mode then
 *  has to review the command or hand it to the user. Without the read block
 *  (see agent-home.ts) other untraceable commands no longer prompt as such,
 *  but short, plain commands are still the easiest to review. */
function shellRules(): string {
  return `## Shell commands
Your session runs in auto mode: Claude Code reviews and approves most commands by itself. Keep commands easy to review, or it may stop and ask the user while you wait:
- Read, search and list files with the Read, Grep and Glob tools, not cat, grep, sed or find in the shell.
- In the shell, use absolute paths or paths relative to your working directory, without \`cd\`. If you need \`cd\`, use it once, at the start of a single line, followed only by \`&&\` or \`|\`: \`cd <dir> && cmd | head\`.
- Edit files with the Edit and Write tools, not scripts or heredocs.
- Prefer one command per call over multi-line scripts.`;
}

/** How to show the user pictures and rendered HTML in the chat (see the
 *  app's ChatMedia.tsx: markdown images, tool image blocks, ```html previews). */
function showingRules(): string {
  return `## Showing images and HTML
The chat renders images and HTML, so you can show the user things instead of describing them:
- Images: \`![caption](path)\`. The path can be absolute or relative to your working directory, and must be inside the project folder open in Agent Studio. https URLs and \`data:image/png;base64,…\` URIs work too. The user can click an image to view it full size.
- HTML: a fenced \`\`\`html block shows as a live preview (with a Code toggle). Its scripts run isolated from the app: they can reach the web but not files or the app, and links open in the browser. Keep it self-contained: inline CSS and JS, or https CDN links. Good for small demos, mockups and charts.`;
}

function describeTask(t: AgentTask): string {
  const where = t.branch ? `${t.cwd} (branch ${t.branch})` : t.cwd;
  return `- ${t.id}: ${t.title} — ${where}`;
}

function taskRules(agent: AgentInfo, task: AgentTask | undefined): string {
  const title = task?.title ?? 'a task';
  const where = task?.worktree
    ? `Your folder is ${task.cwd}: a git worktree of ${task.repo}, on the new branch ${task.branch} (from ${task.base}), made just for this task. Commit your work on this branch as you go.`
    : task ? `Your folder is ${task.cwd}.` : '';
  return `# A task for ${agent.name}

You are working on one task for ${agent.name}, a persistent agent in Agent Studio. ${agent.name} started this session, sends you messages and reads your replies; the user can also open this session and talk to you directly.

Task: ${title}
${where}

Work only on this task. ${agent.name}'s role and memory follow: the rules in the role come from the user and apply to you too. The memory is for reference — don't edit it or anything else in ${agent.home}. You can read that folder without asking, but outside your own folder you can't write to it.${skillsNote(agent, task)}
Work only in your folder, ${agent.name}'s home and its allowed folders${agent.allowedFolders.length ? ` (${agent.allowedFolders.join(', ')})` : ''}. Never read or change files anywhere else — not keys and credentials (~/.ssh, ~/.aws, …), not the user's other projects or personal folders, not other agents' homes. If the task needs something outside, say so in your report instead of finding another way to it.
Don't push, open pull requests, merge or deploy unless the role or your instructions say to.
End every turn with a short report for ${agent.name}: what you did, what is left, and anything that needs a decision.

${shellRules()}

${showingRules()}`;
}

/** Where a task finds the agent's own skills, if it has any (see sessionOptions). */
function skillsNote(agent: AgentInfo, task: AgentTask | undefined): string {
  const dir = path.join(agent.home, '.claude', 'skills');
  if (!fs.existsSync(dir)) return '';
  const how = task && reachesHomeSkills(task.cwd, agent.home) ? 'as your skills' : `as /${SKILLS_PLUGIN_NAME}:<skill>`;
  return ` ${agent.name}'s own skills (${dir}) are available to you ${how}.`;
}

function setupInterview(agent: AgentInfo): string {
  return `# Setup interview (you have no ROLE.md yet)

This is your first conversation. Before anything else, interview the user to set yourself up, then write your ROLE.md.

Cover these, a few questions at a time (use the AskUserQuestion tool when there are clear choices):
1. The job: what you are for, and what a good outcome looks like.
2. Scope: which projects and repositories you will work with. Local folders must be in your allowed folders (listed above); if one isn't, tell the user to add it in your agent settings. Git URLs are fine as they are.
3. Schedule: whether you run on a schedule (what, and how often) or only when asked.
4. Limits: what you must never do, and what needs their approval first (pushing, merging, deleting, messaging people, spending money).
5. Reporting: how and when to report back, and how much detail they want.
6. Anything about them you should know: their role, preferences, tone.

Keep it brief: two to four rounds is usually enough. Fill gaps with sensible defaults and say what you assumed rather than asking about everything. If they already gave details, don't ask again.

Then show the full draft of ROLE.md in a markdown code block, using this structure:

# ${agent.name}
## Job
## Scope
## Schedule
## How I work
## Rules
(Never / Ask first)
## Reporting

Apply any changes they ask for. Once they approve, write it to ROLE.md in your home folder, and put what you learned about the user that is not a rule into MEMORY.md. Then tell them setup is done, and that from now on they can just chat with you and can edit ROLE.md at any time.`;
}
