import { useRef } from 'react'
import type { SessionMeta } from '../../../shared/acp'
import { useSessionCharacter } from '../characters-store'
import { hostLabel, projectLabel } from '../session-format'
import { CharacterAvatar, displayTitle } from './CharacterAvatar'
import { useActiveSessions } from './SessionRoster'
import { ControllerBadge, renderTitle } from './SessionsPanel'
import { useSessionMenu } from './session-actions'
import './RunningBar.css'

// A strip under the title bar listing every running session as a card: the
// character's portrait (animated), its name and the session title, so who is
// busy is visible at a glance from anywhere but the board. The session on
// screen is included and highlighted, so cards don't jump around as you switch.
// Only running sessions: needs-you has its banner and the roster, idle ones
// the roster's Team and Recent. Shows only while something is running; when
// the cards don't fit, the strip scrolls sideways (the mouse wheel too).

function Card({
  s,
  current,
  onOpen,
  onDelete
}: {
  s: SessionMeta
  current: boolean
  onOpen: () => void
  onDelete: () => void
}) {
  const character = useSessionCharacter(s.id)
  const menu = useSessionMenu(s, onDelete)
  const named = character.name.trim()
  const shortTitle = displayTitle(character, s.name).title
  return (
    <div
      className={`running-bar-card ${current ? 'current' : ''}`}
      role="button"
      tabIndex={0}
      title={`${named ? `${named} — ` : ''}${s.name}\n${hostLabel(s.host)} › ${projectLabel(s.cwd)} — running`}
      onClick={menu.editing ? undefined : onOpen}
      onContextMenu={menu.open}
      onKeyDown={(e) => {
        if (e.key === 'Enter' && !menu.editing) onOpen()
      }}
    >
      <span className="running-bar-avatar">
        <CharacterAvatar character={character} size={26} title="" motion="busy" />
        <span className="running-bar-dot" />
      </span>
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
        <span className="running-bar-text">
          <span className="running-bar-name">{named || renderTitle(s.name)}</span>
          <span className="running-bar-sub">
            {menu.busy ? `${menu.busy}…` : named ? (s.agentTask ? `Task · ${shortTitle}` : renderTitle(shortTitle)) : 'Running'}
          </span>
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
  onSelectSession,
  onDeleteSession
}: {
  sessions: SessionMeta[]
  currentSid: string | null
  onSelectSession: (sid: string) => void
  onDeleteSession: (sid: string) => void
}) {
  const { running } = useActiveSessions(sessions, null)
  const listRef = useRef<HTMLDivElement>(null)
  if (!running.length) return null
  return (
    <div className="running-bar">
      <span className="running-bar-label">
        <span className="running-bar-label-dot" />
        Running<span className="running-bar-label-count">{running.length}</span>
      </span>
      <div
        className="running-bar-list"
        ref={listRef}
        onWheel={(e) => {
          // A plain mouse wheel scrolls the strip sideways.
          const el = listRef.current
          if (el && e.deltaY && !e.deltaX) el.scrollLeft += e.deltaY
        }}
      >
        {running.map((s) => (
          <Card
            key={s.id}
            s={s}
            current={s.id === currentSid}
            onOpen={() => onSelectSession(s.id)}
            onDelete={() => onDeleteSession(s.id)}
          />
        ))}
      </div>
    </div>
  )
}
