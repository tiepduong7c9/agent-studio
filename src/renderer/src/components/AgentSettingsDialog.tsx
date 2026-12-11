import { useEffect, useState } from 'react'
import { create } from 'zustand'
import { FolderPlus, X } from 'lucide-react'
import type { AgentInfo } from '../../../shared/acp'
import { hostLabel } from '../session-format'
import { SandboxNote, sandboxHostName } from './SandboxWarning'
import { sandboxKey, useSandboxStore } from '../sandbox-store'
import { sandboxProblemSummary } from '../../../shared/sandbox-check'
import { useCharactersStore } from '../characters-store'
import { AccountPicker } from './AccountPicker'

// An agent's allowed folders: the only places on its host its sessions may
// use besides its home. The engine enforces them (Claude Code's file tools
// refuse other paths; shell commands run sandboxed, kept out of the user's
// personal folders and writing only inside these).

type AgentTarget = { id: string; host: string | null }

/** Which agent's settings (or delete confirmation) are open, from anywhere (a
 *  session's menu, the roster). */
export const useAgentSettingsStore = create<{
  target: AgentTarget | null
  open: (id: string, host: string | null) => void
  close: () => void
  /** The agent the delete confirmation is open for. */
  deleting: AgentTarget | null
  askDelete: (id: string, host: string | null) => void
  closeDelete: () => void
}>()((set) => ({
  target: null,
  open: (id, host) => set({ target: { id, host } }),
  close: () => set({ target: null }),
  deleting: null,
  askDelete: (id, host) => set({ deleting: { id, host } }),
  closeDelete: () => set({ deleting: null })
}))

/** Looks the agent up on its host; `error` when it can't be found, and
 *  `missing` when its host answered without it (it was deleted). */
function useAgentInfo(target: AgentTarget | null) {
  const [agent, setAgent] = useState<AgentInfo | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [missing, setMissing] = useState(false)
  useEffect(() => {
    setAgent(null)
    setError(null)
    setMissing(false)
    if (!target) return
    let cancelled = false
    window.studio.agents
      .list()
      .then((list) => {
        if (cancelled) return
        const a = list.find((x) => x.id === target.id && (x.host ?? null) === target.host)
        if (!a) {
          setError('This agent was not found. Is its host connected?')
          setMissing(true)
        } else setAgent(a)
      })
      .catch((err) => !cancelled && setError(ipcError(err)))
    return () => {
      cancelled = true
    }
  }, [target])
  return { agent, error, setError, missing }
}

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

/** The "Run isolated" switch. Turning it on needs a Linux host where bwrap
 *  works (from the host sandbox check); turning it off is always allowed. The
 *  engine checks again when a session starts and refuses to start it unboxed. */
export function IsolatedToggle({
  host,
  value,
  onChange,
  disabled
}: {
  host: string | null
  value: boolean
  onChange: (v: boolean) => void
  disabled?: boolean
}) {
  const key = sandboxKey(host)
  const check = useSandboxStore((s) => s.checks[key])
  const openFix = useSandboxStore((s) => s.openFix)
  let blocked: string | null = null
  if (check?.checked && !check.linux) blocked = `Needs a Linux host; ${sandboxHostName(key)} runs ${check.os || 'another system'}.`
  else if (check?.checked && !check.bwrapWorks) blocked = `bwrap can't run on ${sandboxHostName(key)} (${sandboxProblemSummary(check) || 'it fails'}).`
  return (
    <>
      <label className="agent-settings-check">
        <input
          type="checkbox"
          checked={value}
          disabled={disabled || (!value && !!blocked)}
          onChange={(e) => onChange(e.target.checked)}
        />
        <span>
          Run unattended in an isolated box
          <span className="agent-settings-help">
            {' '}
            — Linux hosts: no approval prompts; the agent can only see its own folders (its home, task worktrees, the
            allowed folders), not the rest of your home, keys or other projects.
          </span>
        </span>
      </label>
      {blocked && (
        <div className="agent-settings-help">
          {blocked}{' '}
          {check?.linux && (
            <button className="sandbox-note-link" onClick={() => openFix(key)}>
              How to fix
            </button>
          )}
        </div>
      )}
      {value && !blocked && (
        <div className="agent-settings-help">
          Its sessions start inside a bubblewrap box with Claude Code&apos;s own sandbox off and permissions bypassed. If
          the box can&apos;t be built, they don&apos;t start. Its MCP servers from your user config don&apos;t run there.
        </div>
      )}
    </>
  )
}

export const FOLDERS_HELP =
  'Its sessions can read and write only its home and these folders. Other files are off limits, and its commands are kept out of your Desktop, Documents, Downloads and other personal folders.'

