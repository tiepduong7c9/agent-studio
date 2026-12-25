/** How to show a session's title next to its character's name. Agent
 *  sessions are named after the agent ("Mia", "Mia · Fix the build"), so:
 *  - a title that is just the name shows once, as the title (`name` is '');
 *  - a title that starts with the name and a separator (" · ", " - ", " — ",
 *    ": ") loses that prefix, and `offset` is where the shown part starts;
 *  - anything else shows in full after the name.
 *  Only for display: the session keeps its name, and tooltips show it whole.
 *  (Plain .ts, no React, so tests can run it under Node.) */
export function displayTitle(c: { name: string }, title: string): { name: string; title: string; offset: number } {
  const name = c.name.trim()
  if (!name) return { name: '', title, offset: 0 }
  const norm = (t: string): string => t.trim().replace(/\s+/g, ' ').toLowerCase()
  if (norm(title) === norm(name)) return { name: '', title, offset: 0 }
  const words = name.split(/\s+/).map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'))
  const m = new RegExp(`^\\s*${words.join('\\s+')}(?:\\s+[·\\-–—]\\s+|\\s*:\\s+)(?=\\S)`, 'i').exec(title)
  return m ? { name, title: title.slice(m[0].length), offset: m[0].length } : { name, title, offset: 0 }
}
