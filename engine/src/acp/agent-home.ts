// What restricts an agent's sessions, kept in its home where the user can see
// and edit it:
//   .claude/settings.json — Claude Code permissions: file edits limited to the
//     working directories, reads of keys and logins denied, and the agent
//     can't edit its own settings files;
//   CLAUDE.md — plain instructions: where it may work, what it must not touch,
//     and to ask the user for anything outside.
// Sessions run in Claude Code's auto mode (set by the engine after each
// session/new and session/load, see acp-session.cjs): its classifier, the deny
// rules and these instructions are the boundary, not a per-command sandbox.
//
// The front chat's cwd is the home, so Claude Code loads both files itself. A
// task's cwd is a worktree, so it doesn't load the home's project settings:
// taskPermissions() turns the home's permissions into flag settings for it.

import * as fs from 'fs';
import * as path from 'path';

type Obj = Record<string, unknown>;

/** The home's settings files, lowest precedence first. */
export function homeSettingsFiles(home: string): string[] {
  return [path.join(home, '.claude', 'settings.json'), path.join(home, '.claude', 'settings.local.json')];
}

/** Rules that keep the agent from changing its own settings (relative to the
 *  home: a `/path` rule in project settings anchors at the session's primary
 *  working directory, which for the front chat is the home). */
const SELF_DENY = ['Edit(/.claude/settings.json)', 'Edit(/.claude/settings.local.json)'];

/** Read denies for the host's keys and logins, after Claude Code's own list of
 *  sensitive locations. They stop the file tools and the shell commands
 *  Claude Code recognizes as reading a path (cat, head, …); not a script that
 *  opens files itself. Claude Code reads its own login internally, so denying
 *  the login files to tools doesn't sign it out. Agent logins live under
 *  ~/.agent-studio/accounts (CLAUDE_CONFIG_DIR per account). ~/.config/gh is
 *  not here: it depends on the agent's allowGh (see GH_DENY). */
export function credentialDeny(platform: NodeJS.Platform = process.platform): string[] {
  const folders = ['.ssh', '.aws', '.azure', '.gnupg', '.kube', '.config/gcloud', '.config/glab-cli',
    '.agent-studio/accounts', ...(platform === 'darwin' ? ['Library/Keychains'] : [])];
  const files = ['.docker/config.json', '.netrc', '.npmrc', '.pypirc', '.git-credentials', '.pgpass',
    '.my.cnf', '.cargo/credentials', '.cargo/credentials.toml', '.gem/credentials', '.m2/settings.xml',
    '.claude/.credentials.json', '.claude.json'];
  return [...folders.map((f) => `Read(~/${f}/**)`), ...files.map((f) => `Read(~/${f})`)];
}

/** The gh login: denied to an agent not allowed to use gh, added by the
 *  engine at session start (the setting can change), never written to the home. */
export const GH_DENY = 'Read(~/.config/gh/**)';

/** The deny rules every home's settings must have. */
export function requiredDeny(platform: NodeJS.Platform = process.platform): string[] {
  return [...SELF_DENY, ...credentialDeny(platform)];
}

/** Keys every home's permissions must have; added when absent, never
 *  overwritten. `defaultMode` is not among them: Claude Code ignores `auto`
 *  from project settings, so the engine sets the mode itself.
 *  Not `blockReadsOutsideWorkingDirectories` either: with it on, any shell
 *  command Claude Code's parser can't trace (a subshell, `$( )`, more than
 *  one `cd`, a script heredoc) prompts in every mode, auto included. The
 *  write block limits only Write/Edit/NotebookEdit and never prompts. */
const REQUIRED: Obj = {
  blockWritesOutsideWorkingDirectories: true,
};

/** The version of what ensureHomeSettings has done to a home, kept in
 *  .claude/agent-studio.json (not in settings.json, whose schema Claude Code
 *  checks). 2: the read block that test builds wrote was taken out again. */
export const SETTINGS_VERSION = 2;

export function settingsMarkerFile(home: string): string {
  return path.join(home, '.claude', 'agent-studio.json');
}

function settingsVersion(home: string): number {
  try {
    const v = JSON.parse(fs.readFileSync(settingsMarkerFile(home), 'utf8'))?.settingsVersion;
    return typeof v === 'number' ? v : 0;
  } catch { return 0; }
}

function writeSettingsVersion(home: string): void {
  if (settingsVersion(home) >= SETTINGS_VERSION) return;
  fs.writeFileSync(settingsMarkerFile(home), JSON.stringify({ settingsVersion: SETTINGS_VERSION }, null, 2) + '\n');
}

/** The settings.json a new home starts with. The front chat may use its task
 *  tools and keep its memory and state without asking; changing ROLE.md or
 *  CLAUDE.md always needs the user's approval. */
export function initialHomeSettings(): Obj {
  return {
    permissions: {
      ...REQUIRED,
      allow: ['mcp__agent__*', 'Edit(/MEMORY.md)', 'Edit(/state/**)'],
      ask: ['Edit(/ROLE.md)', 'Edit(/CLAUDE.md)'],
      deny: requiredDeny(),
    },
  };
}

function isObj(v: unknown): v is Obj {
  return !!v && typeof v === 'object' && !Array.isArray(v);
}

function strings(v: unknown): string[] {
  return Array.isArray(v) ? v.filter((s): s is string => typeof s === 'string' && s.length > 0) : [];
}

const log = (m: string) => console.warn(m);

/** Creates <home>/.claude/settings.json, or adds what an existing one lacks:
 *  the REQUIRED keys when absent, and the self-edit and credential deny rules
 *  (requiredDeny) when missing from `deny`. The user's values are never
 *  changed or removed, with one exception, done once per home (see
 *  SETTINGS_VERSION): `blockReadsOutsideWorkingDirectories: true`, which test
 *  builds added, is taken out; a user who sets it again keeps it. An
 *  unreadable or invalid file is left alone (and logged), and the one-time
 *  step waits for a readable one. Returns true if it wrote settings.json. */