export function AgentSettingsDialog() {
  const target = useAgentSettingsStore((s) => s.target)
  const close = useAgentSettingsStore((s) => s.close)
  const askDelete = useAgentSettingsStore((s) => s.askDelete)
  const { agent, error, setError } = useAgentInfo(target)
  const [folders, setFolders] = useState<string[]>([])
  const [allowGh, setAllowGh] = useState(false)
  const [accountId, setAccountId] = useState<string | null>(null)
  const [isolated, setIsolated] = useState(false)
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    if (!agent) return
    setFolders(agent.allowedFolders ?? [])
    setAllowGh(!!agent.allowGh)
    setAccountId(agent.accountId ?? null)
    setIsolated(!!agent.isolated)
  }, [agent])

  if (!target) return null
  const changed =
    !!agent && (JSON.stringify(folders) !== JSON.stringify(agent.allowedFolders ?? []) ||
      allowGh !== !!agent.allowGh ||
      accountId !== (agent.accountId ?? null) ||
      isolated !== !!agent.isolated)

  const save = async () => {
    if (!agent || busy) return
    setBusy(true)
    setError(null)
    try {
      await window.studio.agents.update(target.host, target.id, { allowedFolders: folders, allowGh, accountId, isolated })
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
        {agent && <SandboxNote host={target.host} />}
        {agent && (
          <div className="agent-settings-section">
            <div className="agent-settings-label">Allowed folders</div>
            <div className="agent-settings-help">{FOLDERS_HELP}</div>
            <AllowedFoldersEditor host={target.host} folders={folders} onChange={setFolders} disabled={busy} />
            <div className="agent-settings-label">Claude account</div>
            <AccountPicker host={target.host} value={accountId} onChange={setAccountId} disabled={busy} />
            <div className="agent-settings-label">Tools</div>
            <GhToggle value={allowGh} onChange={setAllowGh} disabled={busy} />
            <div className="agent-settings-label">Unattended</div>
            <IsolatedToggle host={target.host} value={isolated} onChange={setIsolated} disabled={busy} />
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
        {agent && (
          <div className="agent-danger-zone">
            <div className="agent-danger-text">
              <div className="agent-settings-label">Delete agent</div>
              <div className="agent-settings-help">Stops its sessions and moves its home to the trash. Nothing is erased.</div>
            </div>
            <button className="btn btn-primary btn-danger" disabled={busy} onClick={() => askDelete(target.id, target.host)}>
              Delete agent…
            </button>
          </div>
        )}
      </div>
    </div>
  )
}

/** Where `remove` moves an agent's home: agents/.trash beside it. */
const trashOf = (home: string): string => home.replace(/[\\/][^\\/]+[\\/]?$/, '') + '/.trash'

/** Rendered once (App), above the settings dialog. Confirms deleting the agent
 *  in the store's `deleting`, then deletes it: the engine ends its sessions and
 *  moves its home to agents/.trash; here its character leaves the team. Its
 *  sessions drop out of the pushed session list, which closes their tabs. An
 *  agent already gone from its host can still be dropped from the team. */
export function DeleteAgentDialog() {
  const target = useAgentSettingsStore((s) => s.deleting)
  const closeDelete = useAgentSettingsStore((s) => s.closeDelete)
  const { agent, error, setError, missing } = useAgentInfo(target)
  const [busy, setBusy] = useState(false)
  if (!target) return null

  const forget = () => {
    const chars = useCharactersStore.getState()
    for (const c of chars.characters) {
      if (c.agent?.id === target.id && (c.agent.host ?? null) === target.host) chars.removeCharacter(c.id)
    }
    const st = useAgentSettingsStore.getState()
    if (st.target?.id === target.id && st.target.host === target.host) st.close()
    closeDelete()
  }
  const cancel = () => !busy && closeDelete()

  const remove = async () => {
    if (!agent || busy) return
    setBusy(true)
    setError(null)
    try {
      await window.studio.agents.remove(target.host, target.id)
      forget()
    } catch (err) {
      setError(ipcError(err))
    } finally {
      setBusy(false)
    }
  }

  const open = agent?.openTasks ?? 0
  return (
    <div className="modal-overlay" onMouseDown={(e) => e.target === e.currentTarget && cancel()}>
      <div className="modal modal-small" onKeyDown={(e) => e.key === 'Escape' && cancel()}>
        <h2 className="modal-title">{agent ? `Delete agent “${agent.name}”?` : 'Delete agent?'}</h2>
        {agent && (
          <div className="modal-detail agent-delete-detail">
            <p>
              Its sessions are stopped
              {open > 0 ? `, including ${open} open task${open === 1 ? '' : 's'}` : ''}.
            </p>
            <p>
              Its home (ROLE.md, MEMORY.md, state, cloned repos and task worktrees) is moved to{' '}
              <code>{trashOf(agent.home)}</code>
              {target.host ? ` on ${hostLabel(target.host)}` : ''}, not erased.
            </p>
            <p>Branches are kept, including any already pushed to remotes.</p>
          </div>
        )}
        {missing ? (
          <div className="modal-detail">It no longer exists on {hostLabel(target.host)}. Remove it from the Team list?</div>
        ) : (
          error && <div className="new-agent-error">{error}</div>
        )}
        <div className="modal-actions">
          <button className="btn" onClick={cancel} disabled={busy} autoFocus>
            Cancel
          </button>
          {missing ? (
            <button className="btn btn-primary btn-danger" onClick={forget}>
              Remove from team
            </button>
          ) : (
            <button className="btn btn-primary btn-danger" onClick={() => void remove()} disabled={!agent || busy}>
              {busy ? 'Deleting…' : 'Delete agent'}
            </button>
          )}
        </div>
      </div>
    </div>
  )
}
