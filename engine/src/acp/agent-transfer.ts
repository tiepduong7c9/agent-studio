// Moving an agent between hosts: export its home to one archive file, import
// that file as a new agent on another host's engine.
//
// The archive (.agent-studio-agent) is a gzipped tar (tar.ts, no dependency):
//   manifest.json — format version, source host, export time, engine version,
//                   the agent's metadata and the app's data for it (its face)
//   home/…        — the home, without clones (repos/), task worktrees (work/),
//                   caches, credentials, agent.json/tasks.json (metadata goes in
//                   the manifest) and its settings files (see agent-archive.ts);
//                   home/.git only with "include history".
// Session transcripts are not part of it: they live in the Claude config
// folder of the account the agent ran on, not in the home.
//
// The bytes travel through the engine protocol in chunks (base64 strings), so
// it works the same for a local and an SSH host: the engine writes the archive
// into ~/.agent-studio/transfers/<token>.tgz and the app reads it out
// (readTransfer); for an import the app writes chunks in (writeImport), then
// asks for a preview (inspectImport) and imports (importAgent).
//
// An import never overwrites: it makes a new agent id, builds the home in a
// hidden staging folder and renames it into place. Permissions are made fresh
// the way a new agent gets them (ensureHomeSettings: write block, self-edit
// and credential deny rules), plus only the source's `ask`/`deny` rules,
// which can only tighten. Archives with links, absolute paths or `..` are
// refused, as are archive bombs (size and entry limits).

import { execFile } from 'child_process';
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { Readable } from 'stream';
import { pipeline } from 'stream/promises';
import * as zlib from 'zlib';
import { nanoid } from 'nanoid';
import { ENGINE_ID, STATE_DIR } from '../constants.js';
import { ensureHomeSettings, homeInstructions, homeSettingsFiles } from './agent-home.js';
import {
  ARCHIVE_FORMAT, ARCHIVE_VERSION, HOME_PREFIX, MANIFEST_PATH, MAX_ARCHIVE_BYTES, MAX_ARCHIVE_ENTRIES,
  archiveFileName, checkArchivePath, nameTaken, parseManifest, skipReason, suggestName,
  type ArchiveManifest,
} from './agent-archive.js';
import { AGENTS_DIR, isWithin, newAgentId, normalizeFolder, type AgentFile, type AgentInfo, type AgentStore } from './agents.js';
import type { ClaudeAccount } from './accounts.js';
import { tarEntryBlocks, tarEnd, tarParse } from './tar.js';

const TRANSFER_DIR = path.join(STATE_DIR, 'transfers');
/** Transfer files older than this are removed (an app that went away mid-transfer). */
const STALE_MS = 6 * 60 * 60_000;
/** Largest chunk readTransfer returns. */
export const TRANSFER_CHUNK_MAX = 4 * 1024 * 1024;
/** How many skipped paths an export reports by name. */
const SKIPPED_LIST_MAX = 100;

export interface ExportOptions {
  /** Include the home's git history (home/.git). Default true. */
  includeHistory?: boolean;
  /** The app's label for this host ("user@host", "this computer"). */
  sourceLabel?: string | null;
  /** App data kept as given (the agent's character). At most 16 KB of JSON. */
  app?: Record<string, unknown> | null;
}

export interface ExportResult {
  token: string;
  /** Archive size in bytes. */
  size: number;
  /** A file name to save it under. */
  fileName: string;
  manifest: ArchiveManifest;
  /** Paths left out, "<path> — <why>" (at most SKIPPED_LIST_MAX). */
  skipped: string[];
}

export interface ImportPreview {
  manifest: ArchiveManifest;
  /** The agent's name, or "<name> (2)" … when taken on this host. */
  suggestedName: string;
  nameTaken: boolean;
  /** The source's allowed folders and whether each exists here as a folder. */
  folders: { path: string; exists: boolean }[];
  /** This host's account with the same name as the source's, if any. */
  accountMatch: string | null;
  files: number;
  bytes: number;
}

export interface ImportOptions {
  /** Defaults to the archive's name; must not be taken on this host. */
  name?: string;
  accountId?: string | null;
  /** Folders on this host (checked: must exist). */
  allowedFolders?: string[];
  /** Defaults to the archive's setting. */
  allowGh?: boolean;
}

