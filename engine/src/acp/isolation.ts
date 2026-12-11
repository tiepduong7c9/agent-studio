// Isolated agents (opt-in, Linux): the agent's whole Claude Code process tree —
// the ACP adapter, the Claude Code CLI it starts, every Bash command and MCP
// server — runs inside one bubblewrap (bwrap) box that shows only what the
// agent may use. Inside it Claude Code's own per-command sandbox is off and the
// session runs in bypassPermissions mode, so it works without approval prompts:
// the box is the boundary. See docs/isolated-agents.md.
//
// This file has no engine imports, so scripts/check-isolation.mjs can load it
// with plain `node`:
//   - bwrapArgs(): the pure argument builder (unit-tested);
//   - guardExposure(): refuses a plan that would expose a secret or a folder
//     that holds other agents / the whole home;
//   - prepareConfigDir(): the host-side setup of the agent's private Claude
//     config folder (what the box sees as CLAUDE_CONFIG_DIR);
//   - checkBwrap(): a quick "can bwrap build a box here" probe.

import { execFileSync } from 'child_process';
import * as fs from 'fs';
import * as path from 'path';

/** What one isolated session's box contains. Every path is absolute and on the
 *  host; each is mounted at the same path inside the box. */
export interface IsolationPlan {
  /** The host user's $HOME: an empty, throwaway tmpfs in the box. */
  hostHome: string;
  /** The session's working directory (also in `writable`). */
  cwd: string;
  /** Read-write: the session cwd, task worktree, clones, allowed folders. */
  writable: string[];
  /** Read-only: the agent home (for tasks), its skills plugin. */
  readOnly: string[];
  /** Read-only on top of a writable folder: files the agent must not change
   *  (its home's .claude/settings*.json). Must exist on the host. */
  protect: string[];
  /** The agent's private Claude config folder (CLAUDE_CONFIG_DIR in the box), read-write. */
  configDir: string;
  /** Entries mounted into configDir: the user's shared settings (read-only)
   *  and the login file (read-write, so token refreshes reach the real file). */
  configBinds: ConfigBind[];
  /** Read-only: node, the engine (adapter, Claude binary). */
  runtime: string[];
  /** Read-only system folders, mounted only if they exist. */
  system: string[];
  /** Read-only extras, mounted only if they exist: git config, gh config, the
   *  target folder of /etc/resolv.conf. */
  extraRo: string[];
  /** Read-write unix sockets (the agent's narrow task-tools socket). */
  sockets: string[];
  /** Never exposed, nor anything inside or around them (~/.ssh, ~/.aws, …). */
  secrets: string[];
  /** Never exposed whole, nor any folder around them (the home, the agents
   *  folder, Agent Studio's state, the Claude accounts): only things inside. */
  containers: string[];
}

export interface ConfigBind {
  src: string;
  /** Inside configDir. */
  dest: string;
  rw: boolean;
}

/** Read-only system folders a Claude Code session needs. */
export const SYSTEM_RO = ['/usr', '/bin', '/sbin', '/lib', '/lib32', '/lib64', '/libx32', '/etc', '/opt', '/nix/store', '/snap'];

/** Credential folders and files under the host home that no box ever shows.
 *  ~/.config/gh is one unless the agent may use gh. */
export function secretPaths(hostHome: string, opts: { allowGh: boolean }): string[] {
  const rel = ['.ssh', '.aws', '.gnupg', '.kube', '.docker', '.azure', '.netrc', '.git-credentials', '.password-store',
    '.config/gcloud', '.config/op', '.npmrc', '.pypirc', '.local/share/keyrings', '.mozilla', '.config/google-chrome',
    '.config/chromium', '.vault-token', '.terraform.d'];
  if (!opts.allowGh) rel.push('.config/gh');
  return rel.map((r) => path.join(hostHome, r));
}

function within(p: string, dir: string): boolean {
  const rel = path.relative(dir, p);
  return rel === '' || (!!rel && !rel.startsWith('..') && !path.isAbsolute(rel));
}

function depth(p: string): number {
  return p.split('/').filter(Boolean).length;
}

/** Throws if the plan would show a secret (or a folder around or inside one),
 *  the root, or a container folder (or a folder around it). */
export function guardExposure(plan: IsolationPlan): void {
  const exposed: string[] = [
    plan.cwd, ...plan.writable, ...plan.readOnly, ...plan.protect, plan.configDir,
    ...plan.configBinds.map((b) => b.src), ...plan.runtime, ...plan.extraRo, ...plan.sockets,
  ];
  for (const raw of exposed) {
    if (!path.isAbsolute(raw)) throw new Error(`Isolation: refusing a relative path (${raw}).`);
    const p = path.resolve(raw);
    if (p === '/') throw new Error('Isolation: refusing to expose the whole file system (/).');
    for (const s of plan.secrets) {
      if (within(p, s) || within(s, p)) throw new Error(`Isolation: refusing to expose ${p}: it is or holds credentials (${s}).`);
    }
    for (const c of plan.containers) {
      if (within(c, p)) throw new Error(`Isolation: refusing to expose ${p}: it holds ${c}, which is never shown whole.`);
    }
  }
}

