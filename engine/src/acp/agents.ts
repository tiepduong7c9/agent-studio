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
import { fileURLToPath } from 'url';
import { nanoid } from 'nanoid';
import { STATE_DIR } from '../constants.js';
import { ACCOUNTS_DIR } from './accounts.js';
import { homeSettingsFiles, mergeSandbox, readsAroundWrites, readUserSandbox } from './agent-sandbox.js';
import { bwrapArgs, checkBwrap, describeCommand, prepareConfigDir, secretPaths, SYSTEM_RO, type IsolationPlan } from './isolation.js';

export const AGENTS_DIR = path.join(STATE_DIR, 'agents');
/** Per-agent folders of isolated mode (see isolation.ts): the private Claude
 *  config folder and the task-tools socket. Outside the homes. */
const ISOLATION_DIR = path.join(STATE_DIR, 'isolation');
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
  /** Its sessions run unattended in an isolated box (Linux, bwrap): no
   *  approval prompts, and only its own folders visible. See isolation.ts. */
  isolated: boolean;
  /** Tasks not finished yet (set by SessionManager.listAgents). */
  openTasks?: number;
}

/** Settings the user can change after creation. */
export interface AgentSettings {
  allowedFolders?: string[];
  allowGh?: boolean;
  /** null = the host user's own Claude login. */
  accountId?: string | null;
  isolated?: boolean;
}

interface AgentFile {
  id: string;
  name: string;
  role: string;
  createdAt: string;
  frontSid?: string | null;
  allowedFolders?: string[];
  allowGh?: boolean;
  accountId?: string | null;
  isolated?: boolean;
}

/** How to start an isolated session's adapter (see AgentStore.isolationLaunch). */
export interface IsolationLaunch {
  argv: string[];
  /** Set on top of the session's env. */
  env: Record<string, string>;
  /** Removed from the session's env. */
  unsetEnv: string[];
  /** Applied right after every session/new and session/load. */
  permissionMode: string;
}

/** What isolationLaunch needs from the session manager. */
export interface IsolationContext {
  /** The adapter command line it would run unboxed: [node, adapter entry]. */
  argv: string[];
  /** The Claude config folder of the agent's account, and its .claude.json. */
  realConfigDir: string;
  realClaudeJson: string;
  /** The front chat's task-tools socket, if it has one. */
  socket?: string | null;
}

/** The engine's own folder (dist/ and node_modules/), read-only in a box. */
const ENGINE_ROOT = path.dirname(path.dirname(fileURLToPath(import.meta.url)));

// macOS services sandboxed commands need to check TLS certificates (Go tools
// such as gh fail without them) and to reach the gh token's keychain entry.
const TRUST_SERVICES = ['com.apple.trustd.agent', 'com.apple.SecurityServer', 'com.apple.securityd.xpc'];

/** The host user's gh token, read outside the sandbox (the sandbox can't reach
 *  the keychain gh keeps it in), cached for a few minutes. Null without gh. */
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

