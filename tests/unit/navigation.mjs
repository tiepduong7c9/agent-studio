// The command palette's command step (NAV-011, NAV-012's step rules) and the
// session switcher (NAV-013). Inline in React components, transcribed here —
// keep them in step:
//   CommandPalette.tsx  commands, results (the ranking — the same one the
//                       targets step uses, see new-session.mjs), onKeyDown's
//                       Escape / Backspace rules, placeholder and crumb
//   SessionSwitcher.tsx entries (most recently active first), results, status
// `fuzzyMatch` and `session-format` are the real modules. The Rust port
// (app-rs/crates/core/src/navigation.rs) runs the same fixture:
// docs/rewrite/fixtures/navigation.json.
//
// Positions: JS counts UTF-16 units; the fixture stores code-point indices
// (what the Rust port and a renderer highlight by), so a title with an emoji
// before the match compares equal. Ties sort by UTF-16 length, as in JS.

import { fuzzyMatch } from '../../src/renderer/src/fuzzy.ts';
import { hostLabel, projectLabel, sessionActivity } from '../../src/renderer/src/session-format.ts';

const MAX_RESULTS = 200;

/** UTF-16 offsets in `s` → code-point indices. */
export function toCodePoints(s, positions) {
  const map = [];
  let cp = 0;
  for (const ch of s) {
    for (let k = 0; k < ch.length; k++) map.push(cp);
    cp++;
  }
  return positions.map((p) => map[p]);
}

// CommandPalette.tsx commands.
export function paletteCommands(hasSessions) {
  const items = [{ key: 'new-session', icon: 'add', label: 'New Session', detail: 'Create a Claude Code session' }];
  if (hasSessions) items.push({ key: 'goto-session', icon: 'robot', label: 'Go to Session', detail: 'Jump to an open session (Ctrl/Cmd+E)' });
  items.push({ key: 'open-board', icon: 'editor-layout', label: 'Open Sessions Board', detail: 'Every host and session side by side (Ctrl/Cmd+Space)' });
  return items;
}

// CommandPalette.tsx results.
export function rankPalette(query, source) {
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
  return scored.slice(0, MAX_RESULTS).map((r) => ({ key: r.item.key, positions: toCodePoints(r.item.label, r.positions) }));
}

// CommandPalette.tsx choose: navigation rows keep the palette open.
export const keepsOpen = (key) => key === 'new-session' || (key.startsWith('browse:') && key !== 'browse:local');

// CommandPalette.tsx onKeyDown: what Escape / Backspace do ('back' = to the
// command list, clearing the host scope; 'close'; null = the key types).
export function paletteKey(step, key, query) {
  if (key === 'Escape') return step === 'targets' ? 'back' : 'close';
  if (key === 'Backspace' && query === '' && step === 'targets') return 'back';
  return null;
}

// CommandPalette.tsx placeholder and crumb (scope = { host } or null).
export function paletteChrome(step, scope) {
  const scopedHost = scope ? scope.host ?? 'Local' : null;
  const placeholder =
    step === 'commands'
      ? 'Type a command'
      : scopedHost
        ? `Select a project on ${scopedHost}, or browse a folder`
        : 'Select a project or browse a folder to start a session';
  return { placeholder, crumb: step === 'targets' ? `New Session${scopedHost ? ` on ${scopedHost}` : ''}` : null };
}

// SessionSwitcher.tsx entries: most recently active first.
export function switcherEntries(sessions, captures) {
  return [...sessions]
    .sort((a, b) => sessionActivity(b) - sessionActivity(a))
    .map((s) => ({ s, project: projectLabel(s.cwd), host: hostLabel(s.host), captures: captures[s.id] ?? [] }));
}

// SessionSwitcher.tsx results.
export function rankSwitcher(query, entries) {
  const q = query.trim();
  if (!q) return entries.map((entry) => ({ entry, positions: [], hits: [] }));
  const lower = q.toLowerCase();
  const scored = [];
  for (const entry of entries) {
    const hits = entry.captures.filter((c) => c.id.toLowerCase().includes(lower) || c.label.toLowerCase().includes(lower));
    const onName = fuzzyMatch(q, entry.s.name);
    if (hits.length) {
      const exact = hits.some((c) => c.id.toLowerCase() === lower || c.label.toLowerCase() === lower);
      scored.push({ entry, positions: onName?.positions ?? [], hits, score: (exact ? 3000 : 2000) + (onName?.score ?? 0) });
      continue;
    }
    if (onName) {
      scored.push({ entry, positions: onName.positions, hits: [], score: onName.score + 1000 });
      continue;
    }
    const onOther = fuzzyMatch(q, `${entry.project} ${entry.host}`);
    if (onOther) scored.push({ entry, positions: [], hits: [], score: onOther.score });
  }
  scored.sort((a, b) => b.score - a.score || a.entry.s.name.length - b.entry.s.name.length);
  return scored;
}

/** The switcher as the fixture records it. */
export function switcher(sessions, captures, query) {
  const entries = switcherEntries(sessions, captures);
  const results = rankSwitcher(query, entries);
  return {
    order: entries.map((e) => e.s.id),
    results: results.map((r) => ({
      id: r.entry.s.id,
      positions: toCodePoints(r.entry.s.name, r.positions),
      hits: r.hits.map((c) => c.label),
      project: r.entry.project,
      host: r.entry.host,
    })),
    status: sessions.length === 0 ? 'No open sessions' : results.length === 0 ? 'No matching sessions' : null,
  };
}
