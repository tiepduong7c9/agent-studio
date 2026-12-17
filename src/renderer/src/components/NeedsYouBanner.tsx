import { Fragment, useEffect, useState } from 'react'
import type { SessionMeta } from '../../../shared/acp'
import { useSessionsStore } from '../acp/sessions-store'
import { GENERIC_CHARACTER, useCharactersStore } from '../characters-store'
import { Banner } from './Banner'
import { displayTitle } from './CharacterAvatar'
import { useActiveSessions } from './SessionRoster'

/** How many sessions are named before "+N". */
const NAMED = 2

/** What a session in the "Needs you" lane is waiting for, as in the roster. */
function reasonOf(s: SessionMeta, done: boolean): string {
  if (s.claudeStatus === 'waiting') return 'approval'
  if (s.status === 'exited') return 'exited'
  return done ? 'done' : ''
}

/** An orange strip under the title bar while any session needs you — the
 *  roster's "Needs you" list minus agent task sessions. Dismissing
 *  it hides it until a session that wasn't in the list joins it. */
export function NeedsYouBanner({
  sessions,
  currentSid,
  onOpenSession
}: {
  sessions: SessionMeta[]
  currentSid: string | null
  onOpenSession: (sid: string) => void
}) {
  // Main sessions only: an agent's task sessions stay in the roster's Needs you
  // section but don't crowd the banner (they'd read as the agent twice).
  const needs = useActiveSessions(sessions, null).needs.filter((s) => !s.agentTask)
  const doneSessions = useSessionsStore((s) => s.doneSessions)
  const characters = useCharactersStore((s) => s.characters)
  const assignments = useCharactersStore((s) => s.assignments)
  const [dismissed, setDismissed] = useState<ReadonlySet<string>>(() => new Set())

  // Forget dismissed sessions once they leave the list, so they count as new
  // if they come back.
  const needsKey = needs.map((s) => s.id).join('\n')
  useEffect(() => {
    const ids = new Set(needsKey ? needsKey.split('\n') : [])
    setDismissed((prev) => {
      const kept = [...prev].filter((id) => ids.has(id))
      return kept.length === prev.size ? prev : new Set(kept)
    })
  }, [needsKey])

  if (!needs.length || needs.every((s) => dismissed.has(s.id))) return null

  const label = (s: SessionMeta): string => {
    const id = assignments[s.id]
    const character = (id && characters.find((c) => c.id === id)) || GENERIC_CHARACTER
    return character.name.trim() || displayTitle(character, s.name).title
  }
  const named = needs.slice(0, NAMED)
  const more = needs.length - named.length
  // "Next" goes to the one after the session on screen, wrapping round.
  const at = needs.findIndex((s) => s.id === currentSid)
  const next = needs[(at + 1) % needs.length]
  const single = needs.length === 1
  const fullText = needs
    .map((s) => {
      const reason = reasonOf(s, !!doneSessions[s.id])
      return `${label(s)}${reason ? ` (${reason})` : ''}`
    })
    .join('\n')

  return (
    <Banner
      tone="warning"
      title={fullText}
      onClick={single ? () => onOpenSession(needs[0].id) : undefined}
      onDismiss={() => setDismissed(new Set(needs.map((s) => s.id)))}
      dismissTitle="Hide until another session needs you"
    >
      <span className="banner-text">
        <strong>
          {needs.length} {single ? 'session needs' : 'sessions need'} you:
        </strong>{' '}
        {named.map((s, i) => {
          const reason = reasonOf(s, !!doneSessions[s.id])
          return (
            <Fragment key={s.id}>
              {i > 0 && ', '}
              <button
                className="banner-link"
                onClick={(e) => {
                  e.stopPropagation()
                  onOpenSession(s.id)
                }}
              >
                {label(s)}
              </button>
              {reason && <span className="banner-muted"> · {reason}</span>}
            </Fragment>
          )
        })}
        {more > 0 && <span className="banner-muted"> +{more}</span>}
      </span>
      <button
        className="banner-action"
        onClick={(e) => {
          e.stopPropagation()
          onOpenSession(next.id)
        }}
      >
        {single ? 'Show' : 'Next'}
      </button>
    </Banner>
  )
}
