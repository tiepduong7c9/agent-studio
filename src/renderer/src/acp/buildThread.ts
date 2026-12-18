// Pure reducer from the raw ACP event stream to renderable thread items.
// Ported from ccremote's AcpThread; streaming chunks coalesce into the trailing
// item of the same kind, tool_call_update patches the matching tool card, and a
// single plan card updates in place.

import type { AcpContentBlock, AcpEvent, AcpElicitationRequest, AcpElicitationResponse, AcpPlanEntry, AcpPermissionRequest, AcpToolContent } from './protocol'

/** An inline image on a user message (base64 ACP image content block). */
export type ThreadImage = { mimeType: string; data: string }

export type ThreadItem =
  | { kind: 'user'; id: string; text: string; images?: ThreadImage[]; meta?: unknown }
  | { kind: 'assistant'; id: string; text: string }
  | { kind: 'thought'; id: string; text: string; startedAt?: number; endedAt?: number }
  | { kind: 'tool'; id: string; toolCallId: string; title: string; status: string; toolKind?: string; content: AcpToolContent[] }
  | { kind: 'plan'; id: string; entries: AcpPlanEntry[] }
  | { kind: 'permission'; id: string; requestId: string; request: AcpPermissionRequest; resolved?: string }
  | { kind: 'elicitation'; id: string; requestId: string; request: AcpElicitationRequest; resolved?: AcpElicitationResponse }
  | { kind: 'notice'; id: string; text: string; notice?: string }
  | { kind: 'interrupted'; id: string }
  | { kind: 'error'; id: string; message: string }

/** A tool card animates until its status settles; everything else reads as running. */
export function isToolRunning(status: string): boolean {
  return status !== 'completed' && status !== 'failed' && status !== 'cancelled'
}

export function textOf(c: AcpContentBlock | undefined): string {
  if (!c) return ''
  if (typeof (c as { text?: unknown }).text === 'string') return (c as { text: string }).text
  return ''
}

/** Pull image content blocks (base64) out of a user prompt's blocks. */
export function imagesOf(blocks: AcpContentBlock[]): ThreadImage[] {
  const out: ThreadImage[] = []
  for (const b of blocks) {
    const bb = b as { type?: string; data?: unknown; mimeType?: unknown }
    if (bb.type === 'image' && typeof bb.data === 'string' && typeof bb.mimeType === 'string') {
      out.push({ mimeType: bb.mimeType, data: bb.data })
    }
  }
  return out
}

