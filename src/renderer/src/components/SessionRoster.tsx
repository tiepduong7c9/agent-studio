import { useState } from 'react'
import { ArrowUp, ChevronRight, MoreHorizontal, Plus, SquareKanban } from 'lucide-react'
import type { SessionMeta } from '../../../shared/acp'
import { useAttention, useSessionsStore } from '../acp/sessions-store'
import { useCharactersStore, useSessionCharacter, type Character } from '../characters-store'
import { isSnoozed, laneFor } from '../needs-you'
import { buildTeamGroups, teamCount, type ActiveLane } from '../roster-groups'
import { hostLabel, projectLabel, relTime, scheduleLabel, scheduleShort, sessionActivity } from '../session-format'
import { CharacterAvatar, displayTitle, type AvatarMotion } from './CharacterAvatar'
import { renderTitle } from './SessionsPanel'
import { useSessionMenu } from './session-actions'
import { useAgentSettingsStore } from './AgentSettingsDialog'
import { useAgentTransferStore } from './AgentTransferDialog'
import { ContextMenu, type MenuItem } from './ContextMenu'
import './SessionRoster.css'

// A roster down the right of the session view: every session that needs you
// (or has a loop / scheduled job armed), by face, so you can hop between them
// without opening the board, then the rest of your team (every session with a
// character, so they never drop off the list, grouped per character with an
// agent's tasks nested under it; see roster-groups.ts), then the most recently used of
// the rest. The
// session on screen is included and highlighted. The title bar's toggle
// hides it.

/** How many recently used sessions to list below the active ones. */
const RECENT_LIMIT = 12

/** Sessions to surface: waiting on you (minus ones snoozed on the board), then
 *  running. Kept in session-list order rather than by activity, so rows don't
 *  reshuffle each time you switch sessions. */
export function useActiveSessions(sessions: SessionMeta[], excludeSid: string | null) {
  const attention = useAttention()
  const needs: SessionMeta[] = []
  const running: SessionMeta[] = []
  const scheduled: SessionMeta[] = []
  for (const s of sessions) {
    if (s.id === excludeSid) continue
    // A snoozed prompt drops out of "Needs you" but isn't running either.
    if (isSnoozed(s, attention)) continue
    const lane = laneFor(s, attention)
    if (lane === 'needs') needs.push(s)
    else if (lane === 'running') running.push(s)
    else if (lane === 'scheduled') scheduled.push(s)
  }
  return { needs, running, scheduled }
}

function statusOf(s: SessionMeta, done: boolean, active: boolean): { cls: string; text: string; motion?: AvatarMotion } {
  // Recent (inactive) rows: when they were last used, and a still portrait.
  if (!active) {
    // A finished agent task you haven't opened: its agent has the result, so
    // just a quiet marker, not "Needs you" (needs-you.ts).
    if (done) return { cls: 'done', text: 'Done · not viewed' }
    const when = relTime(sessionActivity(s))
    return { cls: 'idle', text: `${s.status === 'suspended' ? 'Suspended' : 'Idle'}${when ? ` · ${when}` : ''}` }
  }
  if (s.claudeStatus === 'waiting') return { cls: 'needs', text: 'Needs your approval', motion: 'alert' }
  if (s.status === 'exited') return { cls: 'needs', text: 'Exited', motion: 'alert' }
  if (done) return { cls: 'done', text: 'Done · not viewed', motion: 'done' }
  if (s.claudeStatus !== 'working' && s.schedule) return { cls: 'scheduled', text: scheduleShort(s.schedule), motion: 'idle' }
  return { cls: 'running', text: 'Running', motion: 'busy' }
}

function Row({
  s,
  current,
  active,
  nested,
  onOpen,
  onDelete
}: {
  s: SessionMeta
  current: boolean
  /** Needs you, running or scheduled (animated); otherwise a recent session. */
  active: boolean
  /** An agent's task, listed under the agent. */
  nested?: boolean
  onOpen: () => void
  onDelete: () => void
}) {
  const character = useSessionCharacter(s.id)
  const done = useSessionsStore((st) => !!st.doneSessions[s.id])
  const menu = useSessionMenu(s, onDelete)
  const status = statusOf(s, done, active)
  const named = character.name.trim()
  // The title without the "Agent · " prefix an agent's sessions are named with.
  const shortTitle = displayTitle(character, s.name).title
  return (
    <div
      className={`roster-row ${current ? 'current' : ''} ${nested ? 'task' : ''}`}
      role="button"
      tabIndex={0}
      title={`${named ? `${named} — ` : ''}${s.name}\n${hostLabel(s.host)} › ${projectLabel(s.cwd)}${
        s.schedule ? `\n${scheduleLabel(s.schedule)}` : ''
      }`}
      onClick={menu.editing ? undefined : onOpen}
      onContextMenu={menu.open}
      onKeyDown={(e) => {
        if (e.key === 'Enter' && !menu.editing) onOpen()
      }}
    >
      <span className="roster-avatar">
        <CharacterAvatar character={character} size={nested ? 24 : 36} title="" motion={status.motion} />
        <span className={`roster-dot ${status.cls}`} />
      </span>
      <span className="roster-text">
        {menu.editing ? (
          <input
            className="roster-rename"
            defaultValue={s.name}
            autoFocus
            spellCheck={false}
            onClick={(e) => e.stopPropagation()}
            onKeyDown={(e) => {
              e.stopPropagation()
              if (e.key === 'Enter') menu.commitRename(e.currentTarget.value)
              else if (e.key === 'Escape') menu.cancelRename()
            }}
            onBlur={(e) => menu.commitRename(e.currentTarget.value)}
          />
        ) : (
          <span className="roster-name">{nested ? renderTitle(shortTitle) : named || renderTitle(s.name)}</span>
        )}
        {named && !nested && <span className="roster-sub">{s.agentTask ? `Task · ${shortTitle}` : renderTitle(shortTitle)}</span>}
        <span className={`roster-status ${status.cls}`}>{menu.busy ? `${menu.busy}…` : status.text}</span>
      </span>
      {menu.node}
    </div>
  )
}

