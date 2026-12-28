// The sessions board (BOARD-*), its title-bar filters (BOARD-008), the pinned
// strip (BOARD-011/012, PREF-002) and the activity bar's board button
// (NAV-002). Their logic is inline in React components, transcribed here —
// keep them in step:
//   SessionsBoard.tsx  countsLabel, cardStatus, pinStatus, byUrgency, the
//                      columns / pins / offlinePins / pinTotal memo, BoardCard
//                      texts, BoardColumn (idle collapse, empty text, host
//                      menu), PinnedStrip (how many tiles fit), BoardFilters
//   ActivityBar.tsx    the board button's tooltip
//   App.tsx            the rememberPinned effect
// The modules they call (needs-you, session-format, display-title) are the
// real ones. The Rust port (app-rs/crates/core/src/board.rs) runs the same
// fixture: docs/rewrite/fixtures/board.json.

import { isAgentTask, isSnoozed, laneFor, needsYouList } from '../../src/renderer/src/needs-you.ts';
import { hostLabel, projectLabel, relTime, scheduleLabel, sessionActivity } from '../../src/renderer/src/session-format.ts';
import { displayTitle } from '../../src/renderer/src/characters/display-title.ts';
import { sessionCharacter } from './roster.mjs';

export const CARD_CAP = 5;
export const MIN_IDLE = 3;
export const PIN_W = 212;
export const PIN_MORE_W = 98;
export const PIN_GAP = 8;
const LANE_RANK = { needs: 0, running: 1, scheduled: 2, idle: 3 };

// SessionsBoard.tsx countsLabel.
export function countsLabel(c) {
  const parts = [];
  if (c.running) parts.push(`${c.running} running`);
  if (c.needs) parts.push(`${c.needs} needs you`);
  if (c.scheduled) parts.push(`${c.scheduled} scheduled`);
  if (c.idle) parts.push(`${c.idle} idle`);
  return parts.join(' · ') || 'no sessions';
}

// SessionsBoard.tsx cardStatus.
export function cardStatus(c) {
  const { s } = c;
  if (s.status === 'exited') return isAgentTask(s) ? { cls: 'idle', text: 'Exited' } : { cls: 'needs', text: 'Exited — needs a restart' };
  if (s.claudeStatus === 'waiting') return { cls: c.snoozed ? 'snoozed' : 'needs', text: c.snoozed ? 'Waiting — snoozed' : 'Waiting for your approval' };
  if (s.claudeStatus === 'working') return { cls: 'running', text: 'Running · turn in progress' };
  if (c.done) return { cls: 'done', text: 'Done · not yet viewed' };
  if (s.schedule) return { cls: 'scheduled', text: 'Scheduled' };
  return null;
}

// SessionsBoard.tsx pinStatus.
export function pinStatus(c) {
  const { s } = c;
  if (s.status === 'exited') return { cls: isAgentTask(s) ? 'idle' : 'needs', text: 'Exited' };
  if (s.claudeStatus === 'waiting') return c.snoozed ? { cls: 'snoozed', text: 'Snoozed' } : { cls: 'needs', text: 'Needs you' };
  if (s.claudeStatus === 'working') return { cls: 'running', text: 'Running' };
  if (c.done) return { cls: 'done', text: 'Done' };
  if (s.schedule) return { cls: 'scheduled', text: 'Scheduled' };
  return { cls: 'idle', text: s.status === 'suspended' ? 'Suspended' : 'Idle' };
}

// SessionsBoard.tsx byUrgency.
const byUrgency = (a, b) =>
  LANE_RANK[a.lane] - LANE_RANK[b.lane] || Number(a.snoozed) - Number(b.snoozed) || sessionActivity(b.s) - sessionActivity(a.s);

