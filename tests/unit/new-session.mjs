// The New Session picker (SESS-001/002): the command palette's "targets" step.
// In the Electron app this is inline in
// src/renderer/src/components/CommandPalette.tsx (the `targets` and `results`
// memos, `choose`), transcribed here — keep the two in step. `normRoot` and
// `fuzzyMatch` are the real modules. The Rust port
// (app-rs/crates/core/src/new_session.rs) runs the same fixture:
// docs/rewrite/fixtures/new-session.json.

import { fuzzyMatch } from '../../src/renderer/src/fuzzy.ts';
import { normRoot } from '../../src/renderer/src/workspace.ts';

const MAX_RESULTS = 200;
// components/editors.ts baseName
const baseName = (p) => p.split('/').pop() || p;
const hostLabel = (host) => host ?? 'Local';
const targetKey = (host, path) => `${host ?? 'local'}:${normRoot(path)}`;

// The `targets` memo. Rows are plain data here: `run` becomes
// `action: ['create', path, host] | ['browseLocal'] | ['browseRemote', host]`.
// `scope` = the board column's host filter (`{ host }`), or null for every host.
export function newSessionTargets({ workspaces = [], projects = [], sessions = [], remoteHosts = [], scope = null }) {
  const items = [];
  const seen = new Set();
  for (const ws of workspaces) {
    const host = ws.host ?? null;
    seen.add(targetKey(host, ws.rootPath));
    items.push({ key: `ws:${ws.id}`, icon: 'root-folder', label: ws.name, detail: ws.rootPath, badge: hostLabel(host), host, action: ['create', ws.rootPath, host] });
  }
  for (const p of projects) {
    const host = p.host ?? null;
    const key = targetKey(host, p.cwd);
    if (seen.has(key)) continue;
    seen.add(key);
    items.push({ key: `proj:${key}`, icon: 'folder', label: p.name, detail: p.cwd, badge: hostLabel(host), host, action: ['create', p.cwd, host] });
  }
  for (const s of sessions) {
    const host = s.host ?? null;
    const key = targetKey(host, s.cwd);
    if (seen.has(key)) continue;
    seen.add(key);
    items.push({ key: `sess:${key}`, icon: 'folder', label: baseName(s.cwd), detail: s.cwd, badge: hostLabel(host), host, action: ['create', s.cwd, host] });
  }
  items.push({ key: 'browse:local', icon: 'search', label: 'Browse folder…', detail: 'Pick a folder on this machine', badge: 'Local', host: null, action: ['browseLocal'] });
  for (const host of remoteHosts) {
    items.push({ key: `browse:${host}`, icon: 'search', label: 'Browse folder…', detail: `Pick a folder on ${host}`, badge: host, host, action: ['browseRemote', host] });
  }
  if (!scope) return items;
  return items.filter((it) => it.host === scope.host);
}

// The `results` memo: rank by the label (+1000, highlighted), else match the
// detail/badge (not highlighted); ties → shorter label. Returns
// `[{ key, positions }]`.
export function rankTargets(query, source) {
  const q = query.trim();
  if (!q) return source.slice(0, MAX_RESULTS).map((item) => ({ key: item.key, positions: [] }));
  const scored = [];
  for (const item of source) {
    const onLabel = fuzzyMatch(q, item.label);
    if (onLabel) {
      scored.push({ item, positions: onLabel.positions, score: onLabel.score + 1000 });
      continue;
    }
    const onOther = fuzzyMatch(q, `${item.detail ?? ''} ${item.badge ?? ''}`);
    if (onOther) scored.push({ item, positions: [], score: onOther.score });
  }
  scored.sort((a, b) => b.score - a.score || a.item.label.length - b.item.label.length);
  return scored.slice(0, MAX_RESULTS).map((s) => ({ key: s.item.key, positions: s.positions }));
}

// `choose`: whether picking the row keeps the palette open (a remote
// "Browse folder…" overlays the remote picker in place; New Session drills in).
export const keepsPaletteOpen = (key) => key === 'new-session' || (key.startsWith('browse:') && key !== 'browse:local');
