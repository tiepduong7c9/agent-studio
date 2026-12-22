import type { SessionMeta } from '../../shared/acp'

// The "Recent" cards on the strip under the title bar: the sessions the user
// last looked at, newest first. The engine's lastAttachedAt only moves when a
// session is attached (a tab opened, the app restored), not when the user flips
// between tabs that are already open, so the renderer keeps its own "last
// viewed" time per session (view-prefs-store: lastViewed) and ranks by that.
// Sessions never viewed in this build fill any free slots by engine activity,
// so a fresh install still offers something.

/** How many viewed times to keep — plenty for 3 cards plus exclusions. */
export const LAST_VIEWED_KEEP = 30

/** Stamp `sid` as viewed at `now`, keeping only the newest LAST_VIEWED_KEEP. */
export function stampViewed(
  lastViewed: Record<string, number>,
  sid: string,
  now: number
): Record<string, number> {
  const next: Record<string, number> = { ...lastViewed, [sid]: now }
  const ids = Object.keys(next)
  if (ids.length <= LAST_VIEWED_KEEP) return next
  ids.sort((a, b) => next[b] - next[a])
  const kept: Record<string, number> = {}
  for (const id of ids.slice(0, LAST_VIEWED_KEEP)) kept[id] = next[id]
  return kept
}

/** Up to `limit` live sessions, most recently viewed first, skipping `exclude`
 *  (the session on screen and the ones the strip already shows). Viewed
 *  sessions always come before never-viewed ones; those are ordered by
 *  `activity` (lastAttachedAt || createdAt). */
export function pickRecent(
  sessions: readonly SessionMeta[],
  lastViewed: Readonly<Record<string, number>>,
  exclude: ReadonlySet<string>,
  activity: (s: SessionMeta) => number,
  limit = 3
): SessionMeta[] {
  const viewed: SessionMeta[] = []
  const rest: SessionMeta[] = []
  for (const s of sessions) {
    if (exclude.has(s.id)) continue
    if (lastViewed[s.id]) viewed.push(s)
    else rest.push(s)
  }
  viewed.sort((a, b) => lastViewed[b.id] - lastViewed[a.id])
  const act = (s: SessionMeta): number => activity(s) || 0
  rest.sort((a, b) => act(b) - act(a))
  return [...viewed, ...rest].slice(0, limit)
}