// BoardCard: what one card shows (busy = the session action running, if any).
function cardView(c, input) {
  const { s } = c;
  const character = sessionCharacter(input.chars, s.id);
  const shown = displayTitle(character, s.name);
  const busy = input.busy?.[s.id];
  const status = busy ? { cls: 'busy', text: `${busy}…` } : cardStatus(c);
  const time = relTime(c.done && c.doneAt ? c.doneAt : sessionActivity(s));
  return {
    id: s.id,
    lane: c.lane,
    snoozed: c.snoozed,
    pinned: c.pinned,
    unread: !!input.unread[s.id],
    asking: s.claudeStatus === 'waiting' && !c.snoozed,
    current: s.id === input.current,
    suspended: s.status === 'suspended',
    title: shown.title,
    tooltip: s.name,
    chip: shown.name,
    controller: !!s.controller,
    schedule: s.schedule ? scheduleLabel(s.schedule) : null,
    project: projectLabel(s.cwd),
    cwd: s.cwd,
    tag: input.sessionTag[s.id] ?? null,
    captures: (input.captures[s.id] ?? []).map((x) => x.label),
    status,
    time,
    idleText: status ? null : `${s.status === 'suspended' ? 'suspended' : 'idle'}${time ? ` · ${time}` : ''}`,
  };
}

// PinTile: the tile's texts.
function pinView(c, input) {
  const { s } = c;
  const character = sessionCharacter(input.chars, s.id);
  const shown = displayTitle(character, s.name);
  const st = pinStatus(c);
  return {
    id: s.id,
    lane: c.lane,
    asking: s.claudeStatus === 'waiting' && !c.snoozed,
    current: s.id === input.current,
    tooltip: s.name,
    // SessionCharacterName: nothing for a nameless character.
    charName: character.name.trim(),
    charRole: character.name.trim() ? character.role.trim() : '',
    // Only next to a character name (Electron shows no title otherwise).
    title: shown.name ? shown.title : null,
    controller: !!s.controller,
    host: hostLabel(s.host),
    status: st,
    time: relTime(c.done && c.doneAt ? c.doneAt : sessionActivity(s)),
  };
}

// SessionsBoard: the columns / pins / offlinePins / pinTotal memo.
export function boardModel(input) {
  const { sessions, attention, pinned, pinnedMeta, remoteHosts, engineStatus, filter, query, captures, tags, sessionTag } = input;
  const q = query.trim().toLowerCase();
  const searching = q.length > 0;
  const matches = (s) =>
    !searching ||
    [s.name, s.cwd, hostLabel(s.host)].some((t) => t.toLowerCase().includes(q)) ||
    (captures[s.id] ?? []).some((c) => c.id.toLowerCase().includes(q) || c.label.toLowerCase().includes(q)) ||
    (tags.find((t) => t.id === sessionTag[s.id])?.name.trim().toLowerCase().includes(q) ?? false);
  const passes = (c) => filter === 'all' || (filter === 'needs' ? c.lane === 'needs' && !c.snoozed : c.lane !== 'idle');

  const pins = [];
  const hosts = [null, ...[...remoteHosts].sort((a, b) => hostLabel(a).localeCompare(hostLabel(b)))];
  const columns = hosts.map((host) => {
    const st = host ? engineStatus[`ssh:${host}`] : undefined;
    const state = st === 'lost' ? 'offline' : st === 'reconnecting' ? 'reconnecting' : 'connected';
    const counts = { needs: 0, running: 0, scheduled: 0, idle: 0 };
    const cards = [];
    for (const s of sessions) {
      if ((s.host ?? null) !== host) continue;
      const card = {
        s,
        lane: laneFor(s, attention),
        done: !!attention.done[s.id],
        doneAt: attention.done[s.id],
        snoozed: isSnoozed(s, attention),
        pinned: !!pinned[s.id],
      };
      counts[card.lane]++;
      if (matches(s) && passes(card)) {
        cards.push(card);
        if (card.pinned) pins.push(card);
      }
    }
    cards.sort(byUrgency);
    const total = counts.needs + counts.running + counts.scheduled + counts.idle;
    const offline = state === 'offline';
    // BoardColumn: summary line, empty text, host menu.
    const emptyText =
      total === 0 ? 'No sessions yet' : filter === 'needs' ? 'Nothing needs you here' : searching ? 'No matches' : 'Nothing active';
    const menu = [{ label: 'New session here', enabled: state === 'connected' }];
    if (host) {
      menu.push({ separator: true });
      if (offline) menu.push({ label: 'Reconnect' }, { label: 'Forget host' });
      else menu.push({ label: 'Disconnect' });
    }
    return {
      host,
      label: hostLabel(host),
      tooltip: host ?? 'This machine',
      state,
      dotTitle: offline ? 'Disconnected' : state === 'reconnecting' ? 'Reconnecting…' : 'Connected',
      total,
      summary: offline ? 'offline' : state === 'reconnecting' ? 'reconnecting…' : countsLabel(counts),
      emptyText: cards.length === 0 && !offline ? emptyText : null,
      footer: offline && host ? { kind: 'reconnect', text: 'Reconnect host' } : { kind: 'new', text: `+ New session on ${hostLabel(host)}`, enabled: state === 'connected' },
      menu,
      cards: cards.map((c) => cardView(c, input)),
    };
  });
  pins.sort(byUrgency);

  const liveIds = new Set(sessions.map((s) => s.id));
  const knownHosts = new Set(remoteHosts);
  const offlinePins = [];
  for (const [id, meta] of Object.entries(pinnedMeta)) {
    if (!pinned[id] || liveIds.has(id) || !meta.host) continue;
    if (!knownHosts.has(meta.host) || engineStatus[`ssh:${meta.host}`] === 'connected') continue;
    if (filter !== 'all') continue;
    if (searching && ![meta.name, meta.cwd, hostLabel(meta.host)].some((t) => t.toLowerCase().includes(q))) continue;
    offlinePins.push({ id, name: meta.name, host: meta.host, hostLabel: hostLabel(meta.host) });
  }
  const pinTotal = Object.keys(pinned).filter((id) => liveIds.has(id) || (pinnedMeta[id]?.host && knownHosts.has(pinnedMeta[id].host))).length;
  return { searching, columns, pins: pins.map((c) => pinView(c, input)), offlinePins, pinTotal };
}

