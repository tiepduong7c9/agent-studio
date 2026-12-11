import type { CSSProperties } from 'react'
import { characterLabel, useSessionCharacter, type Character } from '../characters-store'
import { animalUrl } from '../characters/animals'

/** What an animated avatar is doing: busy bobs, alert wiggles, done hops once,
 *  idle breathes (CSS animations; off under prefers-reduced-motion). */
export type AvatarMotion = 'idle' | 'busy' | 'alert' | 'done'

/** A character's animal face on a round white disc inside a thin ring of its
 *  accent colour. With `motion` the face is animated on the disc. */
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
  const style = {
    width: size,
    height: size,
    '--char-accent': character.accent,
    // Thin but clear: 2px at 32px, never under 1.5px or over 4px.
    '--char-ring': `${Math.min(4, Math.max(1.5, size / 16))}px`
  } as CSSProperties
  return (
    <span className={`char-avatar${motion ? ` char-motion-${motion}` : ''}`} style={style} title={title ?? characterTitle(character)}>
      {url && <img src={url} alt="" draggable={false} />}
    </span>
  )
}

/** The avatar of whichever character a session has (or the generic one). */
export function SessionAvatar({ sid, size }: { sid: string; size?: number }) {
  return <CharacterAvatar character={useSessionCharacter(sid)} size={size} />
}

/** "Mia · Release" — the character's name and role — or nothing for the
 *  generic character, whose sessions are named by their title alone. */
export function SessionCharacterName({ sid, className }: { sid: string; className?: string }) {
  const c = useSessionCharacter(sid)
  if (!c.name.trim()) return null
  return (
    <span className={`char-name ${className ?? ''}`} style={{ '--char-accent': c.accent } as CSSProperties}>
      {c.name.trim()}
      {c.role.trim() && <span className="char-role"> · {c.role.trim()}</span>}
    </span>
  )
}

const characterTitle = (c: Character): string =>
  c.id === 'generic' ? 'No character assigned' : `${characterLabel(c)}${c.role.trim() ? ` · ${c.role.trim()}` : ''}`