// An agent whose front chat is gone (closed, or never opened on this machine):
// still on the team, and clicking it starts a fresh front chat.
function AgentRow({ character, onOpen }: { character: Character; onOpen: () => void }) {
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null)
  const agent = character.agent
  const items: MenuItem[] = agent
    ? [
        { label: 'Agent settings…', run: () => useAgentSettingsStore.getState().open(agent.id, agent.host ?? null) },
        { label: 'Export…', run: () => useAgentTransferStore.getState().openExport(agent.id, agent.host ?? null) },
        { label: 'Copy to host…', run: () => useAgentTransferStore.getState().openCopy(agent.id, agent.host ?? null) },
        { separator: true },
        { label: 'Delete agent…', run: () => useAgentSettingsStore.getState().askDelete(agent.id, agent.host ?? null) }
      ]
    : []
  return (
    <div
      className="roster-row"
      role="button"
      tabIndex={0}
      title={`${character.name}\n${hostLabel(character.agent?.host ?? null)} · agent`}
      onClick={onOpen}
      onContextMenu={(e) => {
        e.preventDefault()
        e.stopPropagation()
        if (agent) setMenu({ x: e.clientX, y: e.clientY })
      }}
      onKeyDown={(e) => {
        if (e.key === 'Enter') onOpen()
      }}
    >
      <span className="roster-avatar">
        <CharacterAvatar character={character} size={36} title="" />
      </span>
      <span className="roster-text">
        <span className="roster-name">{character.name}</span>
        <span className="roster-status">Not running · click to start</span>
      </span>
      {menu && (
        // Portaled, but React events still bubble here: keep the menu's clicks
        // from also opening the agent.
        <div style={{ display: 'contents' }} onClick={(e) => e.stopPropagation()}>
          <ContextMenu x={menu.x} y={menu.y} items={items} onClose={() => setMenu(null)} />
        </div>
      )}
    </div>
  )
}

const LANE_LABEL: Record<ActiveLane, string> = { needs: 'Needs you', scheduled: 'Scheduled' }

// Heads an agent's tasks when its front chat is listed in a section above
// (clicking opens the front chat), or for a character with no front chat to
// open at all (just a label). Keeps tasks from reading as the previous agent's.
function AgentHeader({ character, lane, onOpen }: { character: Character; lane?: ActiveLane; onOpen?: () => void }) {
  const text = lane ? `${LANE_LABEL[lane]} · listed above` : 'Tasks'
  const avatar = (
    <span className="roster-avatar roster-head-avatar">
      <CharacterAvatar character={character} size={24} title="" />
    </span>
  )
  if (!onOpen)
    return (
      <div className="roster-row roster-agent-head static">
        {avatar}
        <span className="roster-text">
          <span className="roster-name">{character.name}</span>
          <span className="roster-status">{text}</span>
        </span>
      </div>
    )
  return (
    <div
      className="roster-row roster-agent-head"
      role="button"
      tabIndex={0}
      title={`${character.name}: front chat is under ${lane ? LANE_LABEL[lane] : 'a section'} above. Click to open it.`}
      onClick={onOpen}
      onKeyDown={(e) => {
        if (e.key === 'Enter') onOpen()
      }}
    >
      {avatar}
      <span className="roster-text">
        <span className="roster-name">{character.name}</span>
        <span className={`roster-status ${lane ?? ''}`}>
          <ArrowUp size={11} className="roster-head-arrow" />
          {text}
        </span>
      </span>
    </div>
  )
}

