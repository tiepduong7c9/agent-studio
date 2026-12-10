import { forwardRef, useImperativeHandle, useState } from 'react'
import type { AcpMcpServer } from '../../../shared/acp'
import { useAcpStore } from '../acp/store'
import { useToastStore } from '../toast-store'
import { ContextMenu, type MenuItem } from './ContextMenu'
import type { PanelHandle } from './RightPanel'

// MCP tab (side panel): the MCP servers the active session loaded and their
// status. The engine reads them off the SDK's per-turn init message (see
// acp-session.cjs _onInit), so the list appears after the session's first turn
// and each status is as of the start of the latest turn: on a session's first
// turn every server usually still reads "Connecting". There is no live status
// call we can reach (the SDK's mcp_status control request is the adapter's), so
// "Check now" (and the header's refresh) sends /mcp to the session: the adapter
// answers it in the chat, and that turn's init refreshes this list.

// Order statuses the way the adapter's /mcp output does: problems first.
const STATUS_ORDER = ['failed', 'needs-auth', 'pending', 'connected', 'disabled']
const STATUS_LABELS: Record<string, string> = {
  connected: 'Connected',
  failed: 'Failed',
  'needs-auth': 'Needs authentication',
  pending: 'Connecting',
  disabled: 'Disabled'
}
// Where a server is configured (the SDK's McpServerStatus.source). 'dynamic' is
// one passed in at session start — Agent Studio's own server on the controller,
// and anything the adapter adds. Unknown values show as-is.
const SOURCE_LABELS: Record<string, string> = {
  user: 'User',
  project: 'Project',
  local: 'Local',
  plugin: 'Plugin',
  dynamic: 'Session',
  sdk: 'SDK',
  managed: 'Managed',
  enterprise: 'Enterprise',
  claudeai: 'claude.ai',
  agent: 'Agent'
}

function rank(status: string): number {
  const i = STATUS_ORDER.indexOf(status)
  return i === -1 ? STATUS_ORDER.length : i
}

interface Props {
  /** The session on screen, or null when none is. */
  sid: string | null
  filter: string
}

export const McpPanel = forwardRef<PanelHandle, Props>(({ sid, filter }, ref) => {
  const servers = useAcpStore((s) => (sid ? s.threads.get(sid)?.mcpServers : undefined))
  const busy = useAcpStore((s) => (sid ? s.threads.get(sid)?.claudeStatus === 'working' : false))
  // Sections the user collapsed/expanded, by status. Unset → the default:
  // "Needs authentication" starts collapsed (claude.ai connectors you never
  // signed in to land there and can run to dozens), the rest open.
  const [open, setOpen] = useState<Record<string, boolean>>({})
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null)
  const pushToast = useToastStore((s) => s.push)

  // A live read: the adapter answers /mcp in the chat, and that turn's init
  // refreshes this list too.
  const checkNow = () => {
    if (!sid) return
    window.studio.acp.prompt(sid, [{ type: 'text', text: '/mcp' }]).catch((err: any) => {
      pushToast('danger', err?.message || String(err))
    })
  }

  useImperativeHandle(ref, () => ({ refresh: checkNow, collapseAll: () => setOpen({}) }))

  if (!sid) return <div className="panel-placeholder">No session open</div>

  const header = (
    <div className="mcp-toolbar">
      <span className="mcp-summary">{servers ? summaryOf(servers) : 'Not reported yet'}</span>
      <button
        className="session-skill-inject"
        onClick={checkNow}
        disabled={busy}
        title={busy ? 'The session is busy' : 'Run /mcp in the session for a live status read'}
      >
        Check now
      </button>
    </div>
  )

  if (!servers) {
    return (
      <div className="session-skills mcp-panel">
        {header}
        <div className="skills-sec-empty">The list shows after the session's first turn.</div>
      </div>
    )
  }

  const f = filter.toLowerCase()
  const shown = servers.filter((s) => !f || s.name.toLowerCase().includes(f))
  const groups = new Map<string, AcpMcpServer[]>()
  for (const s of shown) groups.set(s.status, [...(groups.get(s.status) ?? []), s])
  const ordered = [...groups.entries()].sort((a, b) => rank(a[0]) - rank(b[0]))

  const copyName = async (s: AcpMcpServer) => {
    try {
      await navigator.clipboard.writeText(s.name)
      pushToast('info', 'Copied name')
    } catch {
      pushToast('danger', 'Could not copy the name')
    }
  }

  return (
    <div className="session-skills mcp-panel">
      {header}
      {shown.length === 0 && (
        <div className="skills-sec-empty">{servers.length === 0 ? 'This session has no MCP servers' : 'No matching servers'}</div>
      )}
      {ordered.map(([status, list]) => {
        // A filter opens every section, so a match is never hidden.
        const isOpen = f ? true : (open[status] ?? status !== 'needs-auth')
        return (
          <div key={status}>
            <button
              className="skills-sec-label mcp-sec"
              onClick={() => setOpen((o) => ({ ...o, [status]: !isOpen }))}
            >
              <span>
                <span className={`codicon codicon-chevron-${isOpen ? 'down' : 'right'} mcp-chevron`} />
                {STATUS_LABELS[status] ?? status} ({list.length})
              </span>
            </button>
            {isOpen &&
              list
                .sort((a, b) => a.name.localeCompare(b.name))
                .map((s) => {
                  const source = s.source ? (SOURCE_LABELS[s.source] ?? s.source) : null
                  return (
                    <div
                      key={s.name}
                      className="session-skill-row mcp-row"
                      title={`${s.name}: ${STATUS_LABELS[s.status] ?? s.status}${source ? ` (${source})` : ''}`}
                      onContextMenu={(e) => {
                        e.preventDefault()
                        setMenu({ x: e.clientX, y: e.clientY, items: [{ label: 'Copy Name', run: () => void copyName(s) }] })
                      }}
                    >
                      <span className={`mcp-dot mcp-${s.status}`} />
                      <div className="session-skill-text">
                        <div className="session-skill-name">{s.name}</div>
                      </div>
                      {source && <span className="mcp-source">{source}</span>}
                    </div>
                  )
                })}
          </div>
        )
      })}
      {menu && <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} />}
    </div>
  )
})

function summaryOf(servers: AcpMcpServer[]): string {
  if (servers.length === 0) return 'No servers'
  const counts = new Map<string, number>()
  for (const s of servers) counts.set(s.status, (counts.get(s.status) ?? 0) + 1)
  return [...counts.entries()]
    .sort((a, b) => rank(a[0]) - rank(b[0]))
    .map(([status, n]) => `${n} ${(STATUS_LABELS[status] ?? status).toLowerCase()}`)
    .join(' · ')
}

McpPanel.displayName = 'McpPanel'
