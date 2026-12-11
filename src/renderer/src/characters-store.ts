import { create } from 'zustand'
import { persist } from 'zustand/middleware'
import { ANIMALS, toAnimal, type Animal } from './characters/animals'

// Characters: a named persona (name, role, animal face) the
// user creates once and assigns to sessions. Sessions without one show the
// generic character. Stored on this machine (localStorage), like tags and pins.
//
// A look is a kawaii animal face (characters/animals.ts) shown on a white
// disc. Characters saved before that have a 3D look `{body, head}`; they're
// mapped to an animal when the store loads (see migrate below).

export type CharacterLook = Animal

export interface Character {
  id: string
  name: string
  role: string
  look: CharacterLook
  /** The persistent agent this character is the face of (see AgentInfo), if
   *  any. Its front chat is the session assigned to this character. */
  agent?: { id: string; host: string | null }
}

/** Shown for every session that has no character assigned. */
export const GENERIC_CHARACTER: Character = {
  id: 'generic',
  name: '',
  role: '',
  look: 'owl'
}

export const characterLabel = (c: Character): string => c.name.trim() || (c.id === GENERIC_CHARACTER.id ? 'Generic' : 'Unnamed')

const pick = <T,>(list: readonly T[]): T => list[Math.floor(Math.random() * list.length)]

/** A random animal, other than the generic character's. */
export function randomLook(): CharacterLook {
  return pick(ANIMALS.filter((a) => a !== GENERIC_CHARACTER.look))
}

interface CharactersState {
  characters: Character[]
  /** Session id → character id. */
  assignments: Record<string, string>
  /** Adds a character with a random look and returns its id. */
  addCharacter: (init?: Partial<Omit<Character, 'id'>>) => string
  updateCharacter: (id: string, patch: Partial<Omit<Character, 'id'>>) => void
  /** Removes a character and unassigns it from every session. */
  removeCharacter: (id: string) => void
  /** Assigns a character to a session; null reverts it to the generic one. */
  assign: (sid: string, characterId: string | null) => void
  /** Drops assignments for sessions that no longer exist. */
  pruneAssignments: (liveIds: Set<string>) => void
  /** Gives an agent's sessions that have no character (its task sessions, or a
   *  front chat it started itself) the agent's character. */
  adoptAgentSessions: (sessions: { id: string; agentId?: string; host?: string | null }[]) => void
}

const newId = (): string => `char-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`

export const useCharactersStore = create<CharactersState>()(
  persist(
    (set) => ({
      characters: [],
      assignments: {},

      addCharacter: (init = {}) => {
        const id = newId()
        set((s) => ({
          characters: [
            ...s.characters,
            {
              id,
              name: '',
              role: '',
              look: randomLook(),
              ...init
            }
          ]
        }))
        return id
      },
      updateCharacter: (id, patch) =>
        set((s) => ({ characters: s.characters.map((c) => (c.id === id ? { ...c, ...patch } : c)) })),
      removeCharacter: (id) =>
        set((s) => ({
          characters: s.characters.filter((c) => c.id !== id),
          assignments: Object.fromEntries(Object.entries(s.assignments).filter(([, cid]) => cid !== id))
        })),
      assign: (sid, characterId) =>
        set((s) => {
          const assignments = { ...s.assignments }
          if (characterId) assignments[sid] = characterId
          else delete assignments[sid]
          return { assignments }
        }),
      pruneAssignments: (liveIds) =>
        set((s) => {
          const kept = Object.entries(s.assignments).filter(([sid]) => liveIds.has(sid))
          return kept.length === Object.keys(s.assignments).length ? s : { assignments: Object.fromEntries(kept) }
        }),
      adoptAgentSessions: (sessions) =>
        set((s) => {
          let assignments: Record<string, string> | null = null
          for (const m of sessions) {
            if (!m.agentId || s.assignments[m.id]) continue
            const c = s.characters.find((x) => x.agent?.id === m.agentId && (x.agent?.host ?? null) === (m.host ?? null))
            if (!c) continue
            assignments ??= { ...s.assignments }
            assignments[m.id] = c.id
          }
          return assignments ? { assignments } : s
        })
    }),
    {
      name: 'agent-studio.characters',
      // v1: 3D looks `{body, head}`. v2: an animal id. v3: no accent colour.
      version: 3,
      migrate: (persisted) => {
        const s = (persisted ?? {}) as Partial<Pick<CharactersState, 'characters' | 'assignments'>>
        return {
          ...s,
          // Drop the old `accent` colour; map any 3D look to an animal.
          characters: (s.characters ?? []).map(({ accent: _accent, ...c }: Character & { accent?: unknown }) => ({
            ...c,
            look: toAnimal(c.look)
          }))
        } as CharactersState
      }
    }
  )
)

/** The character a session shows: its assigned one, or the generic character. */
export function useSessionCharacter(sid: string): Character {
  return useCharactersStore((s) => {
    const id = s.assignments[sid]
    return (id && s.characters.find((c) => c.id === id)) || GENERIC_CHARACTER
  })
}
