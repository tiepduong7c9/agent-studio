import { useCallback, useEffect, useState } from 'react'
import type { ClaudeAccount } from '../../../shared/acp'
import { TerminalView } from './TerminalView'
import { loginCodeInput, looksLikeLoginCode } from '../login-code'

// Which Claude account an agent runs on: the host user's own login, or one of
// the extra accounts on that host (each its own Claude config folder, signed
// in once with Claude's own login, run here in a terminal on the host).

const errText = (err: any): string =>
  String(err?.message || err).replace(/^Error invoking remote method '[^']*': (?:Error: )?/, '')

/** Claude's own login for an account, in a terminal on its host. */
function LoginDialog({ host, account, onClose }: { host: string | null; account: ClaudeAccount; onClose: () => void }) {
  const [command, setCommand] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  useEffect(() => {
    window.studio.agents.accounts
      .loginCommand(host, account.id)
      .then(setCommand)
      .catch((err) => setError(errText(err)))
  }, [host, account.id])
  // The sign-in code goes in through a field, not a paste into the terminal:
  // Claude's login turns echo off while it waits, so a pasted code never shows.
  const [ptyId, setPtyId] = useState<string | null>(null)
  const [code, setCode] = useState('')
  const [sent, setSent] = useState(false)
  // A rejected code ends the login; "Start again" remounts the terminal to rerun it.
  const [run, setRun] = useState(0)
  const sendCode = (): void => {
    const input = loginCodeInput(code)
    if (!input || !ptyId) return
    window.studio.terminal.input(ptyId, input)
    setCode('')
    setSent(true)
  }
  return (
    // Nested in the settings dialog: keep keys typed into the terminal (Escape…) from reaching it.
    <div className="modal-overlay account-login-overlay" onKeyDown={(e) => e.stopPropagation()} onMouseDown={(e) => e.stopPropagation()}>
      <div className="modal account-login-dialog">
        <h2 className="modal-title">Sign in: {account.name}</h2>
        <div className="modal-detail">
          Claude's login runs below{host ? ` on ${host}` : ''}. Sign in with the Claude account this should use — it
          opens your browser{host ? ', or gives you a link to open' : ''}. If the page shows a code, paste it in
          the box below the terminal and press Send. When it says you're logged in, close this.
        </div>
        {error && <div className="new-agent-error">{error}</div>}
        <div className="account-login-terminal">
          {command && (
            <TerminalView
              key={run}
              wsId=""
              cwd={account.configDir}
              host={host}
              active
              initialInput={`${command}\r`}
              onStart={setPtyId}
            />
          )}
        </div>
        <div className="account-login-code">
          <input
            className="dialog-input"
            placeholder="Paste the code from the sign-in page"
            spellCheck={false}
            autoComplete="off"
            value={code}
            disabled={!ptyId}
            onChange={(e) => {
              setCode(e.target.value)
              setSent(false)
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter') sendCode()
            }}
          />
          <button className="btn" disabled={!ptyId || !loginCodeInput(code)} onClick={sendCode}>
            Send code
          </button>
        </div>
        {code.trim() && !looksLikeLoginCode(code) ? (
          <div className="agent-settings-help">
            That doesn't look like the whole code — copy all of it (it has a # in the middle).
          </div>
        ) : sent ? (
          <div className="agent-settings-help">Sent. The terminal says whether it worked.</div>
        ) : null}
        <div className="modal-actions">
          <button
            className="btn"
            disabled={!command}
            onClick={() => {
              setPtyId(null)
              setCode('')
              setSent(false)
              setRun((n) => n + 1)
            }}
          >
            Start again
          </button>
          <button className="btn btn-primary" onClick={onClose}>
            Done
          </button>
        </div>
      </div>
    </div>
  )
}

export function AccountPicker({
  host,
  value,
  onChange,
  disabled
}: {
  /** The agent's host ("user@host"), null = this machine. */
  host: string | null
  /** Account id, null = the host user's own login. */
  value: string | null
  onChange: (id: string | null) => void
  disabled?: boolean
}) {
  const [accounts, setAccounts] = useState<ClaudeAccount[]>([])
  const [adding, setAdding] = useState(false)
  const [newName, setNewName] = useState('')
  const [login, setLogin] = useState<ClaudeAccount | null>(null)
  const [error, setError] = useState<string | null>(null)

  const reload = useCallback(
    () =>
      window.studio.agents.accounts
        .list(host)
        .then(setAccounts)
        .catch(() => setAccounts([])),
    [host]
  )
  useEffect(() => {
    void reload()
  }, [reload])

  const selected = value ? accounts.find((a) => a.id === value) : null

  const create = async () => {
    if (!newName.trim()) return
    setError(null)
    try {
      const acct = await window.studio.agents.accounts.create(host, newName.trim())
      await reload()
      onChange(acct.id)
      setAdding(false)
      setNewName('')
      setLogin(acct)
    } catch (err) {
      setError(errText(err))
    }
  }

  return (
    <div className="account-picker">
      <select
        className="dialog-input"
        value={value ?? ''}
        disabled={disabled}
        onChange={(e) => {
          if (e.target.value === '__add') setAdding(true)
          else onChange(e.target.value || null)
        }}
      >
        <option value="">Your own Claude login{host ? ` on ${host}` : ''}</option>
        {accounts.map((a) => (
          <option key={a.id} value={a.id}>
            {a.name}
            {a.loggedIn ? (a.email ? ` — ${a.email}` : '') : ' — not signed in'}
          </option>
        ))}
        {value && !selected && accounts.length > 0 && <option value={value}>(missing account)</option>}
        <option value="__add">Add account…</option>
      </select>
      {adding && (
        <div className="agent-folder-add">
          <input
            className="dialog-input"
            autoFocus
            placeholder="Account name, e.g. Work"
            value={newName}
            onChange={(e) => setNewName(e.target.value)}
            onKeyDown={(e) => {
              e.stopPropagation()
              if (e.key === 'Enter') void create()
              if (e.key === 'Escape') setAdding(false)
            }}
          />
          <button className="btn btn-primary" disabled={!newName.trim()} onClick={() => void create()}>
            Add and sign in
          </button>
          <button className="btn" onClick={() => setAdding(false)}>
            Cancel
          </button>
        </div>
      )}
      {selected && (
        <div className="account-status">
          {selected.loggedIn ? (
            <span className="agent-settings-help">Signed in{selected.email ? ` as ${selected.email}` : ''}.</span>
          ) : (
            <span className="account-warn">Not signed in: the agent can't work until it is.</span>
          )}
          <button className="btn" disabled={disabled} onClick={() => setLogin(selected)}>
            {selected.loggedIn ? 'Sign in again' : 'Sign in'}
          </button>
        </div>
      )}
      {error && <div className="new-agent-error">{error}</div>}
      {login && (
        <LoginDialog
          host={host}
          account={login}
          onClose={() => {
            setLogin(null)
            void reload()
          }}
        />
      )}
    </div>
  )
}
