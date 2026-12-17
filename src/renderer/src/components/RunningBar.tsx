import { useRef } from 'react'
import type { SessionMeta } from '../../../shared/acp'
import { useSessionsStore } from '../acp/sessions-store'
import { useSessionCharacter } from '../characters-store'
import { hostLabel, projectLabel } from '../session-format'
import { CharacterAvatar, displayTitle, type AvatarMotion } from './CharacterAvatar'
import { useActiveSessions } from './SessionRoster'
import { ControllerBadge, renderTitle } from './SessionsPanel'
import { useSessionMenu } from './session-actions'
import './RunningBar.css'

// A strip under the title bar with a card per session that needs you, then
// one per running session: the character's portrait (animated), its name and
// the session title, so who is busy or waiting is visible at a glance. The
// session on screen is included and highlighted, so cards don't jump around
// as you switch. While anything needs you the whole strip turns amber; with
// only running sessions it stays blue. Needs-you lists main chats only, like
// the banner it replaces (an agent's tasks stay in the roster's Needs you
// section). Outside the board it shows while anything is running or needs
// you; on the board only while something needs you. When the cards don't fit,
// the strip scrolls sideways (the mouse wheel too).

type Lane = 'needs' | 'running'

/** What a session in the "Needs you" lane is waiting for. */
function reasonOf(s: SessionMeta, done: boolean): { text: string; motion: AvatarMotion } {
  if (s.claudeStatus === 'waiting') return { text: 'Needs approval', motion: 'alert' }
  if (s.status === 'exited') return { text: 'Exited', motion: 'alert' }
  if (done) return { text: 'Done', motion: 'done' }
  return { text: 'Needs you', motion: 'alert' }
}

function Card({
  s,
  lane,
  current,
  onOpen,
  onDelete
}: {
  s: SessionMeta
  lane: Lane
  current: boolean
  onOpen: () => void
  onDelete: () => void
}) {
  const character = useSessionCharacter(s.id)
  const done = useSessionsStore((st) => !!st.doneSessions[s.id])
  const menu = useSessionMenu(s, onDelete)
  const named = character.name.trim()
  const shortTitle = displayTitle(character, s.name).title
  const reason = lane === 'needs' ? reasonOf(s, done) : null
  const titleText = named ? (s.agentTask ? `Task · ${shortTitle}` : renderTitle(shortTitle)) : null
  return (
    <div
      className={`running-bar-card ${lane} ${current ? 'current' : ''}`}
      role="button"
      tabIndex={0}
      title={`${named ? `${named} — ` : ''}${s.name}\n${hostLabel(s.host)} › ${projectLabel(s.cwd)} — ${
        reason ? reason.text.toLowerCase() : 'running'
      }`}
      onClick={menu.editing ? undefined : onOpen}
      onContextMenu={menu.open}
      onKeyDown={(e) => {
        if (e.key === 'Enter' && !menu.editing) onOpen()
      }}
    >
      <span className={`running-bar-dot ${lane}`} />
      <CharacterAvatar character={character} size={18} title="" motion={reason ? reason.motion : 'busy'} />
      {menu.editing ? (
        <input
          className="running-bar-rename"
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
        // One line, as on the old bar's cards: name, then the title (or what a
        // needs-you session waits for) muted.
        <span className="running-bar-name">
          <span className="running-bar-char">{named || renderTitle(s.name)}</span>
          {menu.busy ? (
            <span className="running-bar-sub"> {menu.busy}…</span>
          ) : reason ? (
            <span className="running-bar-sub">
              {' '}
              <span className="running-bar-reason">{reason.text}</span>
              {titleText && <> · {titleText}</>}
            </span>
          ) : (
            titleText && <span className="running-bar-sub"> {titleText}</span>
          )}
        </span>
      )}
      <ControllerBadge s={s} />
      {menu.node}
    </div>
  )
}

export function RunningBar({
  sessions,
  currentSid,
  onBoard,
  onSelectSession,
  onDeleteSession
}: {
  sessions: SessionMeta[]
  currentSid: string | null
  /** The sessions board is open: show only while something needs you. */
  onBoard: boolean
  onSelectSession: (sid: string) => void
  onDeleteSession: (sid: string) => void
}) {
  const active = useActiveSessions(sessions, null)
  // Main sessions only: an agent's task sessions stay in the roster's Needs you
  // section but don't crowd the strip (they'd read as the agent twice).
  const needs = active.needs.filter((s) => !s.agentTask)
  const running = active.running
  const listRef = useRef<HTMLDivElement>(null)
  if (onBoard ? !needs.length : !needs.length && !running.length) return null
  const card = (s: SessionMeta, lane: Lane) => (
    <Card
      key={s.id}
      s={s}
      lane={lane}
      current={s.id === currentSid}
      onOpen={() => onSelectSession(s.id)}
      onDelete={() => onDeleteSession(s.id)}
    />
  )
  // As on the old bar: each group's label sits in front of its cards.
  return (
    <div
      className={`running-bar ${needs.length ? 'has-needs' : ''}`}
      ref={listRef}
      onWheel={(e) => {
        // A plain mouse wheel scrolls the strip sideways.
        const el = listRef.current
        if (el && e.deltaY && !e.deltaX) el.scrollLeft += e.deltaY
      }}
    >
      {needs.length > 0 && (
        <>
          <span className="running-bar-label needs">
            Needs you<span className="running-bar-label-count">{needs.length}</span>
          </span>
          {needs.map((s) => card(s, 'needs'))}
        </>
      )}
      {running.length > 0 && (
        <>
          {needs.length > 0 && <span className="running-bar-sep" />}
          <span className="running-bar-label running">
            Running<span className="running-bar-label-count">{running.length}</span>
          </span>
          {running.map((s) => card(s, 'running'))}
        </>
      )}
    </div>
  )
}
