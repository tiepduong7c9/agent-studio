import { useEffect, useRef, useState } from 'react'
import { create } from 'zustand'
import { RotateCcw, X } from 'lucide-react'
import type { AgentImportStage, AgentInfo } from '../../../shared/acp'
import { hostLabel } from '../session-format'
import { useCharactersStore, type Character } from '../characters-store'
import { toAnimal } from '../characters/animals'
import { useSessionsStore } from '../acp/sessions-store'
import { busyReason, copyTargets, folderRows, importBlockers, importOptions, rowFlagged, type FolderRow } from '../agent-transfer'
import { CharacterAvatar } from './CharacterAvatar'
import { AccountPicker } from './AccountPicker'
import { GhToggle, ipcError, useAgentSettingsStore } from './AgentSettingsDialog'

// Moving agents between hosts (engine agent-transfer.ts):
//  - Export…: the agent's host writes its archive, saved to a file here.
//  - Import agent…: pick a file and a target host; the archive is uploaded
//    there and previewed (name clash, which allowed folders exist, account).
//  - Copy to host…: export + import in one go, through a temp file deleted
//    when the dialog closes; afterwards it offers to delete the original
//    (the usual delete confirmation).
// Session transcripts never move. The face (character) lives in this app,
// so it travels in the archive's app data and is re-created on import.

type AgentTarget = { id: string; host: string | null }

export const useAgentTransferStore = create<{
  exporting: AgentTarget | null
  importing: boolean
  copying: AgentTarget | null
  openExport: (id: string, host: string | null) => void
  openImport: () => void
  openCopy: (id: string, host: string | null) => void
  close: () => void
}>()((set) => ({
  exporting: null,
  importing: false,
  copying: null,
  openExport: (id, host) => set({ exporting: { id, host }, importing: false, copying: null }),
  openImport: () => set({ importing: true, exporting: null, copying: null }),
  openCopy: (id, host) => set({ copying: { id, host }, exporting: null, importing: false }),
  close: () => set({ exporting: null, importing: false, copying: null })
}))

const HOST_NAME = (h: string | null): string => (h ? hostLabel(h) : 'this computer')

/** The character linked to an agent, if the app has one. */
function agentCharacter(t: AgentTarget): Character | undefined {
  return useCharactersStore.getState().characters.find((c) => c.agent?.id === t.id && (c.agent.host ?? null) === t.host)
}

/** The app data stored in an archive: the agent's face. */
function appData(t: AgentTarget): Record<string, unknown> | null {
  const c = agentCharacter(t)
  return c ? { character: { name: c.name, role: c.role, look: c.look } } : null
}

function useAgent(target: AgentTarget | null): { agent: AgentInfo | null; error: string | null } {
  const [agent, setAgent] = useState<AgentInfo | null>(null)
  const [error, setError] = useState<string | null>(null)
  useEffect(() => {
    setAgent(null)
    setError(null)
    if (!target) return
    let cancelled = false
    window.studio.agents
      .list()
      .then((list) => {
        if (cancelled) return
        const a = list.find((x) => x.id === target.id && (x.host ?? null) === target.host)
        if (a) setAgent(a)
        else setError('This agent was not found. Is its host connected?')
      })
      .catch((err) => !cancelled && setError(ipcError(err)))
    return () => {
      cancelled = true
    }
  }, [target])
  return { agent, error }
}

const WHAT_MOVES =
  'Its role, memory, state/, skills and CLAUDE.md move. Clones in repos/ are cloned again on its first task. Task worktrees, open tasks, caches, credentials and chat history (session transcripts) stay behind.'

const sizeLabel = (n: number): string =>
  n < 1024 ? `${n} B` : n < 1024 * 1024 ? `${(n / 1024).toFixed(1)} KB` : `${(n / 1024 / 1024).toFixed(1)} MB`

