import { useRef } from 'react'
import type { SessionMeta } from '../../../shared/acp'
import { useSessionsStore } from '../acp/sessions-store'
import { useSessionCharacter } from '../characters-store'
import { pickRecent } from '../recent-sessions'
import { hostLabel, projectLabel, relTime, sessionActivity } from '../session-format'
import { useViewPrefsStore } from '../view-prefs-store'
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
// section). At the right end, in grey, the sessions you last looked at
// (recent-sessions.ts), minus the one on screen and any already on the strip,
// for quick switching back. Outside the board it shows while anything is
// running, needs you, or there's a recent session to offer; on the board only
// while something needs you (and without Recent). Running and needs-you cards
// have priority for space: the recent ones shrink and drop off first, then
// the lanes scroll sideways (the mouse wheel too).

type Lane = 'needs' | 'running' | 'recent'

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
  const viewedAt = useViewPrefsStore((st) => st.lastViewed[s.id])
  const recentWhen = relTime(viewedAt || sessionActivity(s))
  const recentText = `${viewedAt ? 'viewed' : 'used'} ${recentWhen === 'now' ? 'just now' : `${recentWhen} ago`}`
  return (
    <div
      className={`running-bar-card ${lane} ${current ? 'current' : ''}`}
      role="button"
      tabIndex={0}
      title={`${named ? `${named} — ` : ''}${s.name}\n${hostLabel(s.host)} › ${projectLabel(s.cwd)} — ${
        reason ? reason.text.toLowerCase() : lane === 'recent' ? recentText : 'running'
      }`}
      onClick={menu.editing ? undefined : onOpen}
      onContextMenu={menu.open}
      onKeyDown={(e) => {
        if (e.key === 'Enter' && !menu.editing) onOpen()
      }}
    >
      {lane !== 'recent' && <span className={`running-bar-dot ${lane}`} />}
      <CharacterAvatar
        character={character}
        size={18}
        title=""
        motion={reason ? reason.motion : lane === 'recent' ? undefined : 'busy'}
      />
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
  const lastViewed = useViewPrefsStore((s) => s.lastViewed)
  // Recent: the last sessions you looked at, minus the one on screen and any
  // already on the strip. Not on the board, which shows everyone anyway.
  const shown = new Set([...needs, ...running].map((s) => s.id))
  if (currentSid) shown.add(currentSid)
  const recent = onBoard ? [] : pickRecent(sessions, lastViewed, shown, sessionActivity)
  const listRef = useRef<HTMLDivElement>(null)
  if (onBoard ? !needs.length : !needs.length && !running.length && !recent.length) return null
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
  const busy = needs.length > 0 || running.length > 0
  return (
    <div className={`running-bar ${needs.length ? 'has-needs' : busy ? '' : 'only-recent'}`}>
      <div
        className="running-bar-lanes"
        ref={listRef}
        onWheel={(e) => {
          // A plain mouse wheel scrolls the lanes sideways.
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
      {/* Takes only the room the lanes leave; its cards shrink, then drop off
          from the oldest (RunningBar.css, container queries). */}
      {recent.length > 0 && (
        <div className="running-bar-recent">
          <div className="running-bar-recent-row">
            <span className="running-bar-label recent">Recent</span>
            {recent.map((s) => card(s, 'recent'))}
          </div>
        </div>
      )}
    </div>
  )
}
