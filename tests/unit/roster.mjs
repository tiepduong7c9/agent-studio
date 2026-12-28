// The roster down the right (ROSTER-*), the running strip under the title bar
// (WIN-010…012), the roster toggle (WIN-007) and the avatar labels (CHAR-001).
// Their logic is inline in React components, transcribed here — keep them in
// step:
//   SessionRoster.tsx  useActiveSessions, statusOf, Row / AgentRow / AgentHeader
//                      texts, the section model of SessionRoster (RECENT_LIMIT)
//   RunningBar.tsx     reasonOf, Card texts, the strip's lanes and visibility
//   RunningBar.css     the Recent container queries (432 / 306 / 180 px)
//   TitleBar.tsx       ActiveBarToggle (tooltip, badge)
//   App.tsx            clampRosterWidth
//   characters-store.ts useSessionCharacter; CharacterAvatar.tsx characterTitle
// The modules they call (needs-you, roster-groups, recent-sessions,
// session-format, display-title, characters-store) are the real ones. The Rust
// port (app-rs/crates/core/src/roster.rs) runs the same fixture:
// docs/rewrite/fixtures/roster.json.

import { isSnoozed, laneFor } from '../../src/renderer/src/needs-you.ts';
import { buildTeamGroups, teamCount } from '../../src/renderer/src/roster-groups.ts';
import { pickRecent } from '../../src/renderer/src/recent-sessions.ts';
import { hostLabel, projectLabel, relTime, scheduleLabel, scheduleShort, sessionActivity } from '../../src/renderer/src/session-format.ts';
import { displayTitle } from '../../src/renderer/src/characters/display-title.ts';
import { GENERIC_CHARACTER, characterLabel } from '../../src/renderer/src/characters-store.ts';

// characters-store.ts useSessionCharacter: the assigned character, else the generic one.
export function sessionCharacter(chars, sid) {
  const id = chars.assignments[sid];
  return (id && chars.characters.find((c) => c.id === id)) || GENERIC_CHARACTER;
}

// CharacterAvatar.tsx characterTitle: the avatar's tooltip.
export const characterTitle = (c) =>
  c.id === 'generic' ? 'No character assigned' : `${characterLabel(c)}${c.role.trim() ? ` · ${c.role.trim()}` : ''}`;

// SessionRoster.tsx useActiveSessions (ids per lane, in session-list order).
export function activeSessions(sessions, attention, excludeSid) {
  const needs = [];
  const running = [];
  const scheduled = [];
  for (const s of sessions) {
    if (s.id === excludeSid) continue;
    if (isSnoozed(s, attention)) continue;
    const lane = laneFor(s, attention);
    if (lane === 'needs') needs.push(s);
    else if (lane === 'running') running.push(s);
    else if (lane === 'scheduled') scheduled.push(s);
  }
  return { needs, running, scheduled };
}

// SessionRoster.tsx statusOf.
export function statusOf(s, done, active) {
  if (!active) {
    if (done) return { cls: 'done', text: 'Done · not viewed' };
    const when = relTime(sessionActivity(s));
    return { cls: 'idle', text: `${s.status === 'suspended' ? 'Suspended' : 'Idle'}${when ? ` · ${when}` : ''}` };
  }
  if (s.claudeStatus === 'waiting') return { cls: 'needs', text: 'Needs your approval', motion: 'alert' };
  if (s.status === 'exited') return { cls: 'needs', text: 'Exited', motion: 'alert' };
  if (done) return { cls: 'done', text: 'Done · not viewed', motion: 'done' };
  if (s.claudeStatus !== 'working' && s.schedule) return { cls: 'scheduled', text: scheduleShort(s.schedule), motion: 'idle' };
  return { cls: 'running', text: 'Running', motion: 'busy' };
}

export const RECENT_LIMIT = 12;
const LANE_LABEL = { needs: 'Needs you', scheduled: 'Scheduled' };

// SessionRoster.tsx Row: what one session row shows.
function row(s, chars, attention, currentSid, active, nested) {
  const character = sessionCharacter(chars, s.id);
  const done = !!attention.done[s.id];
  const status = statusOf(s, done, active);
  const named = character.name.trim();
  const shortTitle = displayTitle(character, s.name).title;
  return {
    id: s.id,
    current: s.id === currentSid,
    nested,
    avatar: nested ? 24 : 36,
    character: character.id,
    name: nested ? shortTitle : named || s.name,
    ...(named && !nested ? { sub: s.agentTask ? `Task · ${shortTitle}` : shortTitle } : {}),
    status,
    tooltip: `${named ? `${named} — ` : ''}${s.name}\n${hostLabel(s.host)} › ${projectLabel(s.cwd)}${s.schedule ? `\n${scheduleLabel(s.schedule)}` : ''}`,
  };
}

