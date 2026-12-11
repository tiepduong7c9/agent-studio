import { characterLabel, useSessionCharacter, type Character } from '../characters-store'
import { animalUrl } from '../characters/animals'

/** What an animated avatar is doing: busy bobs, alert wiggles, done hops once,
 *  idle breathes (CSS animations; off under prefers-reduced-motion). */
export type AvatarMotion = 'idle' | 'busy' | 'alert' | 'done'

/** A character's animal face on a round white disc. With `motion` the face
 *  is animated on the disc. */
export function CharacterAvatar({
  character,
  size = 20,
  title,
  motion
}: {
  character: Character
  size?: number
  title?: string
  motion?: AvatarMotion
}) {
  const url = animalUrl(character.look)
  return (
    <span
      className={`char-avatar${motion ? ` char-motion-${motion}` : ''}`}
      style={{ width: size, height: size }}
      title={title ?? characterTitle(character)}
    >
      {url && <img src={url} alt="" draggable={false} />}
    </span>
  )
}

/** The avatar of whichever character a session has (or the generic one). */
export function SessionAvatar({ sid, size }: { sid: string; size?: number }) {
  return <CharacterAvatar character={useSessionCharacter(sid)} size={size} />
}

/** Whether a session's title just repeats its character's name (an agent's
 *  front chat is named after the agent), so the name needn't show twice. */
export const titleRepeatsName = (c: Character, title: string): boolean =>
  !!c.name.trim() && title.trim().toLowerCase() === c.name.trim().toLowerCase()

/** "Mia · Release" — the character's name and role — or nothing for the
 *  generic character, whose sessions are named by their title alone. Given
 *  the session `title`, it also shows nothing when the title is the name. */
export function SessionCharacterName({
  sid,
  title,
  showRole = true,
  className
}: {
  sid: string
  title?: string
  showRole?: boolean
  className?: string
}) {
  const c = useSessionCharacter(sid)
  if (!c.name.trim() || (title !== undefined && titleRepeatsName(c, title))) return null
  return (
    <span className={`char-name ${className ?? ''}`}>
      {c.name.trim()}
      {showRole && c.role.trim() && <span className="char-role"> · {c.role.trim()}</span>}
    </span>
  )
}

export const characterTitle = (c: Character): string =>
  c.id === 'generic' ? 'No character assigned' : `${characterLabel(c)}${c.role.trim() ? ` · ${c.role.trim()}` : ''}`
