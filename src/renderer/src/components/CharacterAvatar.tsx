import type { ReactNode } from 'react'
import { characterLabel, useSessionCharacter, type Character } from '../characters-store'
import { animalUrl } from '../characters/animals'
import { displayTitle } from '../characters/display-title'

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

// displayTitle lives in a plain .ts module so it can be unit-tested under Node.
export { displayTitle }

/** The character's name, then the session title (shortened by displayTitle);
 *  the name is left out when the title is just the name. The name is muted
 *  text and a "·" by default, or with `chip` a neutral chip (char-chip).
 *  `render` draws the title text; `offset` is where it starts in the full one. */
export function CharacterTitle({
  sid,
  title,
  render,
  nameClassName = 'char-name',
  titleClassName,
  chip
}: {
  sid: string
  title: string
  render: (text: string, offset: number) => ReactNode
  nameClassName?: string
  titleClassName?: string
  chip?: boolean
}) {
  const d = displayTitle(useSessionCharacter(sid), title)
  return (
    <>
      {d.name && chip && <span className="char-chip">{d.name}</span>}
      {d.name && !chip && (
        <>
          <span className={nameClassName}>{d.name}</span>
          <span className="char-title-sep">·</span>
        </>
      )}
      <span className={titleClassName}>{render(d.title, d.offset)}</span>
    </>
  )
}

/** "Mia · Release" — the character's name and role — or nothing for the
 *  generic character, whose sessions are named by their title alone. */
export function SessionCharacterName({ sid, className }: { sid: string; className?: string }) {
  const c = useSessionCharacter(sid)
  if (!c.name.trim()) return null
  return (
    <span className={`char-name ${className ?? ''}`}>
      {c.name.trim()}
      {c.role.trim() && <span className="char-role"> · {c.role.trim()}</span>}
    </span>
  )
}

export const characterTitle = (c: Character): string =>
  c.id === 'generic' ? 'No character assigned' : `${characterLabel(c)}${c.role.trim() ? ` · ${c.role.trim()}` : ''}`
