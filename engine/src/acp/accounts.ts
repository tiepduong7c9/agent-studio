// Claude accounts an agent can run on, besides the host user's own login.
//
// Claude Code keeps its login (and everything else) in a config folder:
// ~/.claude, or wherever CLAUDE_CONFIG_DIR points — each folder gets its own
// keychain item, so its own account. An account here is such a folder,
// ~/.agent-studio/accounts/<id>/, signed in once with Claude's own login
// (`claude auth login`, run by the app in a terminal). An agent set to it runs
// its sessions with CLAUDE_CONFIG_DIR pointing there.
//
// So agents behave the same apart from the login, a new account links in the
// user's own skills, settings, CLAUDE.md, subagents, commands and plugins from
// ~/.claude. Its transcripts are its own: they live in <folder>/projects/.

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { createRequire } from 'module';
import { nanoid } from 'nanoid';
import { STATE_DIR } from '../constants.js';
// CommonJS: reads a config folder's OAuth token (file or keychain).
import { readOAuthToken } from './claude-auth.cjs';

export const ACCOUNTS_DIR = path.join(STATE_DIR, 'accounts');
const SHARED = ['skills', 'settings.json', 'CLAUDE.md', 'agents', 'commands', 'plugins'];

export interface ClaudeAccount {
  id: string;
  name: string;
  /** Its Claude config folder (CLAUDE_CONFIG_DIR). */
  configDir: string;
  createdAt: string;
  loggedIn: boolean;
  /** The signed-in account's email, when Claude recorded it. */
  email?: string | null;
}

interface AccountFile { id: string; name: string; createdAt: string }

export class AccountStore {
  dirOf(id: string): string {
    return path.join(ACCOUNTS_DIR, id);
  }

  list(): ClaudeAccount[] {
    let ids: string[] = [];
    try { ids = fs.readdirSync(ACCOUNTS_DIR).filter((d) => !d.startsWith('.')); } catch { /* none */ }
    return ids.map((id) => this.get(id)).filter((a): a is ClaudeAccount => !!a)
      .sort((a, b) => a.createdAt.localeCompare(b.createdAt));
  }

  get(id: string): ClaudeAccount | null {
    if (!/^[\w-]+$/.test(id)) return null;
    const dir = this.dirOf(id);
    let file: AccountFile;
    try { file = JSON.parse(fs.readFileSync(path.join(dir, 'account.json'), 'utf8')); } catch { return null; }
    let email: string | null = null;
    try { email = JSON.parse(fs.readFileSync(path.join(dir, '.claude.json'), 'utf8'))?.oauthAccount?.emailAddress ?? null; } catch { /* not signed in yet */ }
    let loggedIn = false;
    try { loggedIn = !!readOAuthToken({ ...process.env, CLAUDE_CONFIG_DIR: dir }); } catch { /* no credentials */ }
    return { id, name: file.name, configDir: dir, createdAt: file.createdAt, loggedIn, email };
  }

  create(name: string): ClaudeAccount {
    const clean = name.trim();
    if (!clean) throw new Error('An account needs a name.');
    const slug = clean.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '').slice(0, 24) || 'account';
    const id = `${slug}-${nanoid(4).toLowerCase().replace(/[^a-z0-9]/g, 'x')}`;
    const dir = this.dirOf(id);
    fs.mkdirSync(dir, { recursive: true });
    const file: AccountFile = { id, name: clean, createdAt: new Date().toISOString() };
    fs.writeFileSync(path.join(dir, 'account.json'), JSON.stringify(file, null, 2) + '\n');
    const own = path.join(os.homedir(), '.claude');
    for (const item of SHARED) {
      const src = path.join(own, item);
      if (fs.existsSync(src)) {
        try { fs.symlinkSync(src, path.join(dir, item)); } catch { /* best effort */ }
      }
    }
    return this.get(id)!;
  }

  /** Moves it to accounts/.trash (its login stays in the keychain until then reused). */
  remove(id: string): boolean {
    if (!this.get(id)) return false;
    const trash = path.join(ACCOUNTS_DIR, '.trash');
    fs.mkdirSync(trash, { recursive: true });
    fs.renameSync(this.dirOf(id), path.join(trash, `${id}-${Date.now()}`));
    return true;
  }

  /** A shell command that signs the account in with Claude's own login. */
  loginCommand(id: string): string {
    const acct = this.get(id);
    if (!acct) throw new Error(`Unknown account ${id}`);
    const q = (s: string) => `'${s.replace(/'/g, `'\\''`)}'`;
    return `CLAUDE_CONFIG_DIR=${q(acct.configDir)} ${q(claudeBinary())} auth login --claudeai`;
  }
}

/** The Claude Code binary bundled with this engine, else `claude` on PATH. */
function claudeBinary(): string {
  try {
    const req = createRequire(import.meta.url);
    const pkg = req.resolve(`@anthropic-ai/claude-agent-sdk-${process.platform}-${process.arch}/package.json`);
    const bin = path.join(path.dirname(pkg), process.platform === 'win32' ? 'claude.exe' : 'claude');
    if (fs.existsSync(bin)) return bin;
  } catch { /* not bundled for this platform */ }
  return 'claude';
}

/** The Claude config folder a session uses (CLAUDE_CONFIG_DIR, else ~/.claude). */
export function configDirOf(env: NodeJS.ProcessEnv): string {
  return env.CLAUDE_CONFIG_DIR || path.join(os.homedir(), '.claude');
}

/** Copies a cwd's transcripts from one config folder to another (keeping what
 *  is already there), so an agent moved to another account can still resume. */
export function copyTranscripts(cwd: string, fromDir: string, toDir: string): void {
  const enc = cwd.replace(/[^a-zA-Z0-9]/g, '-');
  const src = path.join(fromDir, 'projects', enc);
  if (!fs.existsSync(src) || path.resolve(fromDir) === path.resolve(toDir)) return;
  try {
    fs.cpSync(src, path.join(toDir, 'projects', enc), { recursive: true, force: false, errorOnExist: false });
  } catch { /* best effort */ }
}
