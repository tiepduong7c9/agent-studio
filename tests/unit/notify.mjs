// P2-M6 (NOTIF-001…005, SESS-014, ROSTER-014, PREF-004): inline logic of
// src/renderer/src/App.tsx and src/main/ipc.ts transcribed so the Rust port can
// be checked against it. Keep in step with App.tsx (the claudeStatus watcher,
// the prune effect's gate) and notify.ts (title / body).

import { needsYouList } from '../../src/renderer/src/needs-you.ts';

/** notify.ts `notifySession`: what one notification says. */
export function notificationText(name, kind) {
  const body = kind === 'done' ? 'Finished responding.' : 'Waiting for your input.';
  return { title: name || 'Claude Code', body };
}

/** App.tsx's claudeStatus watcher (NOTIF-001/002, SESS-014): one session list
 *  folded into the previous statuses `prev` (a Map sid → claudeStatus, absent
 *  or undefined = not seen yet), with the window focused or not. Returns the
 *  notifications sent, in list order; `prev` is updated in place (gone
 *  sessions dropped). */
export function watchStatuses(prev, sessions, focused) {
  const sent = [];
  for (const s of sessions) {
    const before = prev.get(s.id);
    const now = s.claudeStatus;
    if (before === 'working' && now === 'idle' && !focused) sent.push({ sid: s.id, kind: 'done', ...notificationText(s.name, 'done') });
    if (before !== undefined && before !== 'waiting' && now === 'waiting' && !focused) {
      sent.push({ sid: s.id, kind: 'waiting', ...notificationText(s.name, 'waiting') });
    }
    prev.set(s.id, now);
  }
  const live = new Set(sessions.map((s) => s.id));
  for (const id of [...prev.keys()]) if (!live.has(id)) prev.delete(id);
  return sent;
}

/** ipc.ts's outstanding notifications (NOTIF-003/004): `post` adds one,
 *  `close` (the OS closed it) drops it, `click` and `focus` dismiss them all —
 *  `click` also asks the renderer to open that session. Returns per step what
 *  was dismissed and what opened. */
export function outstanding(steps) {
  const active = [];
  return steps.map(([op, id]) => {
    if (op === 'post') {
      active.push(id);
      return { active: [...active] };
    }
    if (op === 'close') {
      const i = active.indexOf(id);
      if (i >= 0) active.splice(i, 1);
      return { active: [...active] };
    }
    const dismissed = active.splice(0);
    return op === 'click' ? { dismissed, open: id, active: [] } : { dismissed, active: [] };
  });
}

/** ROSTER-014 / NOTIF-005: the badge count (`useBoardNeedsCount` =
 *  `needsYouList(...).length`) and what `app.setBadgeCount` receives
 *  (`Math.max(0, Math.floor(count) || 0)`; 0 clears it). */
export function badgeCount(sessions, attention) {
  const n = needsYouList(sessions, attention).length;
  return Math.max(0, Math.floor(n) || 0);
}

/** App.tsx's prune gate (PREF-004): the engine reported its sessions at least
 *  once, saved SSH hosts have finished reconnecting, and every remembered host
 *  is connected (`engineStatus['ssh:<host>'] === 'connected'`). */
export function mayPrune({ sessionsLoaded, savedHostsResolved, remoteHosts, engineStatus }) {
  if (!sessionsLoaded || !savedHostsResolved) return false;
  if (remoteHosts.some((h) => engineStatus[`ssh:${h}`] !== 'connected')) return false;
  return true;
}
