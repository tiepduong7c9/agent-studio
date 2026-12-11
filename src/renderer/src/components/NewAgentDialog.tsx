import { useState } from 'react'
import { Dices } from 'lucide-react'
import type { SessionMeta } from '../../../shared/acp'
import { CHARACTER_ACCENTS, randomLook, useCharactersStore, type Character } from '../characters-store'
import { CharacterAvatar } from './CharacterAvatar'
import { AccountPicker } from './AccountPicker'
import { AllowedFoldersEditor, FOLDERS_HELP, GhToggle, ipcError } from './AgentSettingsDialog'

// New agent: a face, a name, an optional one-line role, and the host it lives
// on. Creating it makes the agent's home on that host and opens its front
// chat, where the agent interviews you to write its own ROLE.md.

export function NewAgentDialog({
  remoteHosts,
  onCreated,
  onCancel
}: {
  /** Configured SSH hosts ("user@host") the agent could live on. */
  remoteHosts: string[]
  onCreated: (session: SessionMeta) => void
  onCancel: () => void
}) {
  const characters = useCharactersStore((s) => s.characters)
  const addCharacter = useCharactersStore((s) => s.addCharacter)
  const assign = useCharactersStore((s) => s.assign)
  const [name, setName] = useState('')
  const [role, setRole] = useState('')
  const [host, setHost] = useState<string>('')
  const [look, setLook] = useState(randomLook)
  const [accent] = useState(
    () => CHARACTER_ACCENTS.find((a) => !characters.some((c) => c.accent === a)) ?? CHARACTER_ACCENTS[0]
  )
  const [folders, setFolders] = useState<string[]>([])
  const [allowGh, setAllowGh] = useState(false)
  const [accountId, setAccountId] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const preview: Character = { id: 'new-agent', name, role, accent, look }

  const create = async () => {
    if (!name.trim() || busy) return
    setBusy(true)
    setError(null)
    try {
      const { agent, session } = await window.studio.agents.create({
        host: host || null,
        name: name.trim(),
        role: role.trim() || undefined,
        allowedFolders: folders,
        allowGh,
        accountId
      })
      const cid = addCharacter({
        name: name.trim(),
        role: role.trim(),
        accent,
        look,
        agent: { id: agent.id, host: agent.host ?? null }
      })
      assign(session.id, cid)
      onCreated(session)
    } catch (err: any) {
      setError(ipcError(err))
      setBusy(false)
    }
  }

  return (
    <div className="modal-overlay" onMouseDown={(e) => e.target === e.currentTarget && !busy && onCancel()}>
      <div className="modal new-agent-dialog">
        <h2 className="modal-title">New agent</h2>
        <div className="modal-detail">
          An agent keeps its own role and memory across conversations. After you create it, it asks you a few
          questions to set itself up.
        </div>
        <div className="new-agent-body">
          <div className="new-agent-face">
            <CharacterAvatar character={preview} size={72} title="" motion="idle" />
            <button className="btn new-agent-shuffle" onClick={() => setLook(randomLook())} disabled={busy}>
              <Dices size={14} /> Shuffle
            </button>
          </div>
          <div className="new-agent-fields">
            <label className="new-agent-field">
              <span>Name</span>
              <input
                className="dialog-input"
                autoFocus
                placeholder="e.g. Ticket Assistant"
                value={name}
                disabled={busy}
                onChange={(e) => setName(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') void create()
                  if (e.key === 'Escape' && !busy) onCancel()
                }}
              />
            </label>
            <label className="new-agent-field">
              <span>What it's for (optional)</span>
              <input
                className="dialog-input"
                placeholder="e.g. works through Clachan tickets and opens PRs"
                value={role}
                disabled={busy}
                onChange={(e) => setRole(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') void create()
                }}
              />
            </label>
            <label className="new-agent-field">
              <span>Lives on</span>
              <select
                className="dialog-input"
                value={host}
                disabled={busy}
                onChange={(e) => {
                  // Folders belong to a host: a new host starts with none.
                  setHost(e.target.value)
                  setFolders([])
                  setAccountId(null)
                }}
              >
                <option value="">This computer</option>
                {remoteHosts.map((h) => (
                  <option key={h} value={h}>
                    {h}
                  </option>
                ))}
              </select>
            </label>
          </div>
        </div>
        <div className="agent-settings-section">
          <div className="agent-settings-label">Allowed folders</div>
          <div className="agent-settings-help">{FOLDERS_HELP} You can change them later.</div>
          <AllowedFoldersEditor host={host || null} folders={folders} onChange={setFolders} disabled={busy} />
          <GhToggle value={allowGh} onChange={setAllowGh} disabled={busy} />
          <div className="agent-settings-label">Claude account</div>
          <AccountPicker host={host || null} value={accountId} onChange={setAccountId} disabled={busy} />
        </div>
        {error && <div className="new-agent-error">{error}</div>}
        <div className="modal-actions">
          <button className="btn" onClick={onCancel} disabled={busy}>
            Cancel
          </button>
          <button className="btn btn-primary" onClick={() => void create()} disabled={!name.trim() || busy}>
            {busy ? 'Creating…' : 'Create and set up'}
          </button>
        </div>
      </div>
    </div>
  )
}
