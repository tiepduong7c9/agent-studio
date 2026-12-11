import { useEffect, useState } from 'react'
import { create } from 'zustand'
import { FolderPlus, X } from 'lucide-react'
import type { AgentInfo } from '../../../shared/acp'
import { hostLabel } from '../session-format'
import { AccountPicker } from './AccountPicker'

// An agent's allowed folders: the only places on its host its sessions may
// use besides its home. The engine enforces them (Claude Code's file tools
// refuse other paths; shell commands run sandboxed, kept out of the user's
// personal folders and writing only inside these).

/** Which agent's settings are open, from anywhere (a session's menu, the roster). */
export const useAgentSettingsStore = create<{
  target: { id: string; host: string | null } | null
  open: (id: string, host: string | null) => void
  close: () => void
}>()((set) => ({
  target: null,
  open: (id, host) => set({ target: { id, host } }),
  close: () => set({ target: null })
}))

/** Strips Electron's "Error invoking remote method '…': Error:" wrapper. */
export const ipcError = (err: any): string =>
  String(err?.message || err).replace(/^Error invoking remote method '[^']*': (?:Error: )?/, '')

/** Edits a list of folders on `host` (null = this machine). */
export function AllowedFoldersEditor({
  host,
  folders,
  onChange,
  disabled
}: {
  host: string | null
  folders: string[]
  onChange: (folders: string[]) => void
  disabled?: boolean
}) {
  const [typed, setTyped] = useState('')
  const add = (f: string) => {
    const dir = f.trim().replace(/\/+$/, '')
    if (dir && !folders.includes(dir)) onChange([...folders, dir])
  }
  const pick = async () => {
    const dir = await window.studio.agents.pickFolder()
    if (dir) add(dir)
  }
  return (
    <div className="agent-folders">
      {folders.length === 0 && <div className="agent-folders-empty">No folders yet: it can only use its own home.</div>}
      {folders.map((f) => (
        <div key={f} className="agent-folder">
          <span className="agent-folder-path" title={f}>
            {f}
          </span>
          <button
            className="agent-folder-remove"
            title="Remove"
            disabled={disabled}
            onClick={() => onChange(folders.filter((x) => x !== f))}
          >
            <X size={13} />
          </button>
        </div>
      ))}
      {host ? (
        // No native picker for a remote host: type the path (checked on save).
        <div className="agent-folder-add">
          <input
            className="dialog-input"
            placeholder={`Absolute folder on ${host}, e.g. /home/me/project`}
            value={typed}
            disabled={disabled}
            spellCheck={false}
            onChange={(e) => setTyped(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && typed.trim()) {
                e.preventDefault()
                e.stopPropagation()
                add(typed)
                setTyped('')
              }
            }}
          />
          <button
            className="btn"
            disabled={disabled || !typed.trim()}
            onClick={() => {
              add(typed)
              setTyped('')
            }}
          >
            Add
          </button>
        </div>
      ) : (
        <button className="btn agent-folder-pick" disabled={disabled} onClick={() => void pick()}>
          <FolderPlus size={14} /> Add folder…
        </button>
      )}
    </div>
  )
}

/** The "Allow GitHub CLI" switch. */
export function GhToggle({ value, onChange, disabled }: { value: boolean; onChange: (v: boolean) => void; disabled?: boolean }) {
  return (
    <label className="agent-settings-check">
      <input type="checkbox" checked={value} disabled={disabled} onChange={(e) => onChange(e.target.checked)} />
      <span>
        Allow GitHub CLI (<code>gh</code>)
        <span className="agent-settings-help"> — uses your gh login on its host. Its role still decides what needs your approval.</span>
      </span>
    </label>
  )
}

export const FOLDERS_HELP =
  'Its sessions can read and write only its home and these folders. Other files are off limits, and its commands are kept out of your Desktop, Documents, Downloads and other personal folders.'

export function AgentSettingsDialog() {
  const target = useAgentSettingsStore((s) => s.target)
  const close = useAgentSettingsStore((s) => s.close)
  const [agent, setAgent] = useState<AgentInfo | null>(null)
  const [folders, setFolders] = useState<string[]>([])
  const [allowGh, setAllowGh] = useState(false)
  const [accountId, setAccountId] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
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
        if (!a) setError('This agent was not found. Is its host connected?')
        else {
          setAgent(a)
          setFolders(a.allowedFolders ?? [])
          setAllowGh(!!a.allowGh)
          setAccountId(a.accountId ?? null)
        }
      })
      .catch((err) => !cancelled && setError(ipcError(err)))
    return () => {
      cancelled = true
    }
  }, [target])

  if (!target) return null
  const changed =
    !!agent && (JSON.stringify(folders) !== JSON.stringify(agent.allowedFolders ?? []) ||
      allowGh !== !!agent.allowGh ||
      accountId !== (agent.accountId ?? null))

  const save = async () => {
    if (!agent || busy) return
    setBusy(true)
    setError(null)
    try {
      await window.studio.agents.update(target.host, target.id, { allowedFolders: folders, allowGh, accountId })
      close()
    } catch (err) {
      setError(ipcError(err))
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="modal-overlay" onMouseDown={(e) => e.target === e.currentTarget && !busy && close()}>
      <div className="modal new-agent-dialog" onKeyDown={(e) => e.key === 'Escape' && !busy && close()}>
        <h2 className="modal-title">{agent ? `${agent.name}: settings` : 'Agent settings'}</h2>
        {agent && (
          <div className="modal-detail">
            Lives on {hostLabel(target.host)} · home <code>{agent.home}</code>
          </div>
        )}
        {agent && (
          <div className="agent-settings-section">
            <div className="agent-settings-label">Allowed folders</div>
            <div className="agent-settings-help">{FOLDERS_HELP}</div>
            <AllowedFoldersEditor host={target.host} folders={folders} onChange={setFolders} disabled={busy} />
            <div className="agent-settings-label">Claude account</div>
            <AccountPicker host={target.host} value={accountId} onChange={setAccountId} disabled={busy} />
            <div className="agent-settings-label">Tools</div>
            <GhToggle value={allowGh} onChange={setAllowGh} disabled={busy} />
            <div className="agent-settings-help">
              Sandbox overrides (<code>allowUnsandboxedCommands</code>, <code>excludedCommands</code>, extra
              filesystem/network entries) come from the <code>sandbox</code> block in{' '}
              <code>{agent.home}/.claude/settings.json</code> or <code>settings.local.json</code>. Edit them by hand;
              the agent can't. They apply to its chat and tasks from their next session start.
            </div>
            {changed && (
              <div className="agent-settings-help">
                Saving restarts its idle sessions so they pick this up (their conversations reload).
              </div>
            )}
          </div>
        )}
        {error && <div className="new-agent-error">{error}</div>}
        <div className="modal-actions">
          <button className="btn" onClick={close} disabled={busy}>
            Cancel
          </button>
          <button className="btn btn-primary" onClick={() => void save()} disabled={!changed || busy}>
            {busy ? 'Saving…' : 'Save'}
          </button>
        </div>
      </div>
    </div>
  )
}