// SessionRoster: the sections, top to bottom.
export function rosterModel(sessions, attention, chars, currentSid) {
  const { needs, running, scheduled } = activeSessions(sessions, attention, null);
  const runningIds = new Set(running.map((s) => s.id));
  const active = new Map();
  for (const s of needs) active.set(s.id, 'needs');
  for (const s of scheduled) active.set(s.id, 'scheduled');
  const groups = buildTeamGroups({ sessions, active, characters: chars.characters, assignments: chars.assignments, activity: sessionActivity });
  const byId = new Map(chars.characters.map((c) => [c.id, c]));
  const shown = new Set(active.keys());
  for (const g of groups) {
    if (g.head.kind === 'sessions') for (const s of g.head.sessions) shown.add(s.id);
    for (const s of g.tasks) shown.add(s.id);
  }
  const recent = sessions
    .filter((s) => !shown.has(s.id))
    .sort((a, b) => sessionActivity(b) - sessionActivity(a))
    .slice(0, RECENT_LIMIT);
  const r = (s, isActive, nested = false) => row(s, chars, attention, currentSid, isActive || runningIds.has(s.id), nested);
  return {
    needs: needs.map((s) => r(s, true)),
    scheduled: scheduled.map((s) => r(s, true)),
    empty: !needs.length && !scheduled.length,
    teamCount: teamCount(groups),
    team: groups.map((g) => {
      const c = byId.get(g.characterId);
      const h = g.head;
      let head;
      if (h.kind === 'sessions') head = { kind: 'sessions', rows: h.sessions.map((s) => r(s, false)) };
      else if (h.kind === 'elsewhere')
        head = {
          kind: 'elsewhere',
          session: h.session.id,
          name: c.name,
          text: `${LANE_LABEL[h.lane]} · listed above`,
          lane: h.lane,
          tooltip: `${c.name}: front chat is under ${LANE_LABEL[h.lane]} above. Click to open it.`,
        };
      else if (h.kind === 'agent')
        head = { kind: 'agent', name: c.name, text: 'Not running · click to start', tooltip: `${c.name}\n${hostLabel(c.agent?.host ?? null)} · agent` };
      else head = { kind: 'label', name: c.name, text: 'Tasks' };
      return { characterId: g.characterId, head, tasks: g.tasks.map((s) => r(s, false, true)) };
    }),
    recent: recent.map((s) => r(s, false)),
  };
}

// RunningBar.tsx reasonOf.
export function reasonOf(s, done) {
  if (s.claudeStatus === 'waiting') return { text: 'Needs approval', motion: 'alert' };
  if (s.status === 'exited') return { text: 'Exited', motion: 'alert' };
  if (done) return { text: 'Done', motion: 'done' };
  return { text: 'Needs you', motion: 'alert' };
}

// RunningBar.tsx Card: what one card shows.
function card(s, lane, chars, attention, lastViewed, currentSid) {
  const character = sessionCharacter(chars, s.id);
  const done = !!attention.done[s.id];
  const named = character.name.trim();
  const shortTitle = displayTitle(character, s.name).title;
  const reason = lane === 'needs' ? reasonOf(s, done) : null;
  const titleText = named ? (s.agentTask ? `Task · ${shortTitle}` : shortTitle) : null;
  const viewedAt = lastViewed[s.id];
  const recentWhen = relTime(viewedAt || sessionActivity(s));
  const recentText = `${viewedAt ? 'viewed' : 'used'} ${recentWhen === 'now' ? 'just now' : `${recentWhen} ago`}`;
  const motion = reason ? reason.motion : lane === 'recent' ? undefined : 'busy';
  return {
    id: s.id,
    lane,
    current: s.id === currentSid,
    dot: lane !== 'recent',
    character: character.id,
    ...(motion ? { motion } : {}),
    name: named || s.name,
    ...(reason ? { reason: reason.text } : {}),
    ...(titleText ? { sub: titleText } : {}),
    tooltip: `${named ? `${named} — ` : ''}${s.name}\n${hostLabel(s.host)} › ${projectLabel(s.cwd)} — ${
      reason ? reason.text.toLowerCase() : lane === 'recent' ? recentText : 'running'
    }`,
  };
}

// RunningBar: null when hidden, else its tone and the three groups.
export function runningBar(sessions, attention, chars, lastViewed, currentSid, onBoard) {
  const active = activeSessions(sessions, attention, null);
  const needs = active.needs.filter((s) => !s.agentTask);
  const running = active.running;
  const shown = new Set([...needs, ...running].map((s) => s.id));
  if (currentSid) shown.add(currentSid);
  const recent = onBoard ? [] : pickRecent(sessions, lastViewed, shown, sessionActivity);
  if (onBoard ? !needs.length : !needs.length && !running.length && !recent.length) return null;
  const busy = needs.length > 0 || running.length > 0;
  const c = (s, lane) => card(s, lane, chars, attention, lastViewed, currentSid);
  return {
    tone: needs.length ? 'needs' : busy ? 'running' : 'recent',
    needs: needs.map((s) => c(s, 'needs')),
    running: running.map((s) => c(s, 'running')),
    recent: recent.map((s) => c(s, 'recent')),
  };
}

// RunningBar.css: how many Recent cards fit in `width` px of the room the
// lanes leave (container queries; the oldest card hides first).
export function recentCardsShown(width, count) {
  const fit = width < 180 ? 0 : width < 306 ? 1 : width < 432 ? 2 : 3;
  return Math.min(fit, count);
}

// TitleBar.tsx ActiveBarToggle: the other sessions that need you (the one on
// screen left out), shown as a badge while the roster is hidden.
export function rosterToggle(sessions, attention, currentSid, visible) {
  const { needs } = activeSessions(sessions, attention, currentSid);
  return {
    active: visible,
    badge: !visible && needs.length > 0 ? needs.length : 0,
    tooltip: `${visible ? 'Hide' : 'Show'} the sessions roster${!visible && needs.length ? ` — ${needs.length} need${needs.length === 1 ? 's' : ''} you` : ''}`,
  };
}

// App.tsx clampRosterWidth (window.innerWidth passed in).
export const clampRosterWidth = (w, windowWidth) => Math.round(Math.min(Math.max(w, 160), Math.max(160, Math.floor(windowWidth / 3))));