type Mount = { src: string; dest: string; mode: 'ro' | 'rw' | 'ro-try' };

/** bwrap's arguments for the plan, without the `--` and the command. Throws
 *  (see guardExposure) rather than build a box that shows too much.
 *
 *  Order matters: bwrap applies mounts in sequence and a later one covers an
 *  earlier one. So: namespaces; system folders; /proc, /dev and the tmpfs
 *  folders (/tmp, the host home); then every bind sorted parent-first, so a
 *  writable worktree lands inside the read-only agent home and a protected
 *  settings file lands read-only inside a writable folder. */
export function bwrapArgs(plan: IsolationPlan): string[] {
  guardExposure(plan);
  const args = [
    '--die-with-parent',
    // No TIOCSTI into the engine's terminal; own process, IPC and host-name
    // namespaces. The network is the host's, as today (all domains).
    '--new-session', '--unshare-pid', '--unshare-ipc', '--unshare-uts', '--unshare-cgroup-try',
  ];
  const system = [...new Set(plan.system.map((p) => path.resolve(p)))];
  for (const s of system) args.push('--ro-bind-try', s, s);
  args.push('--proc', '/proc', '--dev', '/dev', '--tmpfs', '/tmp', '--tmpfs', '/var/tmp', '--tmpfs', path.resolve(plan.hostHome));

  // Later categories win for the same path: writable over read-only (the
  // front chat's cwd is its home), protect over writable.
  const byDest = new Map<string, Mount>();
  const put = (src: string, dest: string, mode: Mount['mode']) => {
    const d = path.resolve(dest);
    byDest.delete(d);
    byDest.set(d, { src: path.resolve(src), dest: d, mode });
  };
  const inSystem = (p: string) => system.some((s) => within(path.resolve(p), s));
  for (const p of plan.runtime) if (!inSystem(p)) put(p, p, 'ro');
  for (const p of plan.extraRo) if (!inSystem(p)) put(p, p, 'ro-try');
  for (const p of plan.readOnly) put(p, p, 'ro');
  put(plan.configDir, plan.configDir, 'rw');
  for (const p of plan.writable) put(p, p, 'rw');
  put(plan.cwd, plan.cwd, 'rw');
  for (const b of plan.configBinds) {
    if (!within(path.resolve(b.dest), path.resolve(plan.configDir))) throw new Error(`Isolation: config entry ${b.dest} is outside ${plan.configDir}.`);
    put(b.src, b.dest, b.rw ? 'rw' : 'ro');
  }
  for (const p of plan.sockets) put(p, p, 'rw');
  for (const p of plan.protect) put(p, p, 'ro');

  const mounts = [...byDest.values()];
  // Stable: same-depth mounts keep the category order above.
  mounts.sort((a, b) => depth(a.dest) - depth(b.dest));
  for (const m of mounts) {
    const flag = m.mode === 'rw' ? '--bind' : m.mode === 'ro' ? '--ro-bind' : '--ro-bind-try';
    args.push(flag, m.src, m.dest);
  }
  args.push('--chdir', path.resolve(plan.cwd));
  return args;
}

