// How the roster's Team section groups sessions by character, so an agent's
// task sessions are always listed under a header for that agent.
// Pure (no React, no stores) so scripts/check-roster-groups.mjs can test it.

import type { SessionMeta } from '../../shared/acp'

/** Where a session already appears above the Team section. Running sessions
 *  aren't one: they have the strip under the title bar and stay in Team. */
export type ActiveLane = 'needs' | 'scheduled'

/** What heads one character's group. */
export type TeamHead =
  /** Its own session rows, listed in Team (an agent's front chat, or the
   *  sessions of a plain character). */
  | { kind: 'sessions'; sessions: SessionMeta[] }
  /** The agent's front chat is listed in an active section above; a compact
   *  header stands in for it and opens it. */
  | { kind: 'elsewhere'; session: SessionMeta; lane: ActiveLane }
  /** An agent with no front chat on this machine: "Not running · click to start". */
  | { kind: 'agent' }
  /** A character with only task sessions and no agent behind it: just a label. */
  | { kind: 'label' }

export interface TeamGroup {
  characterId: string
  head: TeamHead
  /** Task sessions listed in Team, nested under the head. */
  tasks: SessionMeta[]
}

export interface TeamInput {
  sessions: SessionMeta[]
  /** Sessions shown in Needs you / Scheduled, by id. */
  active: Map<string, ActiveLane>
  characters: { id: string; agent?: { id: string } | null }[]
  /** Session id → character id. */
  assignments: Record<string, string | undefined>
  /** Recency key (ms): orders sessions within a group and the groups
   *  themselves, most recent first. NaN or 0 counts as no activity. */
  activity: (s: SessionMeta) => number
}

const LANE_ORDER: ActiveLane[] = ['needs', 'scheduled']

/** Team groups, most recently active first (character-list order among
 *  groups with equal or no activity). Every session with a character that
 *  isn't in an active section lands in exactly one group; every agent gets a
 *  group even with nothing in Team, unless its front chat is active and it has
 *  no tasks left here. */
export function buildTeamGroups({ sessions, active, characters, assignments, activity }: TeamInput): TeamGroup[] {
  const byActivity = (a: SessionMeta, b: SessionMeta): number => activity(b) - activity(a)
  const groups: TeamGroup[] = []
  for (const c of characters) {
    const mine = sessions.filter((s) => assignments[s.id] === c.id)
    const fronts = mine.filter((s) => !s.agentTask)
    const own = fronts.filter((s) => !active.has(s.id)).sort(byActivity)
    const tasks = mine.filter((s) => s.agentTask && !active.has(s.id)).sort(byActivity)
    let head: TeamHead
    if (own.length) head = { kind: 'sessions', sessions: own }
    else if (fronts.length) {
      if (!tasks.length) continue
      // Several active front chats: point at the most urgent one.
      const lane = (s: SessionMeta): number => LANE_ORDER.indexOf(active.get(s.id)!)
      const session = [...fronts].sort((a, b) => lane(a) - lane(b) || byActivity(a, b))[0]
      head = { kind: 'elsewhere', session, lane: active.get(session.id)! }
    } else if (c.agent) head = { kind: 'agent' }
    else if (tasks.length) head = { kind: 'label' }
    else continue
    groups.push({ characterId: c.id, head, tasks })
  }
  // Most recently active group first: the newest of its head session(s) and
  // its tasks. Groups with no activity (e.g. "Not running" agents) go last.
  // sort() is stable, so ties keep character-list order.
  const latest = (g: TeamGroup): number => {
    const shown = [
      ...(g.head.kind === 'sessions' ? g.head.sessions : g.head.kind === 'elsewhere' ? [g.head.session] : []),
      ...g.tasks,
    ]
    let t = 0
    for (const s of shown) {
      const v = activity(s)
      if (Number.isFinite(v) && v > t) t = v
    }
    return t
  }
  const keyed = groups.map((g) => ({ g, t: latest(g) }))
  keyed.sort((a, b) => b.t - a.t)
  return keyed.map((k) => k.g)
}

/** The Team count: session rows plus agents that aren't running (stand-in
 *  headers for an active front chat aren't counted twice). */
export function teamCount(groups: TeamGroup[]): number {
  let n = 0
  for (const g of groups) {
    n += g.tasks.length
    if (g.head.kind === 'sessions') n += g.head.sessions.length
    else if (g.head.kind === 'agent') n += 1
  }
  return n
}