/** Rendered once (App). */
export function AgentTransferDialogs({ remoteHosts, onOpenAgent }: { remoteHosts: string[]; onOpenAgent: (c: Character) => void }) {
  const exporting = useAgentTransferStore((s) => s.exporting)
  const importing = useAgentTransferStore((s) => s.importing)
  const copying = useAgentTransferStore((s) => s.copying)
  if (exporting) return <ExportDialog target={exporting} />
  if (importing || copying) return <ImportDialog key={copying ? `${copying.host}:${copying.id}` : 'import'} copyFrom={copying} remoteHosts={remoteHosts} onOpenAgent={onOpenAgent} />
  return null
}

function ExportDialog({ target }: { target: AgentTarget }) {
  const close = useAgentTransferStore((s) => s.close)
  const sessions = useSessionsStore((s) => s.sessions)
  const { agent, error: lookupError } = useAgent(target)
  const [history, setHistory] = useState(true)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [done, setDone] = useState<{ path: string; size: number; skipped: string[] } | null>(null)
  const busyNow = agent ? busyReason({ id: agent.id, name: agent.name, host: target.host }, sessions) : null

  const run = async () => {
    if (!agent || busy) return
    setBusy(true)
    setError(null)
    try {
      const res = await window.studio.agents.transfer.exportToFile({
        host: target.host,
        id: target.id,
        name: agent.name,
        includeHistory: history,
        app: appData(target)
      })
      if (res) setDone(res)
    } catch (err) {
      setError(ipcError(err))
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="modal-overlay" onMouseDown={(e) => e.target === e.currentTarget && !busy && close()}>
      <div className="modal new-agent-dialog" onKeyDown={(e) => e.key === 'Escape' && !busy && close()}>
        <h2 className="modal-title">{agent ? `Export “${agent.name}”` : 'Export agent'}</h2>
        {done ? (
          <>
            <div className="modal-detail">
              Saved to <code>{done.path}</code> ({sizeLabel(done.size)}). Import it on any host with Team → Import agent….
            </div>
            {done.skipped.length > 0 && <SkippedList skipped={done.skipped} />}
            <div className="modal-actions">
              <button className="btn btn-primary" autoFocus onClick={close}>
                Done
              </button>
            </div>
          </>
        ) : (
          <>
            <div className="modal-detail">
              Saves the agent from {HOST_NAME(target.host)} to one <code>.agent-studio-agent</code> file you can import on
              another host.
            </div>
            <div className="agent-settings-section">
              <div className="agent-settings-help">{WHAT_MOVES}</div>
              <label className="agent-settings-check">
                <input type="checkbox" checked={history} disabled={busy} onChange={(e) => setHistory(e.target.checked)} />
                <span>
                  Include history
                  <span className="agent-settings-help">
                    {' '}
                    — the git history of its home (every change to its role and memory). Without it, the import starts a fresh
                    history.
                  </span>
                </span>
              </label>
            </div>
            {(lookupError || error || busyNow) && <div className="new-agent-error">{lookupError || error || busyNow}</div>}
            <div className="modal-actions">
              <button className="btn" onClick={close} disabled={busy}>
                Cancel
              </button>
              <button className="btn btn-primary" onClick={() => void run()} disabled={!agent || busy || !!busyNow}>
                {busy ? 'Exporting…' : 'Export…'}
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  )
}

function SkippedList({ skipped }: { skipped: string[] }) {
  return (
    <details className="agent-transfer-skipped">
      <summary>Left out ({skipped.length})</summary>
      <ul>
        {skipped.map((s) => (
          <li key={s}>
            <code>{s.split(' — ')[0]}</code> — {s.split(' — ').slice(1).join(' — ')}
          </li>
        ))}
      </ul>
    </details>
  )
}

type Phase =
  | { kind: 'source' } // picking a file / exporting the original
  | { kind: 'staging' } // uploading to the target host and previewing
  | { kind: 'form' }
  | { kind: 'importing' }
  | { kind: 'done'; agent: AgentInfo; character: Character }

function ImportDialog({
  copyFrom,
  remoteHosts,
  onOpenAgent
}: {
  copyFrom: AgentTarget | null
  remoteHosts: string[]
  onOpenAgent: (c: Character) => void
}) {
  const close = useAgentTransferStore((s) => s.close)
  const sessions = useSessionsStore((s) => s.sessions)
  const { agent: original } = useAgent(copyFrom)
  const [sourceId, setSourceId] = useState<string | null>(null)
  const [fileName, setFileName] = useState<string | null>(null)
  const targets = copyFrom ? copyTargets(copyFrom.host, remoteHosts) : [null, ...remoteHosts]
  const [host, setHost] = useState<string | null>(targets[0] ?? null)
  const [stage, setStage] = useState<AgentImportStage | null>(null)
  const [phase, setPhase] = useState<Phase>({ kind: 'source' })
  const [error, setError] = useState<string | null>(null)
  const [name, setName] = useState('')
  const [accountId, setAccountId] = useState<string | null>(null)
  const [allowGh, setAllowGh] = useState(false)
  const [rows, setRows] = useState<FolderRow[]>([])
  const [deleteOriginal, setDeleteOriginal] = useState(false)
  const sourceRef = useRef<string | null>(null)

  // Drop the source (staged copies, a Copy's temp file) when the dialog goes.
  useEffect(
    () => () => {
      if (sourceRef.current) void window.studio.agents.transfer.discard(sourceRef.current)
    },
    []
  )

  // 1. The source: a file the user picks, or the original exported to a temp file.
  useEffect(() => {
    let cancelled = false
    const take = (id: string) => {
      if (cancelled) return void window.studio.agents.transfer.discard(id)
      sourceRef.current = id
      setSourceId(id)
    }
    if (!copyFrom) {
      window.studio.agents.transfer
        .pickFile()
        .then((res) => {
          if (!res) return !cancelled && close()
          setFileName(res.fileName)
          take(res.sourceId)
        })
        .catch((err) => !cancelled && setError(ipcError(err)))
      return () => {
        cancelled = true
      }
    }
    if (!original) return
    const why = busyReason({ id: original.id, name: original.name, host: copyFrom.host }, useSessionsStore.getState().sessions)
    if (why) {
      setError(why)
      return
    }
    if (!targets.length) {
      setError('There is no other host to copy it to. Connect an SSH host first.')
      return
    }
    window.studio.agents.transfer
      .fromAgent(copyFrom.host, copyFrom.id, appData(copyFrom))
      .then((res) => take(res.sourceId))
      .catch((err) => !cancelled && setError(ipcError(err)))
    return () => {
      cancelled = true
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [copyFrom, original])

  // 2. Stage it on the target host whenever the host changes.
  useEffect(() => {
    if (!sourceId) return
    let cancelled = false
    setPhase({ kind: 'staging' })
    setError(null)
    setStage(null)
    window.studio.agents.transfer
      .stage(sourceId, host)
      .then((st) => {
        if (cancelled) return
        setStage(st)
        setName(st.suggestedName)
        setAccountId(st.accountMatch)
        setAllowGh(st.manifest.agent.allowGh)
        setRows(folderRows(st.folders))
        setPhase({ kind: 'form' })
      })
      .catch((err) => {
        if (cancelled) return
        setError(ipcError(err))
        setPhase({ kind: 'form' })
      })
    return () => {
      cancelled = true
    }
  }, [sourceId, host])

  const busy = phase.kind === 'source' || phase.kind === 'staging' || phase.kind === 'importing'
  const blockers = stage ? importBlockers(name, stage.takenNames, rows) : []
  const verb = copyFrom ? 'Copy' : 'Import'

  const run = async () => {
    if (!sourceId || !stage || blockers.length || busy) return
    setPhase({ kind: 'importing' })
    setError(null)
    try {
      const agent = await window.studio.agents.transfer.commit(sourceId, host, importOptions(name, accountId, allowGh, rows))
      // The face travels as app data; re-create it linked to the new agent.
      const saved = (stage.manifest.app?.character ?? null) as { role?: unknown; look?: unknown } | null
      const store = useCharactersStore.getState()
      const cid = store.addCharacter({
        name: agent.name,
        role: typeof saved?.role === 'string' ? saved.role : agent.role,
        ...(saved?.look !== undefined ? { look: toAnimal(saved.look) } : {}),
        agent: { id: agent.id, host: agent.host ?? null }
      })
      const character = useCharactersStore.getState().characters.find((c) => c.id === cid)!
      setPhase({ kind: 'done', agent, character })
    } catch (err) {
      setError(ipcError(err))
      setPhase({ kind: 'form' })
    }
  }

  const finish = (open: boolean) => {
    if (phase.kind !== 'done') return close()
    const character = phase.character
    close()
    if (open) onOpenAgent(character)
    // The usual delete confirmation for the original (not ticked by default).
    if (copyFrom && deleteOriginal) useAgentSettingsStore.getState().askDelete(copyFrom.id, copyFrom.host)
  }

  const setRow = (i: number, patch: Partial<FolderRow>) => setRows((rs) => rs.map((r, j) => (j === i ? { ...r, ...patch } : r)))
  const manifest = stage?.manifest
  const savedLook = (manifest?.app?.character as { look?: unknown } | undefined)?.look
  const preview: Character = { id: 'import-preview', name, role: manifest?.agent.role ?? '', look: toAnimal(savedLook ?? name) }
  const title = copyFrom ? `Copy “${original?.name ?? '…'}” to another host` : 'Import agent'

  if (phase.kind === 'done') {
    return (
      <div className="modal-overlay">
        <div className="modal new-agent-dialog" onKeyDown={(e) => e.key === 'Escape' && finish(false)}>
          <h2 className="modal-title">{copyFrom ? 'Copied' : 'Imported'}</h2>
          <div className="new-agent-body">
            <div className="new-agent-face">
              <CharacterAvatar character={phase.character} size={56} title="" motion="done" />
            </div>
            <div className="modal-detail">
              “{phase.agent.name}” now lives on {HOST_NAME(phase.agent.host ?? null)} (home <code>{phase.agent.home}</code>).
              {phase.agent.setupDone ? '' : ' It has no ROLE.md yet: its chat starts with the setup interview.'}
            </div>
          </div>
          {copyFrom && (
            <label className="agent-settings-check">
              <input type="checkbox" checked={deleteOriginal} onChange={(e) => setDeleteOriginal(e.target.checked)} />
              <span>
                Delete the original on {HOST_NAME(copyFrom.host)}
                <span className="agent-settings-help"> — asks to confirm; its home goes to the trash there.</span>
              </span>
            </label>
          )}
          <div className="modal-actions">
            <button className="btn" onClick={() => finish(false)}>
              Done
            </button>
            <button className="btn btn-primary" autoFocus onClick={() => finish(true)}>
              Open its chat
            </button>
          </div>
        </div>
      </div>
    )
  }

  return (
    <div className="modal-overlay" onMouseDown={(e) => e.target === e.currentTarget && phase.kind !== 'importing' && close()}>
      <div className="modal new-agent-dialog" onKeyDown={(e) => e.key === 'Escape' && phase.kind !== 'importing' && close()}>
        <h2 className="modal-title">{title}</h2>
        {phase.kind === 'source' && !error && (
          <div className="modal-detail">{copyFrom ? `Exporting ${original?.name ?? 'the agent'}…` : 'Choose an agent file…'}</div>
        )}
        {(sourceId || phase.kind !== 'source') && (
          <>
            <div className="new-agent-body">
              <div className="new-agent-face">
                <CharacterAvatar character={preview} size={72} title="" motion="idle" />
              </div>
              <div className="new-agent-fields">
                {manifest && (
                  <div className="agent-settings-help">
                    {fileName ? (
                      <>
                        <code>{fileName}</code> ·{' '}
                      </>
                    ) : null}
                    from {manifest.source.label || manifest.source.hostname || 'another host'}
                    {manifest.exportedAt ? ` · exported ${new Date(manifest.exportedAt).toLocaleString()}` : ''} ·{' '}
                    {manifest.includesHistory ? 'with history' : 'without history'} · {stage?.files ?? 0} files
                  </div>
                )}
                <label className="new-agent-field">
                  <span>{copyFrom ? 'Copy to' : 'Import to'}</span>
                  <select
                    className="dialog-input"
                    value={host ?? ''}
                    disabled={busy}
                    onChange={(e) => setHost(e.target.value || null)}
                  >
                    {targets.map((h) => (
                      <option key={h ?? ''} value={h ?? ''}>
                        {h ?? 'This computer'}
                      </option>
                    ))}
                  </select>
                </label>
                <label className="new-agent-field">
                  <span>Name</span>
                  <input
                    className="dialog-input"
                    value={name}
                    disabled={busy || !stage}
                    spellCheck={false}
                    onChange={(e) => setName(e.target.value)}
                    onKeyDown={(e) => e.key === 'Enter' && void run()}
                  />
                </label>
                {stage?.nameTaken && (
                  <div className="agent-settings-help">
                    “{manifest?.agent.name}” already exists on {HOST_NAME(host)}: it gets a new name, and the existing agent is
                    left alone.
                  </div>
                )}
              </div>
            </div>
            {phase.kind === 'staging' && <div className="modal-detail">Checking it on {HOST_NAME(host)}…</div>}
            {stage && (
              <div className="agent-settings-section">
                <div className="agent-settings-label">Claude account on {HOST_NAME(host)}</div>
                <AccountPicker host={host} value={accountId} onChange={setAccountId} disabled={busy} />
                {manifest?.agent.accountName && !stage.accountMatch && (
                  <div className="agent-settings-help">
                    It ran on the account “{manifest.agent.accountName}”, which {HOST_NAME(host)} doesn’t have.
                  </div>
                )}
                <div className="agent-settings-label">Allowed folders</div>
                {rows.length === 0 && <div className="agent-folders-empty">None: it can only use its own home.</div>}
                <div className="agent-folders">
                  {rows.map((r, i) => (
                    <div key={r.source} className={`agent-transfer-folder ${r.removed ? 'removed' : ''}`}>
                      <div className="agent-transfer-folder-source" title={r.source}>
                        {r.source}
                      </div>
                      <div className="agent-transfer-folder-row">
                        <span className="agent-transfer-arrow">→</span>
                        <input
                          className={`dialog-input ${rowFlagged(r) ? 'flagged' : ''}`}
                          value={r.target}
                          disabled={busy || r.removed}
                          spellCheck={false}
                          placeholder={`Folder on ${HOST_NAME(host)}`}
                          onChange={(e) => setRow(i, { target: e.target.value })}
                        />
                        <button
                          className="agent-folder-remove"
                          title={r.removed ? 'Keep it' : 'Remove'}
                          disabled={busy}
                          onClick={() => setRow(i, { removed: !r.removed })}
                        >
                          {r.removed ? <RotateCcw size={13} /> : <X size={13} />}
                        </button>
                      </div>
                      {rowFlagged(r) && (
                        <div className="agent-transfer-flag">
                          {r.target.trim() ? `Not a folder on ${HOST_NAME(host)}.` : 'Enter a folder, or remove it.'}
                        </div>
                      )}
                    </div>
                  ))}
                </div>
                <div className="agent-settings-label">Tools</div>
                <GhToggle value={allowGh} onChange={setAllowGh} disabled={busy} />
                <div className="agent-settings-help">
                  {WHAT_MOVES} Its permission files are made fresh on {HOST_NAME(host)} (as for a new agent), keeping its own deny
                  and ask rules.
                </div>
              </div>
            )}
          </>
        )}
        {(error || blockers.length > 0) && <div className="new-agent-error">{error || blockers.join(' ')}</div>}
        <div className="modal-actions">
          <button className="btn" onClick={close} disabled={phase.kind === 'importing'}>
            Cancel
          </button>
          <button className="btn btn-primary" onClick={() => void run()} disabled={!stage || busy || blockers.length > 0}>
            {phase.kind === 'importing' ? `${verb === 'Copy' ? 'Copying' : 'Importing'}…` : verb}
          </button>
        </div>
      </div>
    </div>
  )
}
