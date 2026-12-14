import { create } from 'zustand'
import type { ClaudeStatus, ProjectConversations, SessionMeta } from '../../../shared/acp'
import {
  applySessions,
  markViewed,
  needsYouList,
  pruneAttention,
  type Attention,
  type Viewing
} from '../needs-you'

// Live session list, kept in sync with the engine via window.studio.acp.onSessions.

export type EngineStatus = 'connected' | 'reconnecting' | 'lost'

interface SessionsStore {
  sessions: SessionMeta[]
  /** All discovered projects + their conversations across connected hosts.
   *  This is the on-disk history (~/.claude/projects), independent of the live
   *  sessions the daemon manages. */
  projects: ProjectConversations[]
  /** Transport health per host key ('local' | `ssh:<host>`); absent = connected.
   *  Several hosts can be connected at once, so status is tracked per host. */
  engineStatus: Record<string, EngineStatus>
  /** Sessions that finished a turn while the user wasn't watching them — an
   *  "unread completion" marker shown as a "done" status until the session is
   *  viewed. The value is the completion time (ms epoch), so the row can show
   *  how long ago the turn finished. Per-viewer UI state, deliberately kept out
   *  of the engine's shared claudeStatus (which can't know which session this
   *  window is looking at). See needs-you.ts. */
  doneSessions: Record<string, number>
  /** Exited sessions already looked at — they no longer need you. */
  seenExited: Record<string, true>
  /** Waiting prompts put off with "Later" on the board (app lifetime only). */
  snoozed: Record<string, true>
  setSessions: (sessions: SessionMeta[]) => void
  setProjects: (projects: ProjectConversations[]) => void
  setHostStatus: (hostKey: string, status: EngineStatus) => void
  /** Fold a new session list into done / seen-exited / snoozed. */
  applyAttention: (prev: ReadonlyMap<string, ClaudeStatus | undefined>, viewing: Viewing) => void
  /** The user is looking at this session. */
  markViewed: (sid: string) => void
  snooze: (sid: string) => void
  pruneAttention: (live: ReadonlySet<string>) => void
}

const attentionOf = (s: SessionsStore): Attention => ({
  done: s.doneSessions,
  seenExited: s.seenExited,
  snoozed: s.snoozed
})

/** Store patch for a new attention state (nothing when unchanged). */
function patch(s: SessionsStore, next: Attention): Partial<SessionsStore> {
  if (next.done === s.doneSessions && next.seenExited === s.seenExited && next.snoozed === s.snoozed) return {}
  return {
    doneSessions: next.done as Record<string, number>,
    seenExited: next.seenExited as Record<string, true>,
    snoozed: next.snoozed as Record<string, true>
  }
}

export const useSessionsStore = create<SessionsStore>((set) => ({
  sessions: [],
  projects: [],
  engineStatus: {},
  doneSessions: {},
  seenExited: {},
  snoozed: {},
  setSessions: (sessions) => set({ sessions }),
  setProjects: (projects) => set({ projects }),
  setHostStatus: (hostKey, status) =>
    set((s) => ({ engineStatus: { ...s.engineStatus, [hostKey]: status } })),
  applyAttention: (prev, viewing) =>
    set((s) => patch(s, applySessions(attentionOf(s), prev, s.sessions, viewing, Date.now()))),
  markViewed: (sid) => set((s) => patch(s, markViewed(attentionOf(s), sid, s.sessions))),
  snooze: (sid) => set((s) => (s.snoozed[sid] ? {} : { snoozed: { ...s.snoozed, [sid]: true } })),
  pruneAttention: (live) => set((s) => patch(s, pruneAttention(attentionOf(s), live)))
}))

/** The attention state, for the needs-you helpers in needs-you.ts. */
export function useAttention(): Attention {
  const done = useSessionsStore((s) => s.doneSessions)
  const seenExited = useSessionsStore((s) => s.seenExited)
  const snoozed = useSessionsStore((s) => s.snoozed)
  return { done, seenExited, snoozed }
}

/** Sessions that need you, in list order. */
export function useNeedsYou(sessions: SessionMeta[]): SessionMeta[] {
  return needsYouList(sessions, useAttention())
}
