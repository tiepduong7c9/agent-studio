// The pure rules of an agent archive (.agent-studio-agent, see
// agent-transfer.ts): what is left out of it, which paths an archive may
// contain, how its manifest is checked, and how an imported agent is named.
// No I/O here, so the unit tests load it directly (plain erasable TypeScript).

export const ARCHIVE_FORMAT = 'agent-studio-agent';
/** Bumped when an older engine could not import the archive correctly. */
export const ARCHIVE_VERSION = 1;
export const ARCHIVE_EXTENSION = '.agent-studio-agent';
/** Inside the archive: the manifest, and the home's files under home/. */
export const MANIFEST_PATH = 'manifest.json';
export const HOME_PREFIX = 'home/';
/** Uncompressed size and entry count an import accepts (guards against
 *  archive bombs); an export bigger than this is refused too. */
export const MAX_ARCHIVE_BYTES = 512 * 1024 * 1024;
export const MAX_ARCHIVE_ENTRIES = 200_000;

export interface ArchiveAgent {
  /** Its id on the source host (a new one is made on import). */
  id: string;
  name: string;
  role: string;
  createdAt: string;
  allowedFolders: string[];
  allowGh: boolean;
  /** Its Claude account on the source host, by id and name (accounts are
   *  per host: the importer picks one of the target's). */
  accountId: string | null;
  accountName: string | null;
  /** Whether ROLE.md was written (the setup interview finished). */
  setupDone: boolean;
}

export interface ArchiveManifest {
  format: typeof ARCHIVE_FORMAT;
  version: number;
  exportedAt: string;
  /** The source engine's ENGINE_ID. */
  engineVersion: string;
  /** The source host: its hostname, and the app's label for it when given
   *  ("user@host", or "this computer"). */
  source: { hostname: string; label: string | null; home: string };
  /** Whether home/.git (the home's history) is included. */
  includesHistory: boolean;
  agent: ArchiveAgent;
  /** The source home's own `ask` and `deny` permission rules. Only these are
   *  carried over: they can only tighten. The rest of the settings files is
   *  made fresh on the target, as for a new agent. */
  permissions: { ask: string[]; deny: string[] };
  /** Opaque app data (the agent's character: name, role, face), kept as given. */
  app: Record<string, unknown> | null;
}

/** Names left out anywhere in the home: dependencies and caches. */
const SKIP_ANYWHERE = new Set(['node_modules', '.cache', '__pycache__', '.venv', '.DS_Store', '.pytest_cache', '.mypy_cache']);

/** Credentials, by file name (not inside .git, whose names are hashes). */
const CREDENTIAL_NAMES = new Set(['.netrc', '.npmrc', '.pypirc', '.git-credentials', '.credentials.json', '.pgpass',
  'id_rsa', 'id_dsa', 'id_ecdsa', 'id_ed25519', 'credentials.json']);
const CREDENTIAL_PATTERNS = [/^\.env(\..+)?$/, /\.(pem|key|p12|pfx|keystore|jks)$/i];
const NOT_CREDENTIALS = new Set(['.env.example', '.env.sample', '.env.template']);

/** Paths of the home (relative, '/'-separated) never carried over, with why. */
const SKIP_EXACT: Record<string, string> = {
  repos: 'clones (cloned again on the first task)',
  work: 'task worktrees',
  'agent.json': 'agent metadata (in the manifest)',
  'tasks.json': 'task list (tasks stay on the source host)',
  '.claude/settings.json': 'permissions (made fresh on the target)',
  '.claude/settings.local.json': 'permissions (made fresh on the target)',
  '.claude/agent-studio.json': 'settings marker (made fresh on the target)',
  // Inside the history: hooks and config could run code on the target's next
  // commit (core.hooksPath, fsmonitor, …); `git init` writes fresh ones.
  '.git/hooks': 'git hooks',
  '.git/config': 'git config (made fresh)',
  '.git/worktrees': 'git worktree entries',
  '.git/index.lock': 'git lock',
  '.git/gc.pid': 'git lock',
};

/** Why `rel` (a path in the home) is left out of an archive, or null to keep it.
 *  `.git` is left out without `includeHistory`. Used on export, and again on
 *  import so a hand-made archive can't bring these in either. */
export function skipReason(rel: string, includeHistory: boolean): string | null {
  const parts = rel.split('/').filter(Boolean);
  if (!parts.length) return null;
  if (SKIP_EXACT[rel]) return SKIP_EXACT[rel];
  for (let i = 1; i < parts.length; i++) {
    const prefix = parts.slice(0, i).join('/');
    if (SKIP_EXACT[prefix]) return SKIP_EXACT[prefix];
  }
  if (parts[0] === '.git') {
    if (!includeHistory) return 'history (export without history)';
    if (parts.length === 2 && parts[1].endsWith('.lock')) return 'git lock';
    return null;
  }
  for (const p of parts) if (SKIP_ANYWHERE.has(p)) return 'dependencies or cache';
  const base = parts[parts.length - 1];
  if (!NOT_CREDENTIALS.has(base) && (CREDENTIAL_NAMES.has(base) || CREDENTIAL_PATTERNS.some((re) => re.test(base)))) {
    return 'credentials';
  }
  return null;
}

