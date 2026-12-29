// Session links (LINK-001…005), ticket patterns and capture badges
// (TAG-005/006) and the worktree chip (GIT-011). The extraction and capture
// logic is the real session-links.ts / capture-store.ts / worktree.ts; the
// inline React logic is transcribed here — keep it in step:
//   SessionLinksButton.tsx  hostOf, restOf, the repo-first list, the button
//                           title, SRC_LABEL / SRC_TITLE, the target menu
//   SessionsPanel.tsx       CaptureBadges (max 2 + "+N" with its tooltip),
//                           WorktreeChip (shown for linked worktrees, tooltip)
//   CapturePatternsDialog   the row hints and "Add pattern"'s defaults
//   App.tsx                 useCaptureSync (skip while working)
// The Rust port (app-rs/crates/core/src/links.rs, git_info.rs) runs the same
// fixture: docs/rewrite/fixtures/session-links.json.

import { classifyUrl, extractCaptures, extractLinks, hasCaptureGroup, isValidRegex, repoWebUrl } from '../../src/renderer/src/session-links.ts';
import { GITHUB_PR_PATTERN, useCaptureStore } from '../../src/renderer/src/capture-store.ts';
import { parseWorktreeInfo } from '../../src/main/git/worktree.ts';

export { classifyUrl, extractCaptures, extractLinks, hasCaptureGroup, isValidRegex, repoWebUrl, parseWorktreeInfo };

// SessionLinksButton.tsx hostOf.
export function hostOf(url) {
  try {
    return new URL(url).hostname.replace(/^www\./, '');
  } catch {
    return url;
  }
}

// SessionLinksButton.tsx restOf.
export function restOf(url) {
  try {
    const u = new URL(url);
    const rest = u.pathname + u.search + u.hash;
    return rest === '/' ? '' : rest;
  } catch {
    return '';
  }
}

const SRC_LABEL = { user: 'You', assistant: 'Claude', repo: 'Repo' };
const SRC_TITLE = { user: 'Sent by you', assistant: 'Sent by Claude', repo: "This session's git repository" };

// SessionLinksButton.tsx: the dialog's rows (repo first, a chat copy of it
// dropped), the button's tooltip and badge, the header count, the empty text.
export function linksView(events, remote) {
  const links = extractLinks(events);
  const url = remote == null ? null : repoWebUrl(remote);
  const repo = url ? { url, source: 'repo' } : null;
  const all = repo ? [repo, ...links.filter((l) => l.url !== repo.url)] : links;
  return {
    title: all.length ? `Session links (${all.length})` : 'Session links',
    badge: all.length > 0 ? String(all.length) : null,
    empty: all.length === 0 ? 'No links in this session yet' : null,
    rows: all.map((l) => ({ url: l.url, source: l.source, label: SRC_LABEL[l.source], sourceTitle: SRC_TITLE[l.source], host: hostOf(l.url), rest: restOf(l.url) })),
  };
}

// SessionLinksButton.tsx showTargetMenu: the items (labels; null = separator).
export function targetMenu(browsers) {
  return [
    'Open in app',
    'Open in new window',
    null,
    ...browsers.map((b) => (b.id === 'default' ? 'Open in system default' : `Open in ${b.name}`)),
    null,
    'Copy link',
  ];
}

// SessionsPanel.tsx CaptureBadges with a number max (the title pill: 2).
export function pillBadges(captures, max = 2) {
  const shown = captures.slice(0, max);
  const hidden = captures.slice(max);
  return {
    shown: shown.map((c) => ({ label: c.label, kind: c.kind, url: c.url })),
    more: hidden.length > 0 ? { text: `+${hidden.length}`, title: hidden.map((c) => c.label).join(', ') } : null,
  };
}

// SessionsPanel.tsx WorktreeChip: null unless a linked worktree.
export function worktreeChip(info) {
  if (!info?.linked) return null;
  const title = [
    `Worktree of ${info.repo}`,
    info.root,
    `Main worktree: ${info.repoRoot}`,
    info.branch ? `On ${info.branch}` : `Detached at ${info.head}`,
  ].join('\n');
  return { repo: info.repo, title };
}

// CapturePatternsDialog.tsx PatternRow: the hint under the regex field.
export function patternHint(regex) {
  const regexError = regex.trim().length > 0 && !isValidRegex(regex);
  const noGroup = !regexError && regex.trim().length > 0 && !hasCaptureGroup(regex);
  if (regexError) return { kind: 'error', text: 'Invalid regular expression.' };
  if (noGroup) return { kind: 'warn', text: 'Add a ( ) capture group for the id — $1 uses group 1.' };
  return null;
}

// App.tsx useCaptureSync: a thread is (re)scanned only when not working.
export function syncCaptures(events, status, patterns) {
  return status === 'working' ? null : extractCaptures(events, patterns);
}

// capture-store.ts itself, persisted as `agent-studio.captures`: load (the
// merge that puts the built-in first), then ops; returns the persisted JSON
// store's state after each op. addPattern's generated ids are replaced by
// "new:<n>" (ops name a new pattern that way too).
export async function captureStoreOps(persisted, ops) {
  // Reset first: setState persists, which would overwrite the saved input.
  useCaptureStore.setState({ patterns: [GITHUB_PR_PATTERN], capturesBySid: {} });
  localStorage.removeItem('agent-studio.captures');
  if (persisted != null) localStorage.setItem('agent-studio.captures', persisted);
  await useCaptureStore.persist.rehydrate();
  const st = () => useCaptureStore.getState();
  // Ids loaded from the input stay; ids addPattern generates become new:<n>.
  const loaded = new Set(st().patterns.map((p) => p.id));
  const ids = new Map();
  const stable = (id) => (loaded.has(id) ? id : (ids.has(id) ? ids : ids.set(id, `new:${ids.size + 1}`)).get(id));
  // The store's state as it persists it (JSON drops the functions).
  const snap = () => {
    const s = JSON.parse(JSON.stringify({ patterns: st().patterns, capturesBySid: st().capturesBySid }));
    return { patterns: s.patterns.map((p) => ({ ...p, id: stable(p.id) })), capturesBySid: s.capturesBySid };
  };
  const real = (id) => [...ids.entries()].find(([, v]) => v === id)?.[0] ?? id;
  const out = [snap()];
  for (const [op, a, b] of ops) {
    if (op === 'setCaptures') st().setCaptures(a, b);
    else if (op === 'pruneCaptures') st().pruneCaptures(new Set(a));
    else if (op === 'addPattern') st().addPattern(a);
    else if (op === 'updatePattern') st().updatePattern(real(a), b);
    else if (op === 'removePattern') st().removePattern(real(a));
    out.push(snap());
  }
  return out;
}