export function SessionRoster({
  width,
  sessions,
  currentSid,
  onSelectSession,
  onDeleteSession,
  onOpenBoard,
  onNewAgent,
  onOpenAgent
}: {
  width: number
  sessions: SessionMeta[]
  currentSid: string | null
  onSelectSession: (sid: string) => void
  onDeleteSession: (sid: string) => void
  /** Open the sessions board. */
  onOpenBoard: () => void
  /** Start creating a new agent. */
  onNewAgent: () => void
  /** Open (or restart) an agent's front chat, for one with no live session. */
  onOpenAgent: (character: Character) => void
}) {
  // Running sessions have their own strip under the title bar (RunningBar), so
  // here they stay in their usual place in Team / Recent, marked as running.
  const { needs, running, scheduled } = useActiveSessions(sessions, null)
  const [teamMenu, setTeamMenu] = useState<{ x: number; y: number } | null>(null)
  const runningIds = new Set(running.map((s) => s.id))
  const characters = useCharactersStore((st) => st.characters)
  const assignments = useCharactersStore((st) => st.assignments)
  const active = new Map<string, ActiveLane>()
  for (const s of needs) active.set(s.id, 'needs')
  for (const s of scheduled) active.set(s.id, 'scheduled')
  // Sessions with a character always stay listed, grouped by character in
  // character-list order; an agent's tasks always sit under a header for it.
  const groups = buildTeamGroups({ sessions, active, characters, assignments, activity: sessionActivity })
  const byId = new Map(characters.map((c) => [c.id, c]))
  const shown = new Set(active.keys())
  for (const g of groups) {
    if (g.head.kind === 'sessions') for (const s of g.head.sessions) shown.add(s.id)
    for (const s of g.tasks) shown.add(s.id)
  }
  const recent = sessions
    .filter((s) => !shown.has(s.id))
    .sort((a, b) => sessionActivity(b) - sessionActivity(a))
    .slice(0, RECENT_LIMIT)
  const count = teamCount(groups)
  const row = (s: SessionMeta, active: boolean, nested = false) => (
    <Row
      key={s.id}
      s={s}
      current={s.id === currentSid}
      active={active || runningIds.has(s.id)}
      nested={nested}
      onOpen={() => onSelectSession(s.id)}
      onDelete={() => onDeleteSession(s.id)}
    />
  )
  return (
    <aside className="session-roster" style={{ width }}>
      <div className="roster-header">
        <span className="roster-title">Sessions</span>
      </div>
      <div className="roster-list">
        <button className="roster-shortcut" onClick={onOpenBoard}>
          <span className="roster-shortcut-icon">
            <SquareKanban size={18} />
          </span>
          <span className="roster-text">
            <span className="roster-name">Open the board</span>
            <span className="roster-sub">Every session at a glance</span>
          </span>
          <ChevronRight size={15} className="roster-shortcut-chevron" />
        </button>
        {needs.length > 0 && (
          <>
            <div className="roster-group needs">
              Needs you <span className="roster-count">{needs.length}</span>
            </div>
            {needs.map((s) => row(s, true))}
          </>
        )}
        {scheduled.length > 0 && (
          <>
            <div className="roster-group scheduled">
              Scheduled <span className="roster-count">{scheduled.length}</span>
            </div>
            {scheduled.map((s) => row(s, true))}
          </>
        )}
        {!needs.length && !scheduled.length && <div className="roster-empty">Nothing waiting on you.</div>}
        <div className="roster-group recent roster-group-team">
          Team {count > 0 && <span className="roster-count">{count}</span>}
          <button
            className="roster-group-add"
            title="More…"
            onClick={(e) => {
              const r = e.currentTarget.getBoundingClientRect()
              setTeamMenu({ x: r.left, y: r.bottom + 2 })
            }}
          >
            <MoreHorizontal size={14} />
          </button>
          <button className="roster-group-add" title="New agent" onClick={onNewAgent}>
            <Plus size={14} />
          </button>
        </div>
        {teamMenu && (
          <ContextMenu
            x={teamMenu.x}
            y={teamMenu.y}
            items={[
              { label: 'New agent…', run: onNewAgent },
              { label: 'Import agent…', run: () => useAgentTransferStore.getState().openImport() }
            ]}
            onClose={() => setTeamMenu(null)}
          />
        )}
        {groups.map((g) => {
          const c = byId.get(g.characterId)!
          const h = g.head
          return (
            <div key={g.characterId} className="roster-team-group">
              {h.kind === 'sessions' && h.sessions.map((s) => row(s, false))}
              {h.kind === 'elsewhere' && (
                <AgentHeader character={c} lane={h.lane} onOpen={() => onSelectSession(h.session.id)} />
              )}
              {h.kind === 'agent' && <AgentRow character={c} onOpen={() => onOpenAgent(c)} />}
              {h.kind === 'label' && <AgentHeader character={c} />}
              {g.tasks.length > 0 && <div className="roster-tasks">{g.tasks.map((s) => row(s, false, true))}</div>}
            </div>
          )
        })}
        {recent.length > 0 && (
          <>
            <div className="roster-group recent">Recent</div>
            {recent.map((s) => row(s, false))}
          </>
        )}
      </div>
    </aside>
  )
}
