// Pure logic of the agent import / copy dialog (AgentTransferDialog.tsx):
// allowed-folder remapping, what blocks an import, the options sent to the
// target engine, which hosts an agent can be copied to and whether it can be
// copied now. No React or window.studio here (unit-tested via
// docs/rewrite/fixtures/agent-transfer.json).

/** One allowed folder of the source agent, remapped to the target host. */
export interface FolderRow {
  /** The folder on the source host. */
  source: string
  /** The folder to allow on the target host (editable). */
  target: string
  /** Whether `source` exists as a folder on the target host (from the preview). */
  exists: boolean
  /** Dropped: the imported agent won't get it. */
  removed: boolean
}

/** The rows the dialog starts with: same path on the target, kept. */
export function folderRows(folders: { path: string; exists: boolean }[]): FolderRow[] {
  return folders.map((f) => ({ source: f.path, target: f.path, exists: f.exists, removed: false }))
}

/** A row needs attention: kept, and either its target is empty or it is still
 *  the source path, which doesn't exist on the target host. */
export function rowFlagged(r: FolderRow): boolean {
  if (r.removed) return false
  const t = r.target.trim()
  return !t || (t === r.source && !r.exists)
}

/** Why the Import button is disabled ([] = ready). `taken` = agent names on the
 *  target host (compared case-insensitively). */
export function importBlockers(name: string, taken: string[], rows: FolderRow[]): string[] {
  const out: string[] = []
  const n = name.trim()
  if (!n) out.push('Give the agent a name.')
  else if (taken.some((t) => t.trim().toLowerCase() === n.toLowerCase())) out.push(`An agent named “${n}” already exists there.`)
  const flagged = rows.filter(rowFlagged)
  if (flagged.length)
    out.push(
      `${flagged.length === 1 ? 'A folder doesn’t' : `${flagged.length} folders don’t`} exist on the target host: change ${flagged.length === 1 ? 'its path' : 'their paths'} or remove ${flagged.length === 1 ? 'it' : 'them'}.`
    )
  return out
}

/** What importAgent gets: kept folders' targets (trimmed, no trailing slash,
 *  de-duplicated). */
export function importOptions(
  name: string,
  accountId: string | null,
  allowGh: boolean,
  rows: FolderRow[]
): { name: string; accountId: string | null; allowGh: boolean; allowedFolders: string[] } {
  const folders: string[] = []
  for (const r of rows) {
    if (r.removed) continue
    const t = r.target.trim().replace(/\/+$/, '') || (r.target.trim() ? '/' : '')
    if (t && !folders.includes(t)) folders.push(t)
  }
  return { name: name.trim(), accountId, allowGh, allowedFolders: folders }
}

/** Hosts an agent on `source` (null = this computer) can be copied to: every
 *  other host, this computer first. */
export function copyTargets(source: string | null, remoteHosts: string[]): (string | null)[] {
  return [null, ...remoteHosts].filter((h) => h !== source)
}

/** Why the agent can't be copied (or exported) right now, or null: one of its
 *  sessions on its host is mid-turn or waiting on you. */
export function busyReason(
  agent: { id: string; name: string; host: string | null },
  sessions: { agentId?: string; agentTask?: string; host?: string | null; status?: string; claudeStatus?: string }[]
): string | null {
  const mine = sessions.filter((s) => s.agentId === agent.id && (s.host ?? null) === agent.host && s.status === 'running')
  const busy = mine.filter((s) => s.claudeStatus === 'working' || s.claudeStatus === 'waiting')
  if (!busy.length) return null
  const tasks = busy.filter((s) => s.agentTask).length
  const what = busy.length > tasks ? (tasks ? 'its chat and tasks are' : 'its chat is') : `${tasks === 1 ? 'a task is' : `${tasks} tasks are`}`
  return `${agent.name} is busy (${what} running). Wait until it is idle, then try again.`
}
