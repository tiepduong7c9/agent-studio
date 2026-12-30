// P3-M1 (PLAN Phase 3): the Electron app's pure SSH rules, the reference the
// Rust app (`studio_core::ssh`) is checked against through `ssh.json`.
//
// `shellQuote` is imported from the Electron code itself (src/main/ssh-exec.ts).
// The others are inline in Electron files that can't be loaded outside
// Electron (they import `electron` / open ssh2 clients), so they are copied here
// verbatim, each with its source; a change there must be mirrored here.

export { shellQuote } from '../../src/main/ssh-exec.ts';

/** SshDialog.tsx: `parseInt(port, 10) || 22` — "anything unparsable becomes 22".
 *  The Rust app also treats a number outside 1…65535 as unparsable (Electron
 *  hands e.g. -5 to ssh2, which fails the connect). */
export function portOf(text) {
  const n = parseInt(text, 10) || 22;
  return n >= 1 && n <= 65535 ? n : 22;
}

/** remote-hosts.ts `keyFor`: "user@host", the host key pins, board columns
 *  and session `host` fields carry. */
export function keyFor(opts) {
  return `${opts.username}@${opts.host}`;
}

/** ipc.ts `expandRemote`: a leading ~ against the connected session's home. */
export function expandRemote(home, p) {
  if (p === '~') return home;
  if (p.startsWith('~/')) return `${home.replace(/\/+$/, '')}/${p.slice(2)}`;
  return p;
}

/** providers/ssh.ts `joinPosix`. */
export function joinPosix(dir, name) {
  return dir === '/' ? `/${name}` : `${dir.replace(/\/+$/, '')}/${name}`;
}

/** providers/ssh.ts `makeRemoteDir`'s check (SSH-010): a single segment. */
export function folderNameOk(name) {
  return !(!name || name.includes('/') || name === '.' || name === '..');
}

/** remote-hosts.ts `readAll` + `loadSavedHosts` without the password: the
 *  saved-host records of `remote-hosts.json` (anything but an array is no
 *  hosts). The Rust import keeps only records with a string host and username
 *  and a usable port, and never carries `passwordEnc` (PLAN D27). */
export function savedHosts(text) {
  let parsed;
  try {
    parsed = JSON.parse(text);
  } catch {
    return [];
  }
  if (!Array.isArray(parsed)) return [];
  const out = [];
  for (const h of parsed) {
    if (!h || typeof h.host !== 'string' || typeof h.username !== 'string' || !h.host.trim() || !h.username.trim()) continue;
    const rec = { host: h.host, username: h.username };
    if (Number.isInteger(h.port) && h.port >= 1 && h.port <= 65535) rec.port = h.port;
    if (typeof h.privateKeyPath === 'string' && h.privateKeyPath) rec.privateKeyPath = h.privateKeyPath;
    out.push(rec);
  }
  return out;
}