// Folders Bash commands of an agent's sessions may not read, unless they are
// (inside) an allowed folder: the personal and removable-media folders macOS
// guards with a privacy prompt, so an agent never sets one off. Its file tools
// are limited further, to its working directories only.
const PRIVATE_FOLDERS = ['Desktop', 'Documents', 'Downloads', 'Pictures', 'Movies', 'Music', 'Public',
  'Library/Mobile Documents', 'Library/CloudStorage', 'Library/Mail', 'Library/Messages', 'Library/Calendars',
  'Library/Application Support/AddressBook', 'Library/Photos'];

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
      isolated: !!file.isolated,
    };
  }

  create(opts: CreateAgentOptions): AgentInfo {
    const name = opts.name.trim();
    if (!name) throw new Error('An agent needs a name.');
    const slug = name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '').slice(0, 24) || 'agent';
    const id = `${slug}-${nanoid(6).toLowerCase().replace(/[^a-z0-9]/g, 'x')}`;
    const home = this.homeOf(id);
    fs.mkdirSync(path.join(home, 'state'), { recursive: true });
    const allowedFolders = this._checkFolders(opts.allowedFolders ?? []);
    const file: AgentFile = { id, name, role: (opts.role || '').trim(), createdAt: new Date().toISOString(), frontSid: null, allowedFolders, allowGh: !!opts.allowGh, accountId: opts.accountId ?? null, isolated: !!opts.isolated };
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
    // Clones and task worktrees are not part of the agent's own history.
    write('.gitignore', 'repos/\nwork/\n');
    // The front chat may use its task tools and keep its memory and state
    // without asking; changing ROLE.md always needs the user's approval.
    write('.claude/settings.json', JSON.stringify({
      permissions: {
        allow: ['mcp__agent__*', 'Edit(/MEMORY.md)', 'Edit(/state/**)'],
        ask: ['Edit(/ROLE.md)'],
      },
    }, null, 2) + '\n');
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
    if (settings.allowedFolders) patch.allowedFolders = this._checkFolders(settings.allowedFolders);
    if (settings.allowGh !== undefined) patch.allowGh = !!settings.allowGh;
    if (settings.accountId !== undefined) patch.accountId = settings.accountId || null;
    if (settings.isolated !== undefined) patch.isolated = !!settings.isolated;
    this._patchFile(id, patch);
    return this.get(id)!;
  }

  private _checkFolders(folders: string[]): string[] {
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
   *  _meta.claudeCode.options): the allowed folders as working directories, and
   *  settings that keep the session inside them — its file tools can't read or
   *  write anywhere else, and its shell commands run in Claude Code's sandbox,
   *  which can write only to the working directories and can't read the user's
   *  private folders (Desktop, Documents, …) unless allowed.
   *
   *  The agent's home is readable (never writable, beyond the working folders
   *  inside it) by every session of the agent, without prompts. A task's cwd is
   *  its worktree, so without this its file tools refuse the home (the read
   *  block) and shell reads of it are asked about or refused by the sandbox —
   *  yet tasks are told to read the role, memory and the agent's skills:
   *  - permissions.blockReadsExemptPaths lets the file tools through the read
   *    block for the home without making it a working directory, so the write
   *    block still refuses writes there (a host-only key: Claude Code reads it
   *    only from --settings, i.e. this `settings` option);
   *  - a Read allow rule so those reads, and shell commands that read there,
   *    don't prompt;
   *  - sandbox allowRead so sandboxed commands can read it. For a task whose
   *    worktree or clone is inside the home, that is the home's contents
   *    around them rather than the home itself (see readsAroundWrites: on
   *    Linux the home would otherwise be bound read-only over the worktree,
   *    and no command could start).
   *  The agent's own skills (<home>/.claude/skills) load in tasks through a
   *  small local plugin (see skillsPlugin); the front chat, whose cwd is the
   *  home, and plain task folders in the home load them as project skills
   *  already, so they get no plugin.
   *
   *  Sandboxed Bash commands run without a prompt (autoAllowBashIfSandboxed):
   *  the sandbox is the boundary. Commands that would run outside it, and deny
   *  and content-scoped ask rules, still follow the normal permission flow.
   *
   *  The user's own `sandbox` block in the home's .claude/settings.json and
   *  settings.local.json (allowUnsandboxedCommands, autoAllowBashIfSandboxed,
   *  excludedCommands, extra filesystem/network entries) is merged in, for the
   *  front chat and its tasks alike (see agent-sandbox.ts). It is read here,
   *  when a session starts or resumes, so a change to those files applies from
   *  the next session start; a running session keeps the sandbox it started
   *  with. The agent can't change those files itself: they are denied to its
   *  file tools and to its sandboxed commands below. */
  sessionOptions(id: string, taskId?: string): Record<string, unknown> | null {
    const agent = this.get(id);
    if (!agent) return null;
    const folders = this.workingFolders(id, taskId);
    const home = os.homedir();
    // Also the Claude accounts' folders: on Linux their logins are plain files.
    const denyRead = [...PRIVATE_FOLDERS.map((f) => path.join(home, f)), ACCOUNTS_DIR, ...(process.platform === 'darwin' ? ['/Volumes'] : [])];
    const task = taskId ? this.tasks(id).find((t) => t.id === taskId) : undefined;
    const plugin = task && !reachesHomeSkills(task.cwd, agent.home) ? this.skillsPlugin(id) : null;
    // Read-only paths: the home, and the skills plugin of a task. The exempt
    // list takes paths as written (links not followed), so give both spellings.
    const readOnly = [agent.home, ...(plugin ? [plugin] : [])];
    const readSpellings = [...new Set(readOnly.flatMap((p) => {
      try { return [p, fs.realpathSync(p)]; } catch { return [p]; }
    }))];
    // gh: its config (Claude Code's sandbox keeps credential folders out of
    // reach by default) and its token, which the sandbox can't read from the keychain.
    const allowRead = [...folders, ...readOnly, ...(agent.allowGh ? [path.join(home, '.config', 'gh')] : [])];
    const token = agent.allowGh ? ghToken() : null;
    const settingsFiles = homeSettingsFiles(agent.home);
    // The session's cwd is writable anyway (Claude Code adds it); listed so
    // the read list below is worked out around it too.
    const cwd = task ? task.cwd : agent.home;
    if (agent.isolated) {
      // The outer box (isolationLaunch) is the boundary: Claude Code's own
      // sandbox is off and the session runs in bypassPermissions, so nothing
      // asks. Deny rules still apply in that mode; the box also mounts these
      // files read-only.
      return {
        additionalDirectories: folders,
        ...(plugin ? { plugins: [{ type: 'local', path: plugin }] } : {}),
        ...(token ? { env: { GH_TOKEN: token } } : {}),
        settings: {
          permissions: { deny: settingsFiles.map((f) => `Edit(/${f})`) },
          sandbox: { enabled: false },
        },
      };
    }
    const allowWrite = [...new Set([cwd, ...folders])];
    const sandbox = mergeSandbox({
      enabled: true,
      allowUnsandboxedCommands: false,
      autoAllowBashIfSandboxed: true,
      filesystem: { denyRead, allowRead, allowWrite, denyWrite: settingsFiles },
      network: { allowedDomains: ['*'], ...(process.platform === 'darwin' ? { allowMachLookup: TRUST_SERVICES } : {}) },
    }, readUserSandbox(settingsFiles));
    // No readable folder may contain a writable one: on Linux it would be
    // bound read-only over it (see readsAroundWrites). A task's home is split
    // around its worktree and clone.
    const fsBlock = sandbox.filesystem as { allowRead?: string[]; allowWrite?: string[] };
    fsBlock.allowRead = readsAroundWrites(fsBlock.allowRead ?? [], fsBlock.allowWrite ?? []);
    return {
      additionalDirectories: folders,
      ...(plugin ? { plugins: [{ type: 'local', path: plugin }] } : {}),
      ...(token ? { env: { GH_TOKEN: token } } : {}),
      settings: {
        permissions: {
          blockReadsOutsideWorkingDirectories: true,
          blockWritesOutsideWorkingDirectories: true,
          blockReadsExemptPaths: readSpellings,
          allow: readSpellings.map((p) => `Read(/${p}/**)`),
          // Its sandbox overrides come from these files: only the user edits them.
          deny: settingsFiles.map((f) => `Edit(/${f})`),
        },
        sandbox,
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
    const stamp = Date.now();
    fs.renameSync(home, path.join(TRASH_DIR, `${id}-${stamp}`));
    fs.rmSync(path.join(PLUGINS_DIR, id), { recursive: true, force: true });
    // Isolated mode's private config folder holds its transcripts: trash it too.
    try { fs.renameSync(this.isolationDir(id), path.join(TRASH_DIR, `${id}-${stamp}-isolation`)); } catch { /* never isolated */ }
    return true;
  }

  /** The agent's isolated-mode folder (private Claude config, sockets). */
  isolationDir(id: string): string {
    return path.join(ISOLATION_DIR, id);
  }

  /** Its private Claude config folder: CLAUDE_CONFIG_DIR of its isolated
   *  sessions, inside and outside the box (transcripts live there). */
  isolatedConfigDir(id: string): string {
    return path.join(this.isolationDir(id), 'claude');
  }

  /** Where the front chat's task-tools socket goes (see SessionManager). */
  isolationSocket(id: string, sid: string): string {
    return path.join(this.isolationDir(id), 'sock', `${sid}.sock`);
  }

  /** The box an isolated session of the agent runs in, from the same folder
   *  lists as sessionOptions. Pure apart from reading what exists on disk. */
  isolationPlan(id: string, taskId: string | undefined, configDir: string, configBinds: IsolationPlan['configBinds'], socket?: string | null): IsolationPlan {
    const agent = this.get(id);
    if (!agent) throw new Error(`Unknown agent ${id}`);
    const home = os.homedir();
    const folders = this.workingFolders(id, taskId);
    const task = taskId ? this.tasks(id).find((t) => t.id === taskId) : undefined;
    const cwd = task ? task.cwd : agent.home;
    const plugin = task && !reachesHomeSkills(task.cwd, agent.home) ? this.skillsPlugin(id) : null;
    const settingsFiles = homeSettingsFiles(agent.home);
    // Every protected file must exist to be mounted over (bwrap would
    // otherwise create an empty, invalid one in the writable home).
    for (const f of settingsFiles) {
      if (!fs.existsSync(f)) { try { fs.mkdirSync(path.dirname(f), { recursive: true }); fs.writeFileSync(f, '{}\n'); } catch { /* checked below */ } }
    }
    // A worktree's git data lives in its repository's .git, which must be
    // writable for commits: the clone (in workingFolders) or an allowed folder.
    const writable = [...new Set([cwd, ...folders])];
    const readOnly = [agent.home, ...(plugin ? [plugin] : [])];
    // node (nvm's whole version folder, so its lib/ is there too), the engine,
    // and the Claude binaries it links to (remote engines keep them in a cache).
    const runtime: string[] = [];
    const node = fs.realpathSync(process.execPath);
    runtime.push(path.basename(path.dirname(node)) === 'bin' ? path.dirname(path.dirname(node)) : path.dirname(node));
    runtime.push(ENGINE_ROOT);
    const scope = path.join(ENGINE_ROOT, 'node_modules', '@anthropic-ai');
    try {
      for (const name of fs.readdirSync(scope)) {
        const p = path.join(scope, name);
        if (fs.lstatSync(p).isSymbolicLink()) runtime.push(fs.realpathSync(p));
      }
    } catch { /* no SDK packages */ }
    const extraRo = [path.join(home, '.gitconfig'), path.join(home, '.config', 'git')];
    if (agent.allowGh) extraRo.push(path.join(home, '.config', 'gh'));
    // systemd-resolved: /etc/resolv.conf links into /run.
    try {
      const resolv = fs.realpathSync('/etc/resolv.conf');
      if (!resolv.startsWith('/etc/')) extraRo.push(path.dirname(resolv));
    } catch { /* none */ }
    return {
      hostHome: home,
      cwd,
      writable,
      readOnly,
      protect: settingsFiles.filter((f) => fs.existsSync(f)),
      configDir,
      configBinds,
      runtime,
      system: SYSTEM_RO,
      extraRo,
      sockets: socket ? [socket] : [],
      secrets: secretPaths(home, { allowGh: agent.allowGh }),
      containers: [home, STATE_DIR, AGENTS_DIR, ACCOUNTS_DIR, ISOLATION_DIR, PLUGINS_DIR],
    };
  }

  /** How to start an isolated session's adapter: bwrap around the usual
   *  command. Null when the agent isn't isolated. Throws, so the session does
   *  not start at all, when the box can't be built here: never a silent
   *  fallback to an unconfined, prompt-free session. */
  isolationLaunch(id: string, taskId: string | undefined, ctx: IsolationContext): IsolationLaunch | null {
    const agent = this.get(id);
    if (!agent?.isolated) return null;
    if (process.platform !== 'linux') {
      throw new Error(`Isolated mode needs a Linux host with bubblewrap (bwrap); this host runs ${process.platform}. The session was not started. Turn isolated mode off in the agent's settings to use it here.`);
    }
    checkBwrap();
    const { configDir, binds } = prepareConfigDir({ realConfigDir: ctx.realConfigDir, realClaudeJson: ctx.realClaudeJson, isolationDir: this.isolationDir(id) });
    const plan = this.isolationPlan(id, taskId, configDir, binds, ctx.socket);
    const argv = ['bwrap', ...bwrapArgs(plan), '--', ...ctx.argv];
    process.stderr.write(`${new Date().toISOString()} [isolation] ${agent.name} (${id}${taskId ? ` task ${taskId}` : ''}): ${describeCommand(argv)}\n`);
    return {
      argv,
      // IS_SANDBOX: the adapter and Claude Code allow bypassPermissions for
      // root only inside a sandbox, which this is.
      env: { CLAUDE_CONFIG_DIR: configDir, IS_SANDBOX: '1' },
      unsetEnv: ['SSH_AUTH_SOCK', 'SSH_AGENT_PID', 'GPG_AGENT_INFO', 'DBUS_SESSION_BUS_ADDRESS', 'AGENT_STUDIO_SOCKET'],
      permissionMode: 'bypassPermissions',
    };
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
Your home is a git repository that Agent Studio commits after each turn, so don't commit there yourself.

${folderRules(agent)}

${shellRules(agent)}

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
You and your tasks can't read or write anything else: file tools refuse other paths, and shell commands run in a sandbox that blocks the user's personal folders. Don't search the disk for projects. Repositories given as git URLs are fine: start_task clones them into your home. If you need another folder, ask the user to add it in your agent settings (right-click you in Agent Studio's Team list, then "Agent settings…").
${agent.allowGh
    ? 'The GitHub CLI (gh) is available to you and your tasks, logged in as the user; still follow your role on what needs their approval (pushing, opening or merging pull requests, commenting).'
    : "The GitHub CLI (gh) is not enabled for you. If you need it, ask the user to turn on \"Allow GitHub CLI\" in your agent settings."}`;
}

/** How to shape shell commands so Claude Code (2.1.322) approves them without
 *  asking. Its sandbox auto-approval is skipped for a call with an argument
 *  holding `=` (other than `-flag=value`); the regular checks then ask for a
 *  file read by relative path after a `cd`, except in the one-line
 *  `cd <dir> && …` form, because of its built-in read denies for keys and
 *  sign-in files. Neither ask can be lifted by an allow rule. */
function shellRules(agent: AgentInfo): string {
  if (agent.isolated) {
    return `## Shell commands
You run in an isolated box: commands and edits run without approval prompts. Only your home, your working folders and the allowed folders exist in it; your home is read-only outside your working folder, and the rest of the user's home (keys, other projects) isn't there at all. Changes outside your folders (for example in ~ or /tmp) are thrown away when the session ends.`;
  }
  return `## Shell commands
Shell commands run in a sandbox and are approved automatically, but some shapes make Claude Code ask the user first, and you wait until they answer:
- Read, search and list files with the Read, Grep and Glob tools, not cat, grep, sed or find in the shell.
- In the shell, use absolute paths or paths relative to your working directory, without \`cd\`. If you need \`cd\`, use it once, at the start of a single line, followed only by \`&&\` or \`|\`: \`cd <dir> && cmd | head\`. A \`cd\` on its own line or followed by \`;\` can make every later relative path need approval.
- An argument containing \`=\` that isn't a \`--flag=value\` (for example a grep pattern like \`name\\s*=\`) turns the automatic approval off for the whole command. Search for such patterns with the Grep tool.
- Prefer one command per call over multi-line scripts.`;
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
Don't push, open pull requests, merge or deploy unless the role or your instructions say to.
End every turn with a short report for ${agent.name}: what you did, what is left, and anything that needs a decision.

${shellRules(agent)}`;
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
