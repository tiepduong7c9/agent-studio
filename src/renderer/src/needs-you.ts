import type { ClaudeStatus, SessionMeta } from '../../shared/acp'

// The one definition of "Needs you", shared by the roster, the title bar
// badge, the strip under the title bar, the board (and its dock badge) and the sidebar. Pure, so
// scripts/check-needs-you.mjs can exercise it without React or the stores.
//
// A session needs you while it is
//  - waiting for an approval or a form (engine claudeStatus 'waiting'), unless
//    that prompt was put off with "Later" on the board;
//  - done, i.e. it finished a turn you didn't watch, until you look at it;
//  - exited, until you look at it (it stays listed as exited elsewhere).
//
// An agent's task sessions only need you while waiting. When a task finishes or
// exits, the engine tells its agent, which reports back in its front chat; the
// task itself keeps a quiet "done" marker under its agent but isn't listed or
// counted. Decided here at read time, so markers stored before this rule stop
// counting too.

export type Lane = 'needs' | 'running' | 'scheduled' | 'idle'

/** An agent's task session: its result goes to the agent, not to you. */
export function isAgentTask(s: SessionMeta): boolean {
  return !!s.agentTask
}

/** Per-window "has the user seen it" state. Kept out of the engine's shared
 *  session meta, which can't know which session this window is showing. */
export interface Attention {
  /** Finished a turn while not watched → completion time (ms epoch). */
  done: Readonly<Record<string, number>>
  /** Exited sessions the user has looked at since they exited. */
  seenExited: Readonly<Record<string, true>>
  /** Waiting prompts put off with "Later" on the board. Only cover the prompt
   *  they were given for: dropped as soon as the session stops waiting. */
  snoozed: Readonly<Record<string, true>>
}

export const NO_ATTENTION: Attention = { done: {}, seenExited: {}, snoozed: {} }

/** What is on screen: the session whose chat is in front (null if none), and
 *  whether the window has focus. Only both together count as "watching". */
export interface Viewing {
  sid: string | null
  focused: boolean
}

export function laneOf(s: SessionMeta, done: boolean, seenExited = false): Lane {
  if (s.claudeStatus === 'waiting') return 'needs'
  if (!isAgentTask(s) && (done || (s.status === 'exited' && !seenExited))) return 'needs'
  if (s.claudeStatus === 'working') return 'running'
  if (s.schedule) return 'scheduled'
  return 'idle'
}

export function laneFor(s: SessionMeta, a: Attention): Lane {
  return laneOf(s, !!a.done[s.id], !!a.seenExited[s.id])
}

/** A waiting prompt the user put off on the board. */
export function isSnoozed(s: SessionMeta, a: Attention): boolean {
  return !!a.snoozed[s.id] && s.claudeStatus === 'waiting'
}

export function needsYou(s: SessionMeta, a: Attention): boolean {
  return laneFor(s, a) === 'needs' && !isSnoozed(s, a)
}

export function needsYouList(sessions: readonly SessionMeta[], a: Attention): SessionMeta[] {
  return sessions.filter((s) => needsYou(s, a))
}

function without<T>(rec: Readonly<Record<string, T>>, id: string): Record<string, T> {
  const { [id]: _, ...rest } = rec
  return rest
}

/** The user is looking at `sid` (its chat in front, window focused): it's seen. */
export function markViewed(a: Attention, sid: string, sessions: readonly SessionMeta[]): Attention {
  let next = a
  if (next.done[sid]) next = { ...next, done: without(next.done, sid) }
  const s = sessions.find((x) => x.id === sid)
  if (s?.status === 'exited' && !next.seenExited[sid]) next = { ...next, seenExited: { ...next.seenExited, [sid]: true } }
  return next
}

/**
 * Fold a new session list into the attention state. `prev` is each session's
 * claudeStatus from the previous list (undefined = not seen yet).
 *  - working → idle: a finished turn. Marked done unless it was being watched.
 *  - working again: a new turn, so any done marker goes.
 *  - no longer exited: forget it was seen exited, so a later exit asks again.
 *  - no longer waiting: its snooze goes, so a later prompt asks afresh.
 *  - the session being watched ends up seen, whatever just happened to it.
 */
export function applySessions(
  a: Attention,
  prev: ReadonlyMap<string, ClaudeStatus | undefined>,
  sessions: readonly SessionMeta[],
  viewing: Viewing,
  now: number
): Attention {
  let done = a.done
  let seenExited = a.seenExited
  let snoozed = a.snoozed
  for (const s of sessions) {
    const before = prev.get(s.id)
    const watching = viewing.focused && viewing.sid === s.id
    if (before === 'working' && s.claudeStatus === 'idle') {
      // Keep the first completion time if already marked.
      if (!watching && !done[s.id]) done = { ...done, [s.id]: now }
    } else if (s.claudeStatus === 'working' && done[s.id]) {
      done = without(done, s.id)
    }
    if (s.status !== 'exited' && seenExited[s.id]) seenExited = without(seenExited, s.id)
    if (s.claudeStatus !== 'waiting' && snoozed[s.id]) snoozed = without(snoozed, s.id)
  }
  let next: Attention =
    done === a.done && seenExited === a.seenExited && snoozed === a.snoozed ? a : { done, seenExited, snoozed }
  if (viewing.focused && viewing.sid) next = markViewed(next, viewing.sid, sessions)
  return next
}

/** Drop state for sessions that no longer exist. */
export function pruneAttention(a: Attention, live: ReadonlySet<string>): Attention {
  const keep = <T>(rec: Readonly<Record<string, T>>): Readonly<Record<string, T>> => {
    const ids = Object.keys(rec)
    return ids.every((id) => live.has(id)) ? rec : Object.fromEntries(ids.filter((id) => live.has(id)).map((id) => [id, rec[id]]))
  }
  const done = keep(a.done)
  const seenExited = keep(a.seenExited)
  const snoozed = keep(a.snoozed)
  return done === a.done && seenExited === a.seenExited && snoozed === a.snoozed ? a : { done, seenExited, snoozed }
}