interface HomeEntry { rel: string; type: 'file' | 'dir'; mode: number; size: number; mtime: number }

/** The home's files and folders to archive (links and special files are left
 *  out), and what was skipped. */
function walkHome(home: string, includeHistory: boolean): { entries: HomeEntry[]; skipped: string[]; bytes: number } {
  const entries: HomeEntry[] = [];
  const skipped: string[] = [];
  let bytes = 0;
  const note = (rel: string, why: string) => { if (skipped.length < SKIPPED_LIST_MAX) skipped.push(`${rel} — ${why}`); };
  const walk = (dir: string, relDir: string) => {
    let names: string[];
    try { names = fs.readdirSync(dir).sort(); } catch { return; }
    for (const name of names) {
      const rel = relDir ? `${relDir}/${name}` : name;
      const why = skipReason(rel, includeHistory);
      if (why) {
        // Quietly: what is never carried; by name: what a user may wonder about.
        if (!/^\.git\//.test(rel) && !why.startsWith('history')) note(rel, why);
        continue;
      }
      const fp = path.join(dir, name);
      let st: fs.Stats;
      try { st = fs.lstatSync(fp); } catch { continue; }
      if (st.isSymbolicLink()) { note(rel, 'symbolic link'); continue; }
      if (st.isDirectory()) {
        entries.push({ rel, type: 'dir', mode: st.mode & 0o777, size: 0, mtime: Math.floor(st.mtimeMs / 1000) });
        walk(fp, rel);
      } else if (st.isFile()) {
        bytes += st.size;
        entries.push({ rel, type: 'file', mode: st.mode & 0o777, size: st.size, mtime: Math.floor(st.mtimeMs / 1000) });
      } else {
        note(rel, 'not a regular file');
      }
    }
  };
  walk(home, '');
  return { entries, skipped, bytes };
}

/** The home's own `ask`/`deny` rules (both settings files). */
function homeRules(home: string): { ask: string[]; deny: string[] } {
  const ask = new Set<string>();
  const deny = new Set<string>();
  for (const file of homeSettingsFiles(home)) {
    try {
      const perms = JSON.parse(fs.readFileSync(file, 'utf8'))?.permissions;
      for (const r of Array.isArray(perms?.ask) ? perms.ask : []) if (typeof r === 'string' && r) ask.add(r);
      for (const r of Array.isArray(perms?.deny) ? perms.deny : []) if (typeof r === 'string' && r) deny.add(r);
    } catch { /* missing or invalid: nothing to carry */ }
  }
  return { ask: [...ask], deny: [...deny] };
}

function run(cwd: string, args: string[]): Promise<boolean> {
  return new Promise((resolve) => {
    execFile('git', args, { cwd, timeout: 60_000, env: { ...process.env, GIT_TERMINAL_PROMPT: '0' } }, (e) => {
      if (e) console.warn(`[agents] git ${args[0]} in ${cwd} failed: ${e.message}`);
      resolve(!e);
    });
  });
}

const commitArgs = (message: string) =>
  ['-c', 'user.name=Agent Studio', '-c', 'user.email=agent-studio@localhost', 'commit', '-q', '--allow-empty', '-m', message];

interface ArchiveFile { rel: string; type: 'file' | 'dir'; mode: number; data: Buffer }

/** Reads and checks an archive file: gzip, tar, entry paths and types, the
 *  manifest. Throws with a readable reason for anything it refuses. */
export function readArchive(file: string): { manifest: ArchiveManifest; files: ArchiveFile[]; bytes: number } {
  const gz = fs.readFileSync(file);
  let raw: Buffer;
  try {
    raw = zlib.gunzipSync(gz, { maxOutputLength: MAX_ARCHIVE_BYTES });
  } catch (e) {
    const err = e as NodeJS.ErrnoException;
    if (err.code === 'ERR_BUFFER_TOO_LARGE' || err instanceof RangeError) {
      throw new Error(`Refusing this archive: it unpacks to more than ${MAX_ARCHIVE_BYTES / 1024 / 1024} MB.`);
    }
    throw new Error('Not an Agent Studio agent file (not a gzip archive).');
  }
  const list = tarParse(raw);
  if (list.length > MAX_ARCHIVE_ENTRIES) throw new Error(`Refusing this archive: it has more than ${MAX_ARCHIVE_ENTRIES} entries.`);
  let manifestText: string | null = null;
  const files: ArchiveFile[] = [];
  const seen = new Set<string>();
  let bytes = 0;
  for (const e of list) {
    const p = checkArchivePath(e.path);
    if (e.typeflag === '2' || e.typeflag === '1') {
      throw new Error(`Refusing this archive: "${p}" is a ${e.typeflag === '2' ? 'symbolic' : 'hard'} link. Agent files never contain links.`);
    }
    if (e.typeflag !== '0' && e.typeflag !== '5') throw new Error(`Refusing this archive: "${p}" is not a plain file or folder (type ${JSON.stringify(e.typeflag)}).`);
    if (seen.has(p)) throw new Error(`Refusing this archive: "${p}" appears twice.`);
    seen.add(p);
    if (p === MANIFEST_PATH) {
      if (e.typeflag !== '0') throw new Error('Refusing this archive: its manifest is not a file.');
      manifestText = e.data.toString('utf8');
      continue;
    }
    if (p === 'home') continue;
    const rel = p.slice(HOME_PREFIX.length);
    // Never carried, even when a hand-made archive has them.
    if (skipReason(rel, true)) continue;
    bytes += e.data.length;
    files.push({ rel, type: e.typeflag === '5' ? 'dir' : 'file', mode: e.mode, data: e.data });
  }
  if (manifestText === null) throw new Error('Not an Agent Studio agent file: it has no manifest.');
  const manifest = parseManifest(manifestText);
  // Without history in the manifest, a .git in the archive is not used.
  const kept = manifest.includesHistory ? files : files.filter((f) => f.rel !== '.git' && !f.rel.startsWith('.git/'));
  return { manifest, files: kept, bytes };
}

/** Transfers in progress on this host, as files under ~/.agent-studio/transfers. */
export class AgentTransfers {
  private readonly store: AgentStore;

  constructor(store: AgentStore) {
    this.store = store;
  }

  private _file(token: string): string {
    if (typeof token !== 'string' || !/^[\w-]{8,64}$/.test(token)) throw new Error('Unknown transfer.');
    return path.join(TRANSFER_DIR, `${token}.tgz`);
  }

  private _existing(token: string): string {
    const fp = this._file(token);
    if (!fs.existsSync(fp)) throw new Error('This transfer has expired or was closed. Start again.');
    return fp;
  }

  private _newToken(): string {
    fs.mkdirSync(TRANSFER_DIR, { recursive: true });
    const now = Date.now();
    for (const f of fs.readdirSync(TRANSFER_DIR)) {
      const fp = path.join(TRANSFER_DIR, f);
      try { if (now - fs.statSync(fp).mtimeMs > STALE_MS) fs.rmSync(fp, { force: true }); } catch { /* gone */ }
    }
    return nanoid(21).replace(/[^\w-]/g, 'x');
  }

  /** Writes the agent's archive; read it with read(), then close(). */
  async exportAgent(id: string, opts: ExportOptions & { accountName?: string | null }): Promise<ExportResult> {
    const agent = this.store.get(id);
    if (!agent) throw new Error(`Unknown agent ${id}`);
    const includeHistory = opts.includeHistory !== false;
    const appJson = opts.app ? JSON.stringify(opts.app) : null;
    if (appJson && appJson.length > 16_384) throw new Error('The app data for this export is too large.');
    const { entries, skipped, bytes } = walkHome(agent.home, includeHistory);
    if (bytes > MAX_ARCHIVE_BYTES) {
      throw new Error(`${agent.name}'s home is too big to export (${Math.round(bytes / 1024 / 1024)} MB without clones and worktrees; the limit is ${MAX_ARCHIVE_BYTES / 1024 / 1024} MB).`);
    }
    const manifest: ArchiveManifest = {
      format: ARCHIVE_FORMAT,
      version: ARCHIVE_VERSION,
      exportedAt: new Date().toISOString(),
      engineVersion: ENGINE_ID,
      source: { hostname: os.hostname(), label: opts.sourceLabel ?? null, home: agent.home },
      includesHistory: includeHistory && entries.some((e) => e.rel === '.git'),
      agent: {
        id: agent.id,
        name: agent.name,
        role: agent.role,
        createdAt: agent.createdAt,
        allowedFolders: agent.allowedFolders,
        allowGh: agent.allowGh,
        accountId: agent.accountId,
        accountName: opts.accountName ?? null,
        setupDone: agent.setupDone,
      },
      permissions: homeRules(agent.home),
      app: appJson ? JSON.parse(appJson) : null,
    };
    const token = this._newToken();
    const out = this._file(token);
    const home = agent.home;
    function* blocks(): Generator<Buffer> {
      yield* tarEntryBlocks({ path: MANIFEST_PATH, type: 'file', mode: 0o644, data: Buffer.from(JSON.stringify(manifest, null, 2) + '\n') });
      yield* tarEntryBlocks({ path: 'home', type: 'dir', mode: 0o755 });
      for (const e of entries) {
        if (e.type === 'dir') {
          yield* tarEntryBlocks({ path: `${HOME_PREFIX}${e.rel}`, type: 'dir', mode: e.mode, mtime: e.mtime });
          continue;
        }
        let data: Buffer;
        try { data = fs.readFileSync(path.join(home, e.rel)); } catch { continue; /* removed meanwhile */ }
        yield* tarEntryBlocks({ path: `${HOME_PREFIX}${e.rel}`, type: 'file', mode: e.mode, mtime: e.mtime, data });
      }
      yield tarEnd();
    }
    try {
      await pipeline(Readable.from(blocks()), zlib.createGzip(), fs.createWriteStream(out, { mode: 0o600 }));
    } catch (e) {
      fs.rmSync(out, { force: true });
      throw e;
    }
    return { token, size: fs.statSync(out).size, fileName: archiveFileName(agent.name), manifest, skipped };
  }

  /** Up to `length` bytes of a transfer from `offset`, base64 ('' at the end). */
  read(token: string, offset: number, length: number): string {
    const fp = this._existing(token);
    const size = fs.statSync(fp).size;
    const start = Math.max(0, Math.floor(Number(offset) || 0));
    const n = Math.max(0, Math.min(Math.floor(Number(length) || 0), TRANSFER_CHUNK_MAX, size - start));
    if (!n) return '';
    const buf = Buffer.alloc(n);
    const fd = fs.openSync(fp, 'r');
    try { fs.readSync(fd, buf, 0, n, start); } finally { fs.closeSync(fd); }
    return buf.toString('base64');
  }

  /** Starts receiving an archive; returns its token. */
  beginImport(): string {
    const token = this._newToken();
    fs.writeFileSync(this._file(token), Buffer.alloc(0), { mode: 0o600 });
    return token;
  }

  /** Appends a base64 chunk; returns the size so far. */
  write(token: string, data: string): number {
    const fp = this._existing(token);
    const buf = Buffer.from(typeof data === 'string' ? data : '', 'base64');
    const size = fs.statSync(fp).size + buf.length;
    if (size > MAX_ARCHIVE_BYTES) throw new Error(`Refusing this archive: it is larger than ${MAX_ARCHIVE_BYTES / 1024 / 1024} MB.`);
    fs.appendFileSync(fp, buf);
    return size;
  }

  /** Checks a received archive and describes the import for this host. */
  inspect(token: string, accounts: ClaudeAccount[]): ImportPreview {
    const { manifest, files, bytes } = readArchive(this._existing(token));
    const taken = this.store.list().map((a) => a.name);
    const folders = manifest.agent.allowedFolders.map((p) => {
      let exists = false;
      try { exists = fs.statSync(normalizeFolder(p)).isDirectory(); } catch { /* missing */ }
      return { path: p, exists };
    });
    const match = manifest.agent.accountName ? accounts.find((a) => a.name === manifest.agent.accountName) : undefined;
    return {
      manifest,
      suggestedName: suggestName(manifest.agent.name, taken),
      nameTaken: nameTaken(manifest.agent.name, taken),
      folders,
      accountMatch: match?.id ?? null,
      files: files.filter((f) => f.type === 'file').length,
      bytes,
    };
  }

  /** Imports a received archive as a new agent on this host. */
  async importAgent(token: string, opts: ImportOptions): Promise<AgentInfo> {
    const { manifest, files } = readArchive(this._existing(token));
    const name = (opts.name ?? '').trim() || manifest.agent.name;
    if (nameTaken(name, this.store.list().map((a) => a.name))) {
      throw new Error(`An agent named "${name}" already exists on this host. Pick another name.`);
    }
    const allowedFolders = this.store.checkFolders(opts.allowedFolders ?? []);
    let id = newAgentId(name);
    while (fs.existsSync(this.store.homeOf(id))) id = newAgentId(name);
    const staging = path.join(AGENTS_DIR, `.import-${id}`);
    fs.mkdirSync(staging, { recursive: true });
    try {
      for (const f of files) {
        const dest = path.join(staging, ...f.rel.split('/'));
        if (!isWithin(dest, staging) || dest === staging) throw new Error(`Refusing this archive: "${f.rel}" points outside the agent home.`);
        if (f.type === 'dir') { fs.mkdirSync(dest, { recursive: true }); continue; }
        fs.mkdirSync(path.dirname(dest), { recursive: true });
        // 'wx': never through an existing path; no setuid/setgid bits.
        fs.writeFileSync(dest, f.data, { flag: 'wx', mode: f.mode & 0o111 ? 0o755 : 0o644 });
      }
      fs.mkdirSync(path.join(staging, 'state'), { recursive: true });
      const keep = (rel: string, text: string) => {
        const fp = path.join(staging, rel);
        if (!fs.existsSync(fp)) fs.writeFileSync(fp, text);
      };
      keep('MEMORY.md', `# ${name}'s memory\n`);
      keep('.gitignore', 'repos/\nwork/\n');
      keep('CLAUDE.md', homeInstructions());
      const now = new Date().toISOString();
      const file: AgentFile = {
        id,
        name,
        role: manifest.agent.role,
        createdAt: now,
        frontSid: null,
        allowedFolders,
        allowGh: opts.allowGh ?? manifest.agent.allowGh,
        accountId: opts.accountId || null,
        importedFrom: { host: manifest.source.label || manifest.source.hostname, id: manifest.agent.id, exportedAt: manifest.exportedAt, importedAt: now },
      };
      fs.writeFileSync(path.join(staging, 'agent.json'), JSON.stringify(file, null, 2) + '\n');
      // Permissions as for a new agent, then the source's ask/deny rules.
      ensureHomeSettings(staging);
      addRules(homeSettingsFiles(staging)[0], manifest.permissions);
      const from = manifest.source.label || manifest.source.hostname || 'another host';
      if (await run(staging, ['init', '-q'])) {
        await run(staging, ['add', '-A']);
        await run(staging, commitArgs(`Import from ${from}${manifest.agent.id ? ` (agent ${manifest.agent.id})` : ''}`));
      }
      fs.renameSync(staging, this.store.homeOf(id));
    } catch (e) {
      fs.rmSync(staging, { recursive: true, force: true });
      throw e;
    }
    return this.store.get(id)!;
  }

  /** Removes a transfer's file (safe to call twice). */
  close(token: string): boolean {
    let fp: string;
    try { fp = this._file(token); } catch { return false; }
    const had = fs.existsSync(fp);
    fs.rmSync(fp, { force: true });
    return had;
  }
}

/** Adds `ask`/`deny` rules to a settings.json written by ensureHomeSettings. */
function addRules(file: string, rules: { ask: string[]; deny: string[] }): void {
  if (!rules.ask.length && !rules.deny.length) return;
  try {
    const parsed = JSON.parse(fs.readFileSync(file, 'utf8'));
    const perms = parsed.permissions ?? (parsed.permissions = {});
    for (const key of ['ask', 'deny'] as const) {
      const list: string[] = Array.isArray(perms[key]) ? perms[key] : (perms[key] = []);
      for (const r of rules[key]) if (!list.includes(r)) list.push(r);
    }
    fs.writeFileSync(file, JSON.stringify(parsed, null, 2) + '\n');
  } catch (e) {
    console.warn(`[agents] can't add the imported rules to ${file}: ${(e as Error).message}`);
  }
}