/** The command line as one loggable string (paths only; no environment). */
export function describeCommand(argv: string[]): string {
  return argv.map((a) => (/^[\w@%+=:,./-]+$/.test(a) ? a : `'${a.replace(/'/g, `'\\''`)}'`)).join(' ');
}

// ── host-side setup ───────────────────────────────────────────────────────────

/** The user's Claude config entries an isolated session shares, read-only:
 *  `dir` entries are folders. Missing ones are covered by an empty stand-in,
 *  so the agent can't create them in its private folder either. */
export const SHARED_CONFIG: { name: string; dir: boolean }[] = [
  { name: 'settings.json', dir: false },
  { name: 'CLAUDE.md', dir: false },
  { name: 'skills', dir: true },
  { name: 'agents', dir: true },
  { name: 'commands', dir: true },
  { name: 'plugins', dir: true },
  { name: 'output-styles', dir: true },
  { name: 'rules', dir: true },
  { name: 'hooks', dir: true },
];

/** Keys of the user's .claude.json the private copy takes (the login's
 *  account and onboarding state). Not projects, MCP servers or their env. */
export const CLAUDE_JSON_KEYS = ['oauthAccount', 'userID', 'hasCompletedOnboarding', 'lastOnboardingVersion',
  'firstStartTime', 'claudeCodeFirstTokenDate', 'hasAvailableSubscription', 'hasAcknowledgedCostThreshold'];

export interface PrepareConfigOptions {
  /** The config folder the agent's account uses (~/.claude or an account folder). */
  realConfigDir: string;
  /** Its .claude.json (~/.claude.json for ~/.claude, else <dir>/.claude.json). */
  realClaudeJson: string;
  /** The agent's isolation folder; its `claude` subfolder becomes the private config folder. */
  isolationDir: string;
}

/** Sets up the agent's private config folder on the host and returns it with
 *  the binds that fill it in the box. Idempotent; safe while another of the
 *  agent's sessions runs. */
export function prepareConfigDir(opts: PrepareConfigOptions): { configDir: string; binds: ConfigBind[] } {
  const configDir = path.join(opts.isolationDir, 'claude');
  const empty = path.join(opts.isolationDir, 'empty');
  fs.mkdirSync(configDir, { recursive: true });
  fs.mkdirSync(path.join(empty, 'dir'), { recursive: true });
  const emptyJson = path.join(empty, 'settings.json');
  const emptyFile = path.join(empty, 'file');
  if (!fs.existsSync(emptyJson)) fs.writeFileSync(emptyJson, '{}\n');
  if (!fs.existsSync(emptyFile)) fs.writeFileSync(emptyFile, '');

  const binds: ConfigBind[] = [];
  // Mount points must match the kind of what is mounted on them.
  const ensurePoint = (dest: string, dir: boolean) => {
    let st: fs.Stats | null = null;
    try { st = fs.lstatSync(dest); } catch { /* missing */ }
    if (st && (dir ? st.isDirectory() : st.isFile())) return;
    if (st) fs.rmSync(dest, { recursive: true, force: true });
    if (dir) fs.mkdirSync(dest, { recursive: true });
    else fs.writeFileSync(dest, '');
  };
  for (const { name, dir } of SHARED_CONFIG) {
    const real = path.join(opts.realConfigDir, name);
    let src: string;
    try {
      const st = fs.statSync(real); // follows the account folder's links into ~/.claude
      src = st.isDirectory() === dir ? fs.realpathSync(real) : '';
    } catch { src = ''; }
    if (!src) src = dir ? path.join(empty, 'dir') : name.endsWith('.json') ? emptyJson : emptyFile;
    const dest = path.join(configDir, name);
    ensurePoint(dest, dir);
    binds.push({ src, dest, rw: false });
  }
  // The login: read-write, so a token refresh updates the real file (Claude
  // Code's atomic rename fails on a mount point and falls back to writing in place).
  const creds = path.join(opts.realConfigDir, '.credentials.json');
  if (fs.existsSync(creds)) {
    const dest = path.join(configDir, '.credentials.json');
    ensurePoint(dest, false);
    binds.push({ src: fs.realpathSync(creds), dest, rw: true });
  }
  syncClaudeJson(opts.realClaudeJson, path.join(configDir, '.claude.json'));
  return { configDir, binds };
}

/** Copies the login-related keys of the real .claude.json into the private
 *  one, keeping whatever else the private one has. */
export function syncClaudeJson(real: string, priv: string): void {
  let src: Record<string, unknown> = {};
  try { src = JSON.parse(fs.readFileSync(real, 'utf8')); } catch { return; }
  let dst: Record<string, unknown> = {};
  try { dst = JSON.parse(fs.readFileSync(priv, 'utf8')); } catch { /* new */ }
  if (!dst || typeof dst !== 'object' || Array.isArray(dst)) dst = {};
  let changed = !fs.existsSync(priv);
  for (const k of CLAUDE_JSON_KEYS) {
    if (!(k in src)) continue;
    if (JSON.stringify(dst[k]) !== JSON.stringify(src[k])) { dst[k] = src[k]; changed = true; }
  }
  if (changed) fs.writeFileSync(priv, JSON.stringify(dst, null, 2) + '\n', { mode: 0o600 });
}

let bwrapOkAt = 0;

/** Throws with bwrap's own message if it can't build a box like ours here
 *  (missing, or user namespaces blocked). A pass is remembered for 10 minutes. */
export function checkBwrap(): void {
  if (Date.now() - bwrapOkAt < 10 * 60_000) return;
  try {
    execFileSync('bwrap', ['--die-with-parent', '--unshare-pid', '--ro-bind', '/', '/', '--proc', '/proc', '--dev', '/dev', '--tmpfs', '/tmp', 'true'],
      { stdio: ['ignore', 'ignore', 'pipe'], timeout: 10_000 });
  } catch (e) {
    const err = e as NodeJS.ErrnoException & { stderr?: Buffer };
    const why = err.code === 'ENOENT' ? 'bwrap is not installed' : (String(err.stderr || '').trim().split('\n')[0] || err.message);
    throw new Error(`Isolated mode can't start: ${why}. The session was not started. Fix bwrap on this host (see "How to fix" in Agent Studio) or turn isolated mode off in the agent's settings.`);
  }
  bwrapOkAt = Date.now();
}