export function buildThread(events: AcpEvent[]): ThreadItem[] {
  const items: ThreadItem[] = []
  const toolIndex = new Map<string, number>()
  let planIndex = -1

  // A turn that was interrupted (or blew up) may never deliver the terminal
  // tool_call_update for whatever was in flight, which would leave those cards
  // animating forever. Settle them when the turn ends. A trailing update that
  // does arrive later still patches the card back to its real status.
  const settleOpenTools = (): void => {
    for (const idx of toolIndex.values()) {
      const it = items[idx]
      if (it && it.kind === 'tool' && isToolRunning(it.status)) it.status = 'cancelled'
    }
  }

  events.forEach((e, idx) => {
    // Item ids key off the event's daemon seq (for a merged history event, the
    // seq of its first chunk — the one a live client saw first), so a thread
    // built live and the same thread reloaded from the daemon's compacted
    // history get the same ids. Bookmarks rely on that. Events without a seq
    // fall back to their position.
    const s = e.firstSeq ?? e.seq
    const i = typeof s === 'number' ? `s${s}` : String(idx)
    if (e.type === 'acp_user') {
      const images = imagesOf(e.blocks)
      // _meta the app put on its own prompts (task-update notices: acp/app-messages.ts).
      const meta = e.blocks.find((b) => b._meta != null)?._meta
      items.push({ kind: 'user', id: `u${i}`, text: e.blocks.map(textOf).join(''), images: images.length ? images : undefined, ...(meta != null ? { meta } : {}) })
    } else if (e.type === 'acp_update') {
      const u = e.update
      const su = u.sessionUpdate
      if (su === 'agent_message_chunk') {
        const last = items[items.length - 1]
        if (last && last.kind === 'assistant') last.text += textOf((u as { content: AcpContentBlock }).content)
        else items.push({ kind: 'assistant', id: `a${i}`, text: textOf((u as { content: AcpContentBlock }).content) })
      } else if (su === 'agent_thought_chunk') {
        const last = items[items.length - 1]
        const chunk = textOf((u as { content: AcpContentBlock }).content)
        // Span the thought from the first to the most recent chunk's arrival time.
        if (last && last.kind === 'thought') { last.text += chunk; if (e.rxAt != null) last.endedAt = e.rxAt }
        else items.push({ kind: 'thought', id: `t${i}`, text: chunk, startedAt: e.rxAt, endedAt: e.rxAt })
      } else if (su === 'user_message_chunk') {
        const last = items[items.length - 1]
        if (last && last.kind === 'user') last.text += textOf((u as { content: AcpContentBlock }).content)
        else items.push({ kind: 'user', id: `uc${i}`, text: textOf((u as { content: AcpContentBlock }).content) })
      } else if (su === 'tool_call') {
        const tu = u as { toolCallId: string; title?: string; kind?: string; status?: string; content?: AcpToolContent[] }
        toolIndex.set(tu.toolCallId, items.length)
        items.push({ kind: 'tool', id: `tool${i}`, toolCallId: tu.toolCallId, title: tu.title || 'Tool', status: tu.status || 'pending', toolKind: tu.kind, content: tu.content || [] })
      } else if (su === 'tool_call_update') {
        const tu = u as { toolCallId: string; title?: string; kind?: string; status?: string; content?: AcpToolContent[] }
        const idx = toolIndex.get(tu.toolCallId)
        if (idx != null) {
          const it = items[idx] as Extract<ThreadItem, { kind: 'tool' }>
          if (tu.status) it.status = tu.status
          if (tu.title) it.title = tu.title
          if (tu.kind) it.toolKind = tu.kind
          if (tu.content && tu.content.length) it.content = tu.content
        } else {
          toolIndex.set(tu.toolCallId, items.length)
          items.push({ kind: 'tool', id: `tool${i}`, toolCallId: tu.toolCallId, title: tu.title || 'Tool', status: tu.status || 'pending', toolKind: tu.kind, content: tu.content || [] })
        }
      } else if (su === 'plan') {
        const pu = u as { entries: AcpPlanEntry[] }
        if (planIndex >= 0) (items[planIndex] as Extract<ThreadItem, { kind: 'plan' }>).entries = pu.entries
        else { planIndex = items.length; items.push({ kind: 'plan', id: `plan${i}`, entries: pu.entries }) }
      }
    } else if (e.type === 'acp_permission') {
      items.push({ kind: 'permission', id: `perm${i}`, requestId: e.requestId, request: e.request, resolved: e.resolved })
    } else if (e.type === 'acp_elicitation') {
      items.push({ kind: 'elicitation', id: `elicit${i}`, requestId: e.requestId, request: e.request, resolved: e.resolved })
    } else if (e.type === 'acp_stop') {
      if (e.stopReason && /cancel/i.test(e.stopReason)) {
        settleOpenTools()
        items.push({ kind: 'interrupted', id: `stop${i}` })
      }
    } else if (e.type === 'acp_notice') {
      items.push({ kind: 'notice', id: `notice${i}`, text: e.text, notice: e.notice })
    } else if (e.type === 'acp_error') {
      settleOpenTools()
      items.push({ kind: 'error', id: `err${i}`, message: e.message })
    }
  })
  return items
}

/** The conversation's opening human prompt, collapsed to one line (heading recap). */
export function recapOf(events: AcpEvent[]): string | null {
  const clean = (s: string) => s.trim().replace(/\s+/g, ' ')
  for (const e of events) {
    if (e.type !== 'acp_user') continue
    for (const b of e.blocks) {
      const t = (b as { text?: unknown }).text
      if (typeof t === 'string' && t.trim() && !t.trim().startsWith('<')) return clean(t)
    }
  }
  return null
}

/** Friendly model label, e.g. "claude-opus-4-…" -> "Opus 4.x". */
export function modelLabel(id?: string | null): string | null {
  if (!id) return null
  const lower = id.toLowerCase()
  const fam = lower.includes('opus') ? 'Opus' : lower.includes('sonnet') ? 'Sonnet' : lower.includes('haiku') ? 'Haiku' : null
  if (!fam) return id
  const ver = id.match(/(\d+)-(\d+)/)
  return ver ? `${fam} ${ver[1]}.${ver[2]}` : fam
}
