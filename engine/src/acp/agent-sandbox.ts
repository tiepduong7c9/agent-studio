// The sandbox block of an agent's sessions: Agent Studio's own restrictions
// plus the user's choices from the agent home's .claude/settings(.local).json.
//
// Agent sessions get their sandbox through the SDK `settings` option, which
// Claude Code treats like `--settings`: it wins over the project files for
// single values, and its `allowUnsandboxedCommands: false` makes the sandbox
// "admin-required", so Claude Code then ignores `excludedCommands` from
// project/local settings altogether. Task sessions also run in a worktree, so
// they never load the home's settings files at all. Reading the user's block
// here and folding it into the flag settings is what makes it take effect.

import * as fs from 'fs';
import * as path from 'path';

/** The settings files in an agent home whose sandbox block applies to all its
 *  sessions, lowest precedence first. */
export function homeSettingsFiles(home: string): string[] {
  return [path.join(home, '.claude', 'settings.json'), path.join(home, '.claude', 'settings.local.json')];
}

type Obj = Record<string, unknown>;

function isObj(v: unknown): v is Obj {
  return !!v && typeof v === 'object' && !Array.isArray(v);
}

function strings(v: unknown): string[] {
  return Array.isArray(v) ? v.filter((s): s is string => typeof s === 'string' && s.length > 0) : [];
}

function union(...lists: unknown[]): string[] {
  return [...new Set(lists.flatMap(strings))];
}

/** Unions every array-of-strings key of `extra` into `base` (other keys of
 *  `extra` are ignored; `base` keys are never removed). */
function unionArrays(base: Obj, extra: unknown): Obj {
  const out: Obj = { ...base };
  if (!isObj(extra)) return out;
  for (const [k, v] of Object.entries(extra)) {
    if (!Array.isArray(v)) continue;
    const merged = union(base[k], v);
    if (merged.length) out[k] = merged;
  }
  return out;
}

/** The `sandbox` blocks of the given settings files folded into one, later
 *  files winning for single values and arrays combined. A missing file is
 *  skipped; an unreadable or invalid one is logged and skipped. */
export function readUserSandbox(files: string[], log: (msg: string) => void = (m) => console.warn(m)): Obj {
  let out: Obj = {};
  for (const file of files) {
    let text: string;
    try { text = fs.readFileSync(file, 'utf8'); } catch (e) {
      if ((e as NodeJS.ErrnoException).code !== 'ENOENT') log(`[agents] can't read ${file}: ${(e as Error).message}`);
      continue;
    }
    let parsed: unknown;
    try { parsed = JSON.parse(text); } catch (e) {
      log(`[agents] ignoring ${file}: invalid JSON (${(e as Error).message})`);
      continue;
    }
    const sb = isObj(parsed) ? parsed.sandbox : undefined;
    if (sb === undefined) continue;
    if (!isObj(sb)) { log(`[agents] ignoring "sandbox" in ${file}: not an object`); continue; }
    out = mergeSandboxBlocks(out, sb);
  }
  return out;
}

function mergeSandboxBlocks(lower: Obj, higher: Obj): Obj {
  const out: Obj = { ...lower, ...higher };
  for (const k of ['filesystem', 'network'] as const) {
    if (isObj(lower[k]) || isObj(higher[k])) {
      out[k] = { ...(isObj(lower[k]) ? lower[k] : {}), ...(isObj(higher[k]) ? higher[k] : {}) };
      for (const [ak, av] of Object.entries(isObj(lower[k]) ? lower[k] : {})) {
        if (Array.isArray(av)) (out[k] as Obj)[ak] = union(av, (higher[k] as Obj | undefined)?.[ak]);
      }
    }
  }
  if ('excludedCommands' in lower || 'excludedCommands' in higher) out.excludedCommands = union(lower.excludedCommands, higher.excludedCommands);
  return out;
}

/** Agent Studio's sandbox for a session with the user's block on top:
 *  - `enabled` stays true unless the user set `enabled: false`;
 *  - `allowUnsandboxedCommands` is the user's boolean, else false;
 *  - `autoAllowBashIfSandboxed` is the user's boolean, else the generated value;
 *  - `excludedCommands` is the user's list, de-duplicated;
 *  - `filesystem` / `network` keep every generated entry, plus the user's
 *    array entries (union). Other user keys are not passed on. */
export function mergeSandbox(generated: Obj, user: Obj): Obj {
  const out: Obj = { ...generated };
  if (user.enabled === false) out.enabled = false;
  out.allowUnsandboxedCommands = typeof user.allowUnsandboxedCommands === 'boolean' ? user.allowUnsandboxedCommands : false;
  if (typeof user.autoAllowBashIfSandboxed === 'boolean') out.autoAllowBashIfSandboxed = user.autoAllowBashIfSandboxed;
  const excluded = union(user.excludedCommands);
  if (excluded.length) out.excludedCommands = excluded;
  out.filesystem = unionArrays(isObj(generated.filesystem) ? generated.filesystem : {}, user.filesystem);
  out.network = unionArrays(isObj(generated.network) ? generated.network : {}, user.network);
  return out;
}

function within(p: string, dir: string): boolean {
  const rel = path.relative(dir, p);
  return rel === '' || (!!rel && !rel.startsWith('..') && !path.isAbsolute(rel));
}

/** `allowRead` rewritten so that no entry contains a writable path: an entry
 *  that does is replaced by its children, recursively, minus the writable
 *  paths and the folders leading to them (the writable paths are readable
 *  anyway). Entries at or inside a writable path are kept: Claude Code skips
 *  them when it binds, as they can't hide anything. Relative, `~` and glob entries are kept as they are.
 *
 *  Why: on Linux, Claude Code's sandbox (bubblewrap) hides the user's home
 *  behind a tmpfs when permissions.blockReadsOutsideWorkingDirectories is on,
 *  then binds back the writable paths, and after them the readable ones,
 *  read-only. A readable folder that contains a writable one (the agent home
 *  around a task's worktree and clone) is mounted over it, so the worktree ends
 *  up read-only, and every command then fails before it runs: bubblewrap can't
 *  create the mount point that write-protects <cwd>/.claude/settings.json
 *  ("Can't create file at …: Read-only file system"). Claude Code 2.1.322
 *  skips only readable paths *inside* writable ones (K8 in its Linux wrapper).
 *
 *  The children are listed when the session starts: an entry added later at a
 *  level that was split is readable by that session's shell commands from its
 *  next start (its file tools are not affected). */
export function readsAroundWrites(reads: string[], writes: string[]): string[] {
  const abs = writes.filter((w) => path.isAbsolute(w)).map((w) => path.resolve(w));
  const out: string[] = [];
  const add = (p: string) => { if (!out.includes(p)) out.push(p); };
  const visit = (dir: string) => {
    // Inside (or equal to) a writable path, or around none: kept as it is.
    if (!abs.some((w) => w !== dir && within(w, dir)) || abs.some((w) => within(dir, w))) return add(dir);
    let names: string[];
    try { names = fs.readdirSync(dir); } catch { return; }
    for (const name of names.sort()) visit(path.join(dir, name));
  };
  for (const r of reads) {
    if (!path.isAbsolute(r) || /[*?[]/.test(r)) add(r);
    else visit(path.resolve(r));
  }
  return out;
}
