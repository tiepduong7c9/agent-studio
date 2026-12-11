// Kawaii animal faces: the looks a character can have. One transparent PNG per
// animal in assets/animals, sliced from the Vecteezy sheet by
// scripts/slice-animals.mjs (same order as here). Credits: assets/animals/CREDITS.md.

export const ANIMALS = [
  'horse', 'cow', 'duck', 'chicken', 'hippo', 'bear', 'alpaca', 'frog', 'lion',
  'chick', 'fox', 'raccoon', 'sheep', 'zebra', 'hamster', 'pig', 'penguin', 'polar-bear',
  'giraffe', 'rhino', 'meerkat', 'yak', 'monkey', 'llama', 'bat', 'eagle', 'panda',
  'capybara', 'bison', 'beaver', 'squirrel', 'otter', 'sunflower-lion', 'parrot', 'red-squirrel', 'elephant',
  'deer', 'moose', 'koala', 'fennec', 'leopard', 'owl', 'serval', 'sloth', 'turkey',
  'crocodile', 'turtle', 'alligator', 'rabbit', 'mouse', 'mandrill', 'orangutan', 'ostrich', 'peacock'
] as const
export type Animal = (typeof ANIMALS)[number]

const urls = import.meta.glob<string>('../assets/animals/*.png', { eager: true, query: '?url', import: 'default' })

/** The face image's URL, or undefined if it's missing (only the disc shows). */
export const animalUrl = (a: Animal): string | undefined => urls[`../assets/animals/${a}.png`]

export const animalLabel = (a: Animal): string => a.replace(/-/g, ' ').replace(/^\w/, (c) => c.toUpperCase())

export const isAnimal = (v: unknown): v is Animal => typeof v === 'string' && (ANIMALS as readonly string[]).includes(v)

// FNV-1a: a stable hash, so a given old look always lands on the same animal.
function hash(s: string): number {
  let h = 0x811c9dc5
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 0x01000193)
  return h >>> 0
}

/** Any stored look as an animal. Characters saved before the animals have a
 *  3D look `{body, head}` (Kenney model names); those map deterministically,
 *  from both models, so a character keeps the same face on every launch and
 *  every machine. Anything unrecognised gets a stable fallback the same way. */
export function toAnimal(look: unknown): Animal {
  if (isAnimal(look)) return look
  if (look && typeof look === 'object' && 'body' in look && 'head' in look) {
    const { body, head } = look as { body: unknown; head: unknown }
    return ANIMALS[hash(`${String(body)}|${String(head)}`) % ANIMALS.length]
  }
  return ANIMALS[hash(JSON.stringify(look) ?? '') % ANIMALS.length]
}
