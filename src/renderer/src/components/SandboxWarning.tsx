import { Fragment, useState } from 'react'
import { TriangleAlert } from 'lucide-react'
import {
  sandboxFixSteps,
  sandboxProblemSummary,
  type SandboxCheck
} from '../../../shared/sandbox-check'
import { failingChecks, sandboxKey, useSandboxStore } from '../sandbox-store'
import { Banner } from './Banner'

// Warnings for hosts where Claude Code's Bash sandbox can't run (Linux without
// bwrap/socat, or with user namespaces blocked): a banner per host, a short
// inline note for the agent dialogs, and the "How to fix" dialog both open.

/** "agent-vm1" for 'ssh:me@agent-vm1', "this computer" for 'local'. */
export function sandboxHostName(hostKey: string): string {
  if (hostKey === 'local') return 'this computer'
  const host = hostKey.slice('ssh:'.length)
  return host.slice(host.lastIndexOf('@') + 1)
}

const headline = (hostKey: string): string =>
  `Sandbox can't run on ${sandboxHostName(hostKey)} — agent commands will ask for approval.`

/** One orange strip per host whose sandbox can't run, until dismissed. */
export function SandboxBanners() {
  const checks = useSandboxStore((s) => s.checks)
  const dismissed = useSandboxStore((s) => s.dismissed)
  const dismiss = useSandboxStore((s) => s.dismiss)
  const openFix = useSandboxStore((s) => s.openFix)
  const failing = failingChecks(checks).filter((c) => !dismissed[c.hostKey])
  return (
    <>
      {failing.map((c) => (
        <Banner
          key={c.hostKey}
          tone="warning"
          title={sandboxProblemSummary(c)}
          onDismiss={() => dismiss(c.hostKey)}
          dismissTitle="Hide for this session"
        >
          <span className="banner-text">
            <strong>{headline(c.hostKey)}</strong>{' '}
            <span className="banner-muted">({sandboxProblemSummary(c)})</span>
          </span>
          <button className="banner-action" onClick={() => openFix(c.hostKey)}>
            How to fix
          </button>
        </Banner>
      ))}
    </>
  )
}

/** Inline note for a host (null = this machine) in the agent dialogs; nothing
 *  when its sandbox is fine or not yet checked. */
export function SandboxNote({ host }: { host: string | null }) {
  const key = sandboxKey(host)
  const check = useSandboxStore((s) => s.checks[key])
  const openFix = useSandboxStore((s) => s.openFix)
  if (!check || !check.checked || check.ok) return null
  return (
    <div className="sandbox-note" role="status">
      <TriangleAlert size={14} className="sandbox-note-icon" />
      <span>
        Sandbox can't run on {sandboxHostName(key)} ({sandboxProblemSummary(check)}), so this agent's commands will
        ask for approval.{' '}
        <button className="sandbox-note-link" onClick={() => openFix(key)}>
          How to fix
        </button>
      </span>
    </div>
  )
}

function CopyBlock({ text }: { text: string }) {
  const [copied, setCopied] = useState(false)
  return (
    <div className="sandbox-fix-code">
      <pre>{text}</pre>
      <button
        className={`sandbox-fix-copy codicon ${copied ? 'codicon-check' : 'codicon-copy'}`}
        title={copied ? 'Copied' : 'Copy'}
        aria-label="Copy commands"
        onClick={() => {
          void navigator.clipboard.writeText(text).then(() => {
            setCopied(true)
            setTimeout(() => setCopied(false), 1500)
          })
        }}
      />
    </div>
  )
}

function statusLine(c: SandboxCheck): string {
  if (c.ok) return `The sandbox can run on ${sandboxHostName(c.hostKey)} now. Reconnect, or restart open sessions, to use it.`
  const facts = [
    `bwrap ${c.hasBwrap ? (c.bwrapWorks ? 'works' : 'installed, fails') : 'missing'}`,
    `socat ${c.hasSocat ? 'installed' : 'missing'}`
  ]
  if (c.apparmorRestrictUserns !== null) facts.push(`apparmor_restrict_unprivileged_userns = ${c.apparmorRestrictUserns}`)
  if (c.usernsClone !== null) facts.push(`unprivileged_userns_clone = ${c.usernsClone}`)
  return facts.join(' · ')
}

/** Rendered once (App): the "How to fix" dialog for the store's `fixFor`. */
export function SandboxFixDialog() {
  const fixFor = useSandboxStore((s) => s.fixFor)
  const check = useSandboxStore((s) => (s.fixFor ? s.checks[s.fixFor] : undefined))
  const checking = useSandboxStore((s) => (s.fixFor ? !!s.checking[s.fixFor] : false))
  const close = useSandboxStore((s) => s.closeFix)
  const recheck = useSandboxStore((s) => s.recheck)
  if (!fixFor || !check) return null
  const name = sandboxHostName(fixFor)
  const steps = check.ok ? [] : sandboxFixSteps(check)
  return (
    <div className="modal-overlay" onMouseDown={(e) => e.target === e.currentTarget && close()}>
      <div className="modal sandbox-fix-dialog" onKeyDown={(e) => e.key === 'Escape' && close()}>
        <h2 className="modal-title">Sandbox on {name}</h2>
        <div className="modal-detail">
          Agent sessions run their commands in Claude Code's sandbox. On Linux it needs <code>bwrap</code> (bubblewrap)
          and <code>socat</code>, and bwrap must be allowed to create user namespaces. Agent Studio can't change this
          for you because it needs sudo. Run these on {name}:
        </div>
        <div className="sandbox-fix-status">{statusLine(check)}</div>
        {check.bwrapError && !check.ok && (
          <div className="sandbox-fix-status">
            bwrap said: <code>{check.bwrapError}</code>
          </div>
        )}
        {steps.map((step, i) => (
          <Fragment key={i}>
            <div className="sandbox-fix-step">
              {i + 1}. {step.title}
            </div>
            {step.note && <div className="agent-settings-help">{step.note}</div>}
            <CopyBlock text={step.commands} />
          </Fragment>
        ))}
        <div className="modal-actions">
          <button className="btn" disabled={checking} onClick={() => void recheck(fixFor)}>
            {checking ? 'Checking…' : 'Check again'}
          </button>
          <button className="btn btn-primary" onClick={close}>
            Close
          </button>
        </div>
      </div>
    </div>
  )
}