/** Checks an archive entry's path and returns it without a trailing slash.
 *  Only manifest.json and paths under home/ are allowed; absolute paths,
 *  drive letters, backslashes, `.`/`..` segments and control characters are
 *  refused (throws). */
export function checkArchivePath(p: string): string {
  const bad = (why: string) => new Error(`Refusing this archive: the entry "${p.slice(0, 200)}" ${why}.`);
  if (typeof p !== 'string' || !p) throw bad('has no name');
  if (/[\x00-\x1f]/.test(p)) throw bad('has control characters in its name');
  if (p.includes('\\')) throw bad('has a backslash in its path');
  if (p.startsWith('/') || /^[A-Za-z]:/.test(p)) throw bad('is an absolute path');
  const trimmed = p.replace(/\/+$/, '');
  const parts = trimmed.split('/');
  if (parts.some((s) => s === '..')) throw bad('points outside the agent home (..)');
  if (parts.some((s) => s === '' || s === '.')) throw bad('has an empty or "." path segment');
  if (trimmed !== MANIFEST_PATH && trimmed !== 'home' && !trimmed.startsWith(HOME_PREFIX)) throw bad('is outside home/');
  return trimmed;
}

const isStr = (v: unknown): v is string => typeof v === 'string';
const strList = (v: unknown): string[] => (Array.isArray(v) ? v.filter((s): s is string => isStr(s) && s.length > 0 && s.length < 1000) : []);

/** Parses and checks manifest.json; throws with a readable reason. Fills in
 *  defaults for optional fields so the rest of the import can trust it. */
export function parseManifest(text: string): ArchiveManifest {
  let m: any;
  try { m = JSON.parse(text); } catch { throw new Error('Not an Agent Studio agent file: its manifest is not valid JSON.'); }
  if (!m || typeof m !== 'object' || m.format !== ARCHIVE_FORMAT) throw new Error('Not an Agent Studio agent file.');
  if (typeof m.version !== 'number' || !Number.isInteger(m.version) || m.version < 1) throw new Error('This agent file has no valid format version.');
  if (m.version > ARCHIVE_VERSION) {
    throw new Error(`This agent file was made by a newer Agent Studio (format ${m.version}; this engine reads up to ${ARCHIVE_VERSION}). Update Agent Studio on this host first.`);
  }
  const a = m.agent;
  if (!a || typeof a !== 'object' || !isStr(a.name) || !a.name.trim()) throw new Error('This agent file has no agent name.');
  const perms = m.permissions && typeof m.permissions === 'object' ? m.permissions : {};
  const source = m.source && typeof m.source === 'object' ? m.source : {};
  return {
    format: ARCHIVE_FORMAT,
    version: m.version,
    exportedAt: isStr(m.exportedAt) ? m.exportedAt : '',
    engineVersion: isStr(m.engineVersion) ? m.engineVersion : '',
    source: { hostname: isStr(source.hostname) ? source.hostname : '', label: isStr(source.label) ? source.label : null, home: isStr(source.home) ? source.home : '' },
    includesHistory: m.includesHistory === true,
    agent: {
      id: isStr(a.id) ? a.id : '',
      name: a.name.trim().slice(0, 200),
      role: isStr(a.role) ? a.role.slice(0, 2000) : '',
      createdAt: isStr(a.createdAt) ? a.createdAt : '',
      allowedFolders: strList(a.allowedFolders),
      allowGh: a.allowGh === true,
      accountId: isStr(a.accountId) ? a.accountId : null,
      accountName: isStr(a.accountName) ? a.accountName : null,
      setupDone: a.setupDone === true,
    },
    permissions: { ask: strList(perms.ask), deny: strList(perms.deny) },
    app: m.app && typeof m.app === 'object' && !Array.isArray(m.app) ? m.app : null,
  };
}

/** `name`, or "<name> (2)", "<name> (3)", … — the first not in `taken`
 *  (compared case-insensitively, ignoring surrounding spaces). */
export function suggestName(name: string, taken: string[]): string {
  const used = new Set(taken.map((t) => t.trim().toLowerCase()));
  const clean = name.trim();
  if (!used.has(clean.toLowerCase())) return clean;
  const base = clean.replace(/\s*\(\d+\)$/, '') || clean;
  for (let n = 2; ; n++) {
    const candidate = `${base} (${n})`;
    if (!used.has(candidate.toLowerCase())) return candidate;
  }
}

/** True if `name` is already used by one of `taken` (case-insensitive). */
export function nameTaken(name: string, taken: string[]): boolean {
  const n = name.trim().toLowerCase();
  return taken.some((t) => t.trim().toLowerCase() === n);
}

/** A file name for an exported agent: "<name>.agent-studio-agent", made safe. */
export function archiveFileName(name: string): string {
  const safe = name.trim().replace(/[\\/:*?"<>|\x00-\x1f]+/g, '-').replace(/^\.+/, '').slice(0, 80).trim() || 'agent';
  return `${safe}${ARCHIVE_EXTENSION}`;
}