export function ensureHomeSettings(home: string, warn: (msg: string) => void = log): boolean {
  const file = homeSettingsFiles(home)[0];
  let text: string;
  try { text = fs.readFileSync(file, 'utf8'); } catch (e) {
    if ((e as NodeJS.ErrnoException).code !== 'ENOENT') { warn(`[agents] can't read ${file}: ${(e as Error).message}`); return false; }
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, JSON.stringify(initialHomeSettings(), null, 2) + '\n');
    writeSettingsVersion(home);
    return true;
  }
  let parsed: unknown;
  try { parsed = JSON.parse(text); } catch (e) {
    warn(`[agents] not updating ${file}: invalid JSON (${(e as Error).message})`);
    return false;
  }
  if (!isObj(parsed)) { warn(`[agents] not updating ${file}: not a JSON object`); return false; }
  if (parsed.permissions === undefined) parsed.permissions = {};
  const perms = parsed.permissions;
  if (!isObj(perms)) { warn(`[agents] not updating ${file}: "permissions" is not an object`); return false; }
  let changed = text.trim() === '';
  if (settingsVersion(home) < 2 && perms.blockReadsOutsideWorkingDirectories === true) {
    delete perms.blockReadsOutsideWorkingDirectories;
    changed = true;
  }
  for (const [k, v] of Object.entries(REQUIRED)) {
    if (!(k in perms)) { perms[k] = v; changed = true; }
  }
  if (perms.deny === undefined) perms.deny = [];
  if (Array.isArray(perms.deny)) {
    for (const rule of requiredDeny()) {
      if (!perms.deny.includes(rule)) { perms.deny.push(rule); changed = true; }
    }
  } else {
    warn(`[agents] ${file}: "permissions.deny" is not a list; not adding the required deny rules`);
  }
  if (changed) fs.writeFileSync(file, JSON.stringify(parsed, null, 2) + '\n');
  writeSettingsVersion(home);
  return changed;
}

/** The home's CLAUDE.md, written when missing (never overwritten: the user
 *  may edit it). It is committed with the rest of the home. */
export function homeInstructions(): string {
  return `# Where I may work

These rules come from the user and apply to me and to every task I start. Only the user changes this file.

- I work only in my home folder (this folder), my task worktrees, and the folders the user allowed in my agent settings.
- I never read, list or change files anywhere else. In particular not keys and credentials (~/.ssh, ~/.aws, ~/.gnupg, ~/.netrc, Claude logins in ~/.agent-studio/accounts, other tools' logins), not the user's other projects or personal folders (Desktop, Documents, Downloads, …), and not other agents' homes in ~/.agent-studio/agents.
- I don't search the disk for files or projects.
- I don't change my own settings files (.claude/settings.json, .claude/settings.local.json).
- When I need something outside these folders, I ask the user instead of finding another way to it.
`;
}

const PATH_TOOLS = /^(Read|Edit|Write|NotebookEdit)\(([\s\S]*)\)$/;

/** A file-tool rule from the home's project settings, made absolute so it
 *  means the same in a session whose cwd is elsewhere (a task's worktree):
 *  `/p` and `./p` (and `dir/p`) are relative to the home; `//p`, `~/p` and
 *  slash-free patterns such as `*.env` (which match at any depth) are kept. */
export function absoluteRule(rule: string, home: string): string {
  const m = PATH_TOOLS.exec(rule);
  if (!m) return rule;
  const spec = m[2];
  if (spec.startsWith('//') || spec.startsWith('~')) return rule;
  let rel: string | null = null;
  if (spec.startsWith('./')) rel = spec.slice(2);
  else if (spec.startsWith('/')) rel = spec.slice(1);
  else if (spec.includes('/')) rel = spec;
  if (rel === null) return rule;
  return `${m[1]}(/${path.join(home, rel)})`;
}

/** The home's `permissions` (settings.json, then settings.local.json on top)
 *  as flag settings for a task session: single values from the later file win,
 *  rule lists are combined, path rules made absolute (see absoluteRule), and
 *  the self-edit and credential deny rules always included. `defaultMode` and
 *  `additionalDirectories` are left out: the engine sets the mode and the
 *  working folders itself. */
export function taskPermissions(home: string, warn: (msg: string) => void = log): Obj {
  const out: Obj = {};
  for (const file of homeSettingsFiles(home)) {
    let text: string;
    try { text = fs.readFileSync(file, 'utf8'); } catch (e) {
      if ((e as NodeJS.ErrnoException).code !== 'ENOENT') warn(`[agents] can't read ${file}: ${(e as Error).message}`);
      continue;
    }
    let parsed: unknown;
    try { parsed = JSON.parse(text); } catch (e) {
      warn(`[agents] ignoring ${file} for tasks: invalid JSON (${(e as Error).message})`);
      continue;
    }
    const perms = isObj(parsed) ? parsed.permissions : undefined;
    if (!isObj(perms)) continue;
    for (const [k, v] of Object.entries(perms)) {
      if (k === 'defaultMode' || k === 'additionalDirectories') continue;
      if (k === 'allow' || k === 'ask' || k === 'deny') {
        out[k] = [...new Set([...strings(out[k]), ...strings(v).map((r) => absoluteRule(r, home))])];
      } else {
        out[k] = v;
      }
    }
  }
  for (const [k, v] of Object.entries(REQUIRED)) if (!(k in out)) out[k] = v;
  out.deny = [...new Set([...strings(out.deny), ...requiredDeny().map((r) => absoluteRule(r, home))])];
  return out;
}