// BoardColumn: which idle cards show and which toggles appear.
export function idleSplit(active, idle, searching, showAll) {
  const defaultIdle = Math.max(MIN_IDLE, CARD_CAP - active);
  const limit = searching || showAll ? Infinity : defaultIdle;
  const shown = Math.min(idle, limit);
  return { shown, hidden: idle - shown, showLess: showAll && !searching && idle > defaultIdle };
}

// PinnedStrip: how many tiles fit in `width` px (the rest go behind "+N more").
export function pinsLimit(width, count, expanded) {
  const fitAll = Math.max(1, Math.floor((width + PIN_GAP) / (PIN_W + PIN_GAP)));
  const fitWithMore = Math.max(1, Math.floor((width - PIN_MORE_W) / (PIN_W + PIN_GAP)));
  const limit = expanded || count <= fitAll ? count : fitWithMore;
  return { limit, hidden: count - Math.min(limit, count), toggle: count - Math.min(limit, count) > 0 || expanded };
}

// SessionsPanel.tsx CaptureBadges max="fit": how many badges fit in `avail` px,
// given each badge's measured width, the gap and the "+N" badge's width.
export function fitCount(widths, gap, moreW, avail) {
  const span = (k) => widths.slice(0, k).reduce((w, x) => w + x, 0) + gap * Math.max(0, k - 1);
  let k = widths.length;
  if (span(k) > avail) {
    const m = moreW + gap;
    while (k > 0 && span(k) + m > avail) k--;
  }
  return k;
}

// BoardFilters: the live counts on "Active only" and "Needs me" (null = none).
export function boardFilters(sessions, attention) {
  const needs = needsYouList(sessions, attention).length;
  const active = sessions.filter((s) => laneFor(s, attention) !== 'idle').length;
  return [
    { key: 'all', label: 'All', count: null },
    { key: 'active', label: 'Active only', count: active || null },
    { key: 'needs', label: 'Needs me', count: needs || null },
  ];
}

// ActivityBar.tsx: the board button's tooltip.
export const boardButtonTitle = (open, n) =>
  `${open ? 'Close' : 'Open'} Sessions Board (Ctrl+Space)${n ? ` — ${n} need${n === 1 ? 's' : ''} you` : ''}`;

// App.tsx rememberPinned effect: the metadata to cache for pinned live sessions.
export const pinnedMetas = (sessions, pinned) =>
  sessions.filter((s) => pinned[s.id]).map((s) => ({ id: s.id, name: s.name, cwd: s.cwd, host: s.host ?? null }));
