// The /resume slash command: parsing what was typed, matching it against the
// session's past conversations, and the picker's row labels. Pure, so
// scripts/check-resume-command.mjs can exercise it without the UI.

/** The fields of a past conversation the picker uses (an AcpConversation). */
export interface ResumeEntry {
  sessionId: string
  title: string | null
  mtime: number
  size?: number
  prompts?: number
}

/** "/resume" → '' (open the picker), "/resume foo" → 'foo', anything else → null. */
export function parseResume(text: string): string | null {
  const m = /^\/resume(?:\s+([\s\S]*))?$/.exec(text.trim())
  return m ? (m[1] ?? '').trim() : null
}

/** Past conversations matching `query` (title words or the id), newest first. */
export function filterConversations<T extends ResumeEntry>(list: readonly T[], query: string): T[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean)
  return list
    .filter((c) => {
      const hay = `${c.title ?? ''} ${c.sessionId}`.toLowerCase()
      return words.every((w) => hay.includes(w))
    })
    .sort((a, b) => b.mtime - a.mtime)
}

/** The conversation `/resume <arg>` names directly: an exact id, or an id
 *  prefix only one conversation has. null when it's ambiguous or unknown. */
export function resolveResumeId<T extends ResumeEntry>(list: readonly T[], arg: string): T | null {
  const a = arg.trim().toLowerCase()
  if (!a) return null
  const exact = list.find((c) => c.sessionId.toLowerCase() === a)
  if (exact) return exact
  const byPrefix = list.filter((c) => c.sessionId.toLowerCase().startsWith(a))
  return byPrefix.length === 1 ? byPrefix[0] : null
}

/** Whether `arg` looks like a full Claude session id (a UUID), so it can be
 *  resumed even when the list doesn't show it. */
export function isSessionId(arg: string): boolean {
  return /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(arg.trim())
}

/** "just now", "5m ago", "3h ago", "2d ago", else a short date. */
export function timeAgo(ms: number, now: number = Date.now()): string {
  const s = Math.max(0, Math.round((now - ms) / 1000))
  if (s < 60) return 'just now'
  const m = Math.floor(s / 60)
  if (m < 60) return `${m}m ago`
  const h = Math.floor(m / 60)
  if (h < 24) return `${h}h ago`
  const d = Math.floor(h / 24)
  if (d < 30) return `${d}d ago`
  return new Date(ms).toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' })
}

/** The picker row's secondary text: "3h ago · 12 prompts · 1.4 MB". */
export function resumeDetail(c: ResumeEntry, now: number = Date.now()): string {
  const parts = [timeAgo(c.mtime, now)]
  if (c.prompts != null) parts.push(`${c.prompts} prompt${c.prompts === 1 ? '' : 's'}`)
  if (c.size != null) parts.push(formatSize(c.size))
  return parts.join(' · ')
}

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
}
