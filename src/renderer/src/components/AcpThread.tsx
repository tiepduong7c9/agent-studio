import { createContext, memo, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import ReactMarkdown, { defaultUrlTransform } from 'react-markdown'
import remarkGfm from 'remark-gfm'
import {
  AlertTriangle, BrainCircuit, Check, ChevronDown, ChevronRight, CircleHelp, CircleSlash,
  AtSign, Clock, Copy, Cpu, FileText, FolderTree, Gauge, Globe, ListTodo, Loader2, Pencil, Search,
  ShieldQuestion, Square, Bookmark, BookmarkCheck, BookmarkPlus, SquareArrowOutUpRight, Terminal, Trash2, Wrench, X, ArrowDown, ArrowUp, Zap
} from 'lucide-react'
import type { LucideIcon } from 'lucide-react'
import type { AcpConversation, SkillRef } from '../../../shared/acp'
import { filterConversations, isSessionId, parseResume, resolveResumeId, resumeDetail } from '../resume-command'
import { Mermaid, mermaidSource } from './Mermaid'
import {
  ChatImage, ChatMediaContext, CopyButton, HtmlBlock, ImageLightbox, collectGallery, htmlSource,
  type ChatMediaCtx, type GalleryImage
} from './ChatMedia'
import { isFenceClosed, textKey, toolImageUrls } from '../acp/chat-media'
import { useAcpStore } from '../acp/store'
import { useSessionsStore } from '../acp/sessions-store'
import { useViewPrefsStore } from '../view-prefs-store'
import { buildThread, isToolRunning, modelLabel, textOf, type ThreadItem } from '../acp/buildThread'
import type {
  AcpCommand, AcpEffortState, AcpElicitationRequest, AcpElicitationResponse, AcpElicitationValue,
  AcpEnumOption, AcpModeState, AcpModelInfo, AcpModelState, AcpToolContent
} from '../acp/protocol'
import { ASK_OPTION_META_KEY } from '../acp/protocol'
import { useCommandHistory } from '../acp/command-history'
import { useDrafts } from '../acp/drafts-store'
import { useBookmarksStore, useSessionBookmarks, type Bookmark as ThreadBookmark } from '../acp/bookmarks-store'
import { relTime } from '../session-format'
import { fileTabId, htmlTabId, planTabId, useTabsStore } from '../tabs-store'
import { makeMatcher, pathTokens, type FileMatch, type FileMatcher } from '../acp/file-refs'
import type { ProjectInfo } from '../../../shared/types'
import { parseAppMessage } from '../acp/app-messages'
import { AppMessageCard } from './AppMessageCard'

import './AcpThread.css'

const acp = () => window.studio.acp

const fileBaseName = (p: string): string => p.split('/').pop() || p

// Carries everything the assistant markdown needs to turn a file path it
// mentions into an openable editor tab: a resolver built from the project's
// files (see acp/file-refs.ts — only real files linkify, relative paths resolve
// against the session cwd), and the opener.
type FileRefCtx = {
  /** Resolve a raw path token to a project file, or null. */
  match: FileMatcher | null
  open: (absPath: string) => void
}
const FileRefContext = createContext<FileRefCtx | null>(null)

// How long a directory listing used to confirm unindexed files stays fresh.
const DIR_PROBE_TTL_MS = 5000

// hast node builder for a matched file path — a clickable inline <code>.
function fileRefNode(text: string, m: FileMatch): unknown {
  return {
    type: 'element',
    tagName: 'code',
    properties: { className: ['acp-fileref'], 'data-abs': m.abs, title: `Open ${m.rel}` },
    children: [{ type: 'text', value: text }]
  }
}

// rehype plugin: scan text (prose and inline code alike) for tokens that name a
// project file and turn them into clickable <code class="acp-fileref"> nodes.
// A fenced block whose whole content is one path is made clickable too; other
// fenced code (under <pre>) and link text (<a>) are left untouched.
function rehypeFileRefs(match: FileMatcher) {
  // Split a text value into text + file-ref nodes, or null if nothing matched.
  const splitText = (value: string): unknown[] | null => {
    const out: unknown[] = []
    let last = 0
    let changed = false
    for (const { index, text } of pathTokens(value)) {
      const hit = match(text)
      if (!hit) continue
      changed = true
      if (index > last) out.push({ type: 'text', value: value.slice(last, index) })
      out.push(fileRefNode(text, hit))
      last = index + text.length
    }
    if (!changed) return null
    if (last < value.length) out.push({ type: 'text', value: value.slice(last) })
    return out
  }
  const annotateCode = (node: any) => {
    const text = (node.children ?? []).map((c: any) => (c.type === 'text' ? c.value : '')).join('').trim()
    if (!text || text.includes('\n')) return
    const hit = match(text)
    if (!hit) return
    const props = (node.properties = node.properties || {})
    const cn = props.className
    props.className = Array.isArray(cn) ? [...cn, 'acp-fileref'] : ['acp-fileref']
    props['data-abs'] = hit.abs
    props.title = `Open ${hit.rel}`
  }
  const visit = (node: any) => {
    if (!node || !Array.isArray(node.children)) return
    const next: any[] = []
    for (const child of node.children) {
      if (child.type === 'text') {
        const parts = splitText(child.value)
        next.push(...(parts ?? [child]))
      } else if (child.type === 'element' && child.tagName === 'code') {
        annotateCode(child) // inline code (block code lives under <pre>, skipped below)
        next.push(child)
      } else if (child.type === 'element' && child.tagName === 'pre') {
        // A fenced block holding just a path: make its <code> clickable.
        const els = (child.children ?? []).filter((c: any) => c.type === 'element')
        if (els.length === 1 && els[0].tagName === 'code') annotateCode(els[0])
        next.push(child)
      } else if (child.type === 'element' && child.tagName === 'a') {
        next.push(child) // leave fenced code and existing links alone
      } else {
        visit(child)
        next.push(child)
      }
    }
    node.children = next
  }
  return (tree: unknown) => visit(tree)
}

// The markdown source a message was rendered from, so a fenced block can tell
// from its source position whether its closing fence has streamed in yet.
const MarkdownSourceContext = createContext('')

type HastPosition = { start?: { offset?: number }; end?: { offset?: number } }

// Fenced code block in assistant markdown, wrapped with a copy button. A
// ```mermaid block renders as a diagram instead; the copy button still yields
// its source. A ```html block renders as a live preview once it's complete.
function CodeBlock({ children, node }: React.ComponentPropsWithoutRef<'pre'> & { node?: { position?: HastPosition } }) {
  const ref = useRef<HTMLPreElement>(null)
  const source = useContext(MarkdownSourceContext)
  const html = htmlSource(children)
  if (html != null) {
    const start = node?.position?.start?.offset
    const end = node?.position?.end?.offset
    const complete = start == null || end == null ? true : isFenceClosed(source.slice(start, end))
    return <HtmlBlock code={html} complete={complete} />
  }
  const mermaid = mermaidSource(children)
  if (mermaid != null) {
    return (
      <div className="acp-code">
        <CopyButton getText={() => mermaid} />
        <Mermaid code={mermaid} />
      </div>
    )
  }
  return (
    <div className="acp-code">
      <CopyButton getText={() => ref.current?.textContent ?? ''} />
      <pre ref={ref}>{children}</pre>
    </div>
  )
}

// Flatten a code element's children to text (react-markdown passes a string or
// an array of strings for a <code>'s content).
function childrenText(children: React.ReactNode): string {
  if (typeof children === 'string') return children
  if (Array.isArray(children) && children.every((c) => typeof c === 'string')) return children.join('')
  return ''
}

// A <code> the rehype plugin tagged as a project file (class "acp-fileref", plus
// a data-abs hint) renders as a one-click "open in editor" affordance; all other
// code is verbatim. The absolute path comes from data-abs, or is re-resolved from
// the token text as a fallback if that attribute didn't survive rendering.
function CodeText({ className, children, node: _node, ...props }: React.ComponentPropsWithoutRef<'code'> & { node?: unknown }) {
  const ctx = useContext(FileRefContext)
  const rest = props as Record<string, unknown>
  const isRef = (className ?? '').split(/\s+/).includes('acp-fileref')
  const abs = isRef && ctx ? ((rest['data-abs'] as string | undefined) ?? ctx.match?.(childrenText(children))?.abs) : undefined
  if (!abs || !ctx) return <code className={className} {...props}>{children}</code>
  const { ['data-abs']: _abs, ...domProps } = rest
  return (
    <code
      className={className}
      role="link"
      tabIndex={0}
      {...domProps}
      onClick={(e) => { e.preventDefault(); e.stopPropagation(); ctx.open(abs) }}
      onKeyDown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); ctx.open(abs) } }}
    >
      {children}
    </code>
  )
}

const Markdown = memo(function Markdown({ children }: { children: string }) {
  const ctx = useContext(FileRefContext)
  // Rebuilt only when the matcher changes (ctx is stable while streaming).
  const rehypePlugins = useMemo(() => {
    const match = ctx?.match ?? null
    const plugins: [typeof rehypeFileRefs, typeof match][] = match ? [[rehypeFileRefs, match]] : []
    return plugins
  }, [ctx])
  return (
    <MarkdownSourceContext.Provider value={children}>
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        rehypePlugins={rehypePlugins}
        urlTransform={chatUrlTransform}
        components={MARKDOWN_COMPONENTS}
      >
        {children}
      </ReactMarkdown>
    </MarkdownSourceContext.Provider>
  )
})

// An image in assistant markdown: inline, opening the session's gallery.
function MarkdownImage({ src, alt, title }: React.ComponentPropsWithoutRef<'img'> & { node?: unknown }) {
  return <ChatImage src={typeof src === 'string' ? src : undefined} alt={alt} title={title} />
}

const MARKDOWN_COMPONENTS = { pre: CodeBlock, code: CodeText, img: MarkdownImage }

// react-markdown drops URLs with schemes it doesn't know as safe (data:, file:).
// An image src is exempt: ChatImage classifies it itself and only ever loads a
// data:image URI, an https URL or a project file. Everything else (links) keeps
// the default sanitizing.
function chatUrlTransform(url: string, key: string, node: { tagName?: string }): string | null | undefined {
  if (key === 'src' && node.tagName === 'img') return url
  return defaultUrlTransform(url)
}

function useOutsideClose(open: boolean, onClose: () => void) {
  const ref = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (!open) return
    const h = (e: MouseEvent) => { if (!ref.current?.contains(e.target as Node)) onClose() }
    document.addEventListener('mousedown', h)
    return () => document.removeEventListener('mousedown', h)
  }, [open, onClose])
  return ref
}

// Map an ACP tool kind to a lucide icon + human verb, VS-Code-chat style. The
// title itself carries the argument (path / command), so the icon + verb just
// classify the action at a glance.
const TOOL_KIND: Record<string, { Icon: LucideIcon; verb: string }> = {
  read: { Icon: FileText, verb: 'Read' },
  edit: { Icon: Pencil, verb: 'Edit' },
  delete: { Icon: Trash2, verb: 'Delete' },
  move: { Icon: FolderTree, verb: 'Move' },
  search: { Icon: Search, verb: 'Search' },
  execute: { Icon: Terminal, verb: 'Run' },
  fetch: { Icon: Globe, verb: 'Fetch' },
  think: { Icon: BrainCircuit, verb: 'Think' },
}

function toolMeta(kind?: string) {
  return (kind && TOOL_KIND[kind]) || { Icon: Wrench, verb: 'Tool' }
}

// File-operation tools carry a full path in their title; collapse paths to
// their basename (like the VS Code extension's "Edit AcpThread.tsx"), while
// leaving shell commands untouched so their paths stay meaningful. Matches a
// whole path token (including its leading segment) so a relative path like
// "src/App.tsx" collapses to "App.tsx" rather than "srcApp.tsx".
const FILE_KINDS = new Set(['read', 'edit', 'delete', 'move'])
function displayTitle(kind: string | undefined, title: string): string {
  if (!kind || !FILE_KINDS.has(kind)) return title
  return title.replace(/[^\s'"]*\/[^\s'"]+/g, (p) => p.split('/').pop() || p)
}

// Aggregate added/removed line counts across all diff blocks for the header badge.
function diffStat(content: AcpToolContent[]): { add: number; del: number } | null {
  let add = 0, del = 0, has = false
  for (const c of content) {
    if (c.type !== 'diff') continue
    has = true
    for (const r of diffLines(c.oldText ?? '', c.newText ?? '')) {
      if (r.type === 'add') add++
      else if (r.type === 'del') del++
    }
  }
  return has ? { add, del } : null
}

function ToolStatus({ status }: { status: string }) {
  if (status === 'completed') return <Check className="acp-tool-status ok" size={13} />
  if (status === 'failed' || status === 'cancelled') return <X className="acp-tool-status err" size={13} />
  return <Loader2 className="acp-tool-status run" size={13} />
}

function ToolCard({ item }: { item: Extract<ThreadItem, { kind: 'tool' }> }) {
  const [open, setOpen] = useState(false)
  const hasContent = item.content.some((c) => c.type === 'diff' || textOf(c.content))
  const running = isToolRunning(item.status)
  const { Icon } = toolMeta(item.toolKind)
  const title = useMemo(() => displayTitle(item.toolKind, item.title), [item.toolKind, item.title])
  const stat = useMemo(() => diffStat(item.content), [item.content])
  // Images a tool returned (screenshots and the like) stay visible even while
  // the card is collapsed — they're usually the point of the call.
  const images = useMemo(() => toolImageUrls(item.content), [item.content])
  return (
    <div className={`acp-tool${running ? ' running' : ''}${item.status === 'failed' ? ' failed' : ''}`}>
      <button className="acp-tool-head" disabled={!hasContent} onClick={() => setOpen((o) => !o)}>
        <Icon className="acp-tool-icon" size={13} />
        <span className="acp-tool-title" title={item.title}>{title}</span>
        {stat && (
          <span className="acp-tool-stat">
            {stat.add > 0 && <span className="add">+{stat.add}</span>}
            {stat.del > 0 && <span className="del">−{stat.del}</span>}
          </span>
        )}
        <ToolStatus status={item.status} />
        {hasContent && (
          <ChevronRight className="acp-tool-chev" size={13}
            style={{ transform: open ? 'rotate(90deg)' : undefined, transition: 'transform .1s' }} />
        )}
      </button>
      {images.length > 0 && (
        <div className="acp-tool-images">
          {images.map((src, i) => <ChatImage key={i} src={src} alt={`${title} — image ${i + 1}`} className="acp-img acp-tool-image" />)}
        </div>
      )}
      {open && hasContent && (
        <div className="acp-tool-body">
          {item.content.map((c: AcpToolContent, i) => {
            if (c.type === 'diff') {
              return (
                <div key={i} className="acp-tool-diff">
                  {c.path && <div className="acp-tool-diff-path">{c.path}</div>}
                  <DiffView oldText={c.oldText ?? ''} newText={c.newText ?? ''} />
                </div>
              )
            }
            const t = textOf(c.content)
            return t ? <ToolOutput key={i} text={t} /> : null
          })}
        </div>
      )}
    </div>
  )
}

// Tool output arrives as markdown-ish text: often a single fenced code block,
// and frequently laced with <system-reminder> control text. Unwrap the fence so
// we don't show literal ``` markers, and dim the reminders so real output leads.
function ToolOutput({ text }: { text: string }) {
  const fence = text.trim().match(/^```([\w+-]*)\n([\s\S]*?)\n?```$/)
  const lang = fence?.[1] || undefined
  const body = fence ? fence[2] : text
  const parts = body.split(/(<system-reminder>[\s\S]*?<\/system-reminder>)/g)
  return (
    <div className="acp-tool-out">
      {lang && <div className="acp-tool-out-head">{lang}</div>}
      <CopyButton getText={() => body} />
      <pre>
        {parts.map((p, i) =>
          p.startsWith('<system-reminder>')
            ? <span key={i} className="acp-tool-reminder">{p}</span>
            : <span key={i}>{p}</span>
        )}
      </pre>
    </div>
  )
}

// Lightweight line-level diff: rows present only in the old text are removals,
// rows only in the new text are additions, matched lines are context.
function DiffView({ oldText, newText }: { oldText: string; newText: string }) {
  const rows = useMemo(() => diffLines(oldText, newText), [oldText, newText])
  return (
    <pre className="acp-diff">
      {rows.map((r, i) => (
        <div key={i} className={`acp-diff-row ${r.type}`}>
          <span className="acp-diff-gutter">{r.type === 'add' ? '+' : r.type === 'del' ? '-' : ' '}</span>
          <span>{r.text}</span>
        </div>
      ))}
    </pre>
  )
}

type DiffRow = { type: 'add' | 'del' | 'ctx'; text: string }
function diffLines(oldText: string, newText: string): DiffRow[] {
  if (!oldText) return newText.split('\n').map((text) => ({ type: 'add', text }))
  if (!newText) return oldText.split('\n').map((text) => ({ type: 'del', text }))
  // Longest-common-subsequence over lines, then walk the table into rows.
  const a = oldText.split('\n'), b = newText.split('\n')
  const dp: number[][] = Array.from({ length: a.length + 1 }, () => new Array(b.length + 1).fill(0))
  for (let i = a.length - 1; i >= 0; i--)
    for (let j = b.length - 1; j >= 0; j--)
      dp[i][j] = a[i] === b[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1])
  const rows: DiffRow[] = []
  let i = 0, j = 0
  while (i < a.length && j < b.length) {
    if (a[i] === b[j]) { rows.push({ type: 'ctx', text: a[i] }); i++; j++ }
    else if (dp[i + 1][j] >= dp[i][j + 1]) { rows.push({ type: 'del', text: a[i] }); i++ }
    else { rows.push({ type: 'add', text: b[j] }); j++ }
  }
  while (i < a.length) rows.push({ type: 'del', text: a[i++] })
  while (j < b.length) rows.push({ type: 'add', text: b[j++] })
  return rows
}

// Reasoning stream, rendered as a collapsible "Thinking" block. The brain
// pulses while this (the latest) thought is still streaming; once it settles we
// show how long it ran. Neither the API, the Agent SDK, nor ACP emits a thinking
// duration, so we derive it from event arrival times (store-stamped `rxAt`) —
// first to last chunk. A thought loaded from history has no rxAt, so no duration.
// A "brain" glyph (VS Code codicon path) used for the Thinking block header —
// reads more clearly as reasoning than the generic sparkle.
function ThinkingIcon({ size = 14, className }: { size?: number; className?: string }) {
  return (
    <svg width={size} height={size} viewBox="0 0 16 16" fill="currentColor" className={className} aria-hidden>
      <path d="M3 15C3 15.552 2.552 16 2 16C1.448 16 1 15.552 1 15C1 14.448 1.448 14 2 14C2.552 14 3 14.448 3 15ZM7 13.5C7 14.327 6.327 15 5.5 15C4.673 15 4 14.327 4 13.5C4 12.673 4.673 12 5.5 12C6.327 12 7 12.673 7 13.5ZM6 13.5C6 13.224 5.776 13 5.5 13C5.224 13 5 13.224 5 13.5C5 13.776 5.224 14 5.5 14C5.776 14 6 13.776 6 13.5ZM16 6.24998C16 8.04198 14.43 9.49998 12.5 9.49998C12.468 9.49998 12.437 9.49998 12.405 9.49998C12.037 10.937 10.634 12.001 9 12.001C7.5 12.001 6.179 11.098 5.696 9.82098C5.314 9.93898 4.909 10.001 4.5 10.001C2.57 10.001 1 8.65498 1 7.00098C1 5.46298 2.357 4.19098 4.1 4.02098C4.035 3.76998 4 3.51098 4 3.25098C4 1.45898 5.57 0.000976562 7.5 0.000976562C8.517 0.000976562 9.479 0.411977 10.14 1.11598C10.418 1.03998 10.706 1.00098 11 1.00098C12.487 1.00098 13.723 1.98498 13.959 3.29598C15.192 3.82098 16 4.97198 16 6.24998ZM15 6.24998C15 5.30398 14.334 4.45198 13.344 4.13198C13.145 4.06898 13.007 3.88798 12.998 3.67898C12.955 2.73798 12.077 1.99998 11 1.99998C10.71 1.99998 10.429 2.05398 10.163 2.16098C9.952 2.24498 9.712 2.17898 9.576 1.99698C9.109 1.37298 8.333 0.999977 7.5 0.999977C6.121 0.999977 5 2.00998 5 3.24998C5 3.60798 5.092 3.95098 5.271 4.26898C5.363 4.43098 5.358 4.62998 5.257 4.78698C5.156 4.94398 4.976 5.02698 4.792 5.01498C4.696 5.00598 4.599 5.00098 4.499 5.00098C3.12 5.00098 1.999 5.89798 1.999 7.00098C1.999 8.10398 3.12 9.00098 4.499 9.00098C4.962 9.00098 5.415 8.89698 5.81 8.70198C5.879 8.66798 5.956 8.64998 6.032 8.64998C6.111 8.64998 6.189 8.66898 6.261 8.70598C6.403 8.77898 6.5 8.91498 6.526 9.07198C6.7 10.172 7.763 11.001 9 11.001C10.301 11.001 11.396 10.087 11.492 8.91998C11.503 8.78098 11.571 8.65398 11.68 8.56798C11.789 8.48098 11.933 8.44498 12.065 8.46598C12.207 8.48698 12.351 8.49998 12.5 8.49998C13.879 8.49998 15 7.48998 15 6.24998Z" />
    </svg>
  )
}

function ThoughtBlock({ item, live }: { item: Extract<ThreadItem, { kind: 'thought' }>; live: boolean }) {
  const [open, setOpen] = useState(true)
  const hasText = item.text.trim().length > 0
  const secs = item.startedAt != null && item.endedAt != null
    ? Math.max(1, Math.round((item.endedAt - item.startedAt) / 1000))
    : null
  const label = live ? 'Thinking…' : secs != null ? `Thought for ${secs}s` : 'Thinking'
  return (
    <div className={`acp-thought${live ? ' live' : ''}`}>
      <button className="acp-thought-head" disabled={!hasText} onClick={() => setOpen((o) => !o)}>
        <ThinkingIcon className="acp-thought-icon" />
        <span className="acp-thought-label">{label}</span>
        {hasText && (
          <ChevronRight className="acp-thought-chev" size={12}
            style={{ transform: open ? 'rotate(90deg)' : undefined, transition: 'transform .1s' }} />
        )}
      </button>
      {open && hasText && <div className="acp-thought-body">{item.text}</div>}
    </div>
  )
}

function Dropdown({ label, icon, children, align = 'left', menuClassName = '' }: { label: React.ReactNode; icon?: React.ReactNode; children: (close: () => void) => React.ReactNode; align?: 'left' | 'right'; menuClassName?: string }) {
  const [open, setOpen] = useState(false)
  const ref = useOutsideClose(open, () => setOpen(false))
  return (
    <div ref={ref} style={{ position: 'relative' }}>
      <button className="acp-btn" onClick={() => setOpen((o) => !o)}>
        {icon}<span>{label}</span><ChevronDown size={11} style={{ transform: open ? 'rotate(180deg)' : undefined, transition: 'transform .1s' }} />
      </button>
      {open && <div className={`acp-menu ${align === 'right' ? 'right' : ''} ${menuClassName}`}>{children(() => setOpen(false))}</div>}
    </div>
  )
}

// Secondary text for an AskUserQuestion option, from the adapter's _meta (which
// carries the structured description that EnumOption itself has no slot for).
function optionDescription(o: AcpEnumOption): string | undefined {
  const meta = o._meta?.[ASK_OPTION_META_KEY] as { description?: string } | undefined
  if (meta?.description) return meta.description
  // Fallback: the flattened "label — description" title, minus the label.
  if (o.title && o.title.startsWith(`${o.const} — `)) return o.title.slice(o.const.length + 3)
  return undefined
}

// Renders an ACP form elicitation (AskUserQuestion / MCP elicitation) with its
// own local answer state. Each `question_<n>` property becomes a radio group
// (single-select `oneOf`) or checkbox group (multi-select array `anyOf`); other
// string properties — including the per-question "Other" box — become text
// inputs. Submit returns an `accept` with the collected content; Skip declines
// (the model is told the user skipped, without aborting the turn).
function ElicitationForm({ request, onSubmit, onSkip }: {
  request: AcpElicitationRequest
  onSubmit: (content: Record<string, AcpElicitationValue>) => void
  onSkip: () => void
}) {
  const props = request.requestedSchema?.properties ?? {}
  const keys = Object.keys(props)
  const [values, setValues] = useState<Record<string, AcpElicitationValue>>({})
  const set = (k: string, v: AcpElicitationValue) => setValues((p) => ({ ...p, [k]: v }))
  // Toggle a multi-select label deriving from the latest state (not a
  // render-captured array), so rapid toggles can't clobber each other.
  const toggle = (k: string, label: string) => setValues((p) => {
    const arr = Array.isArray(p[k]) ? (p[k] as string[]) : []
    return { ...p, [k]: arr.includes(label) ? arr.filter((x) => x !== label) : [...arr, label] }
  })
  return (
    <div className="acp-elicit-form">
      {keys.map((k) => {
        const f = props[k]
        const single = Array.isArray(f.oneOf)
        const multi = f.type === 'array' && Array.isArray(f.items?.anyOf)
        const opts: AcpEnumOption[] = single ? f.oneOf! : multi ? f.items!.anyOf! : []
        const picked = Array.isArray(values[k]) ? (values[k] as string[]) : []
        return (
          <div key={k} className="acp-elicit-field">
            {f.title && <div className="acp-elicit-field-title">{f.title}</div>}
            {f.description && <div className="acp-elicit-field-desc">{f.description}</div>}
            {single && opts.map((o) => (
              <label key={o.const} className="acp-elicit-opt">
                <input type="radio" name={k} checked={values[k] === o.const} onChange={() => set(k, o.const)} />
                <span>{o.const}{optionDescription(o) && <span className="acp-elicit-opt-desc"> — {optionDescription(o)}</span>}</span>
              </label>
            ))}
            {multi && opts.map((o) => {
              const checked = picked.includes(o.const)
              return (
                <label key={o.const} className="acp-elicit-opt">
                  <input
                    type="checkbox"
                    checked={checked}
                    onChange={() => toggle(k, o.const)}
                  />
                  <span>{o.const}{optionDescription(o) && <span className="acp-elicit-opt-desc"> — {optionDescription(o)}</span>}</span>
                </label>
              )
            })}
            {!single && !multi && (
              <input
                className="acp-elicit-text"
                type="text"
                value={(values[k] as string) ?? ''}
                placeholder={f.title || f.description || ''}
                onChange={(e) => set(k, e.target.value)}
              />
            )}
          </div>
        )
      })}
      <div className="acp-perm-actions">
        <button className="acp-btn" style={{ border: '1px solid var(--vscode-sideBar-border)' }} onClick={() => onSubmit(values)}>Submit</button>
        <button className="acp-btn" onClick={onSkip}>Skip</button>
      </div>
    </div>
  )
}

const MessageList = memo(function MessageList({
  sid, items, working, bookmarked, onAnswerPermission, onAnswerElicitation, onOpenPlan,
}: {
  sid: string
  items: ThreadItem[]
  working: boolean
  /** Ids of bookmarked items, marked in the gutter. */
  bookmarked: Set<string>
  onAnswerPermission: (requestId: string, optionId: string | null) => void
  onAnswerElicitation: (requestId: string, response: AcpElicitationResponse) => void
  onOpenPlan: (requestId: string, text: string) => void
}) {
  if (items.length === 0) {
    return (
      <div className="acp-empty">
        <div className="acp-empty-title">Ask Claude anything in this repo</div>
        <div className="acp-empty-sub">Edits, commands, and explanations. Tool calls and permission requests appear inline.</div>
      </div>
    )
  }
  // The final thought only "pulses" while Claude is still working on it.
  let lastThoughtId: string | undefined
  for (const it of items) if (it.kind === 'thought') lastThoughtId = it.id
  // While a thought is actively streaming, "Thinking…" already signals activity
  // — don't also show the standalone "Working…" row (they read as duplicated).
  const last = items[items.length - 1]
  const thinking = working && last?.kind === 'thought' && last.id === lastThoughtId
  return (
    <div className="acp-messages">
      {items.map((item) => {
        let content: React.ReactNode
        // A prompt the app sent (task updates, other notes) gets its own look.
        const app = item.kind === 'user' ? parseAppMessage(item.text, item.meta) : null
        switch (item.kind) {
          case 'user':
            if (app) { content = <AppMessageCard msg={app} chatSid={sid} Markdown={Markdown} />; break }
            content = (
              <div className="acp-user">
                {item.images?.length ? (
                  <div className="acp-user-images">
                    {item.images.map((img, i) => (
                      <ChatImage
                        key={i}
                        className="acp-user-image"
                        src={`data:${img.mimeType};base64,${img.data}`}
                        alt="Pasted image"
                      />
                    ))}
                  </div>
                ) : null}
                {item.text && <div className="acp-user-text">{item.text}</div>}
              </div>
            ); break
          case 'assistant':
            content = <div className="acp-assistant"><Markdown>{item.text}</Markdown></div>; break
          case 'thought':
            content = <ThoughtBlock item={item} live={working && item.id === lastThoughtId} />; break
          case 'tool':
            content = <ToolCard item={item} />; break
          case 'plan':
            content = (
              <div className="acp-plan">
                <div className="acp-plan-title"><ListTodo size={14} /> Plan</div>
                <ul>
                  {item.entries.map((en, i) => (
                    <li key={i}>
                      <span>{en.status === 'completed' ? '✓' : '○'}</span>
                      <span className={en.status === 'completed' ? 'acp-plan-done' : ''}>{en.content}</span>
                    </li>
                  ))}
                </ul>
              </div>
            ); break
          case 'permission': {
            // Plan markdown surfaced in an ExitPlanMode ("Ready to code?")
            // permission, joined across content blocks so it can also open as a
            // full-width tab (the inline box stays cramped for long plans).
            const planText = (item.request.toolCall?.content ?? [])
              .map((c: AcpToolContent) => textOf(c.content))
              .filter(Boolean)
              .join('\n\n')
            content = (
              <div className="acp-permission">
                <div className="acp-permission-title">
                  <ShieldQuestion size={15} /> Permission required
                  {planText && (
                    <button
                      className="acp-permission-open"
                      title="Open plan in a tab"
                      onClick={() => onOpenPlan(item.requestId, planText)}
                    >
                      <SquareArrowOutUpRight size={13} /> Open in tab
                    </button>
                  )}
                </div>
                {item.request.toolCall?.title && <div style={{ fontSize: 12, marginBottom: 8, opacity: 0.75 }}>{item.request.toolCall.title}</div>}
                {item.request.toolCall?.content?.map((c: AcpToolContent, i) => {
                  const t = textOf(c.content)
                  return t ? <div key={i} className="acp-permission-plan"><Markdown>{t}</Markdown></div> : null
                })}
                {item.resolved ? (
                  <div style={{ fontSize: 12, opacity: 0.7 }}>
                    {item.resolved === '__cancelled__' ? 'Cancelled' : `Answered: ${item.request.options.find((o) => o.optionId === item.resolved)?.name ?? item.resolved}`}
                  </div>
                ) : (
                  <div className="acp-perm-actions">
                    {item.request.options.map((opt) => (
                      <button key={opt.optionId} className="acp-btn" style={{ border: '1px solid var(--vscode-sideBar-border)' }} onClick={() => onAnswerPermission(item.requestId, opt.optionId)}>{opt.name}</button>
                    ))}
                    {!item.request.options.some((o) => o.kind === 'reject_once' || o.kind === 'reject_always') && (
                      <button className="acp-btn" onClick={() => onAnswerPermission(item.requestId, null)}>Reject</button>
                    )}
                  </div>
                )}
              </div>
            ); break
          }
          case 'elicitation':
            content = (
              <div className="acp-permission">
                <div className="acp-permission-title"><CircleHelp size={15} /> Question</div>
                {item.request.message && <div className="acp-elicit-message">{item.request.message}</div>}
                {item.resolved ? (
                  <div style={{ fontSize: 12, opacity: 0.7 }}>
                    {item.resolved.action === 'accept' ? 'Answered' : item.resolved.action === 'decline' ? 'Skipped' : 'Cancelled'}
                  </div>
                ) : (
                  <ElicitationForm
                    request={item.request}
                    onSubmit={(content) => onAnswerElicitation(item.requestId, { action: 'accept', content })}
                    onSkip={() => onAnswerElicitation(item.requestId, { action: 'decline' })}
                  />
                )}
              </div>
            ); break
          case 'notice':
            content = <div className="acp-notice">{item.notice === 'effort' ? <Gauge size={12} /> : <Cpu size={12} />}<span>{item.text}</span></div>; break
          case 'interrupted':
            content = <div className="acp-interrupted"><CircleSlash size={11} /><span>Interrupted by user</span></div>; break
          case 'error':
            content = <div className="acp-error"><AlertTriangle size={14} /><span>{item.message}</span></div>; break
        }
        const failed = item.kind === 'tool' && (item.status === 'failed' || item.status === 'cancelled')
        return (
          <div key={item.id} data-item-id={item.id} className={`acp-row acp-row-${item.kind}${failed ? ' failed' : ''}${app ? ' acp-row-app' : ''}`}>
            <span className="acp-row-dot" aria-hidden />
            {bookmarked.has(item.id) && <Bookmark className="acp-row-bookmark" size={12} aria-label="Bookmarked" />}
            {content}
          </div>
        )
      })}
      {working && !thinking && (
        <div className="acp-row acp-row-working">
          <span className="acp-row-dot" aria-hidden />
          <div className="acp-working"><span className="acp-working-icon codicon codicon-sparkle" aria-hidden /><span>Working…</span></div>
        </div>
      )}
    </div>
  )
})

/** A bookmark's label: the start of the message, or what the row is. */
function bookmarkLabel(item: ThreadItem): string {
  const clip = (t: string) => {
    const one = t.replace(/[#>*_`~]+/g, '').replace(/\s+/g, ' ').trim()
    return one.length > 70 ? `${one.slice(0, 69)}…` : one
  }
  switch (item.kind) {
    case 'user': return clip(item.text) || 'Your message'
    case 'assistant': return clip(item.text) || 'Claude'
    case 'thought': return 'Thinking'
    case 'tool': return clip(item.title) || 'Tool call'
    case 'plan': return 'Plan'
    case 'permission': return 'Permission request'
    case 'elicitation': return 'Question'
    case 'notice': return clip(item.text)
    case 'interrupted': return 'Interrupted'
    case 'error': return clip(item.message) || 'Error'
  }
}

/** Whether `root` lies at or under `wsRoot`, so the session's own workspace already reads it. */
function agentRootCovered(root: string, wsRoot: string): boolean {
  const r = root.replace(/\/+$/, '') || '/'
  const w = wsRoot.replace(/\/+$/, '') || '/'
  return r === w || w === '/' || r.startsWith(w + '/')
}

/** A pasted image staged in the composer, sent as an ACP image block on submit. */
type Attachment = { id: string; mimeType: string; data: string }

// Client-side slash commands, handled locally in runText rather than sent to the
// agent. Merged into the autosuggest so they're discoverable alongside the
// agent's own advertised commands.
const BUILTIN_COMMANDS: AcpCommand[] = [
  { name: 'new', description: 'Start a new conversation' },
  { name: 'clear', description: 'Start a new conversation' },
  { name: 'resume', description: 'Resume a past conversation in this folder' }
]

/** Most rows the /resume picker lists; typing narrows it down. */
const RESUME_MAX_ROWS = 100

export function AcpThread({ sid, workspace = null, visible = true }: { sid: string; workspace?: ProjectInfo | null; visible?: boolean }) {
  const thread = useAcpStore((s) => s.threads.get(sid))
  const setHistory = useAcpStore((s) => s.setHistory)
  const resolvePermissionLocal = useAcpStore((s) => s.resolvePermissionLocal)
  const resolveElicitationLocal = useAcpStore((s) => s.resolveElicitationLocal)
  const setModeLocal = useAcpStore((s) => s.setModeLocal)
  const setModelLocal = useAcpStore((s) => s.setModelLocal)
  const setEffortLocal = useAcpStore((s) => s.setEffortLocal)
  // Transport health for this session's host only — other hosts may be fine.
  const host = useSessionsStore((s) => s.sessions.find((x) => x.id === sid)?.host ?? null)
  const engineStatus = useSessionsStore((s) => s.engineStatus[host ? `ssh:${host}` : 'local']) ?? 'connected'
  // Manual "follow up later" flag, set from the title bar or a card's menu.
  const unread = useViewPrefsStore((s) => !!s.unreadSessions[sid])
  const toggleUnread = useViewPrefsStore((s) => s.toggleUnread)
  // Workspace of this session's chat tab — used to anchor in-app browser tabs
  // opened from the links popover.
  const wsId = useTabsStore((s) => s.tabs.find((t) => t.kind === 'chat' && t.sid === sid)?.wsId ?? null)
  // The session's working directory — file paths the assistant mentions relative
  // to it are resolved against this to open them in the editor.
  const cwd = useSessionsStore((s) => s.sessions.find((x) => x.id === sid)?.cwd ?? null)
  // Draft lives in a per-session store, not local state: the composer remounts on
  // every session switch (its tab key changes), so keeping it here would drop
  // whatever was typed. Reading from the store restores it when switching back.
  const draft = useDrafts((s) => s.drafts[sid] ?? '')
  const setSessionDraft = useDrafts((s) => s.set)
  const setDraft = useCallback((text: string) => setSessionDraft(sid, text), [setSessionDraft, sid])
  const [attachments, setAttachments] = useState<Attachment[]>([])
  const [focused, setFocused] = useState(false)
  const [resuming, setResuming] = useState(false)
  const [cmdOpen, setCmdOpen] = useState(false)
  const [cmdHighlight, setCmdHighlight] = useState(0)
  // @-mention autosuggest over the skills this session can actually use.
  const [mentionOpen, setMentionOpen] = useState(false)
  const [mentionHighlight, setMentionHighlight] = useState(0)
  const [skills, setSkills] = useState<SkillRef[]>([])
  // /resume picker: the session's past conversations (null while loading),
  // filtered by what follows "/resume " in the draft.
  const [resumeOpen, setResumeOpen] = useState(false)
  const [resumeList, setResumeList] = useState<AcpConversation[] | null>(null)
  const [resumeHighlight, setResumeHighlight] = useState(0)
  const resumeListRef = useRef<HTMLUListElement>(null)
  // Floating Copy/Mention actions over text selected in the thread, positioned
  // relative to .acp-body: above the selection, or below it when there's no room.
  const [selPop, setSelPop] = useState<{ text: string; top: number; left: number; below: boolean } | null>(null)
  const bodyRef = useRef<HTMLDivElement>(null)
  const scrollRef = useRef<HTMLDivElement>(null)
  const taRef = useRef<HTMLTextAreaElement>(null)
  const stickRef = useRef(true)
  // Mirrors stickRef for rendering: the jump-to-bottom button shows when false.
  const [atBottom, setAtBottom] = useState(true)
  // Bookmarks: the spot offered after you stop scrolling up, and the list.
  const [offer, setOffer] = useState<{ itemId: string; offset: number } | null>(null)
  const offerTimer = useRef<number | undefined>(undefined)
  const [marksOpen, setMarksOpen] = useState(false)
  const marksRef = useRef<HTMLDivElement>(null)
  const attachSeq = useRef(0)
  // Prompt-history navigation (up/down arrows). navPos counts steps back from the
  // live draft: 0 = the draft the user is typing, 1 = the most recent sent prompt,
  // etc. draftStash preserves the in-progress draft so arrowing back down past the
  // newest entry restores it.
  const navPos = useRef(0)
  const draftStash = useRef('')
  const recentCommands = useCommandHistory((s) => s.recent)
  const recordCommand = useCommandHistory((s) => s.record)

  // Attach on mount: begin event forwarding (main side) and load the snapshot.
  useEffect(() => {
    let cancelled = false
    acp().attach(sid).then((snap) => { if (!cancelled && snap) setHistory(sid, snap) })
    return () => { cancelled = true; acp().detach(sid) }
  }, [sid, setHistory])

  const items = useMemo(() => buildThread(thread?.events ?? []), [thread?.events])
  const itemOrder = useMemo(() => new Map(items.map((it, i) => [it.id, i])), [items])
  const storedMarks = useSessionBookmarks(sid)
  // Only bookmarks that still point at the message they were made on.
  const bookmarks = useMemo(
    () =>
      storedMarks.filter((b) => {
        const i = itemOrder.get(b.itemId)
        if (i === undefined) return false
        const label = bookmarkLabel(items[i])
        return label === b.label || label.startsWith(b.label.replace(/…$/, ''))
      }),
    [storedMarks, itemOrder, items]
  )
  const bookmarkedIds = useMemo(() => new Set(bookmarks.map((b) => b.itemId)), [bookmarks])
  // Sent prompts this session, oldest first — the source for up/down history
  // navigation. Skips system-injected messages (angle-bracket prefixed) and
  // Agent Studio notices so only things the user actually typed can be recalled.
  const promptHistory = useMemo(() => {
    const out: string[] = []
    for (const it of items) {
      if (it.kind !== 'user') continue
      const t = it.text.trim()
      if (t && !t.startsWith('<') && !t.startsWith('[Agent Studio]')) out.push(t)
    }
    return out
  }, [items])
  const working = thread?.claudeStatus === 'working'
  const waiting = thread?.claudeStatus === 'waiting'
  const modeState = thread?.modeState ?? null
  const modelState = thread?.modelState ?? null
  const model = modelLabel(thread?.model)
  // Effort levels are only offered for models that support them; null hides the picker.
  const effortState = thread?.effortState ?? null
  // Context-window occupancy from the latest usage_update (see acp store).
  const usage = thread?.usage ?? null
  const contextPct =
    usage && usage.size > 0 ? Math.min(100, Math.round((usage.used / usage.size) * 100)) : null
  // Built-ins first, then the agent's advertised commands (deduped by name).
  const commands = useMemo(() => {
    const seen = new Set(BUILTIN_COMMANDS.map((c) => c.name))
    return [...BUILTIN_COMMANDS, ...(thread?.availableCommands ?? []).filter((c) => !seen.has(c.name))]
  }, [thread?.availableCommands])

  // Project file index (paths relative to the workspace root), loaded lazily so
  // the assistant's file mentions can be matched to real files and turned into
  // one-click "open in editor" links. Reloaded when the workspace changes.
  const wsRoot = workspace?.rootPath ?? null
  const [projectFiles, setProjectFiles] = useState<Set<string> | null>(null)
  useEffect(() => {
    if (!workspace) { setProjectFiles(null); return }
    let cancelled = false
    window.studio.listFiles(workspace.id).then((res) => {
      if (!cancelled) setProjectFiles(res.ok ? new Set(res.data) : null)
    }).catch(() => { if (!cancelled) setProjectFiles(null) })
    return () => { cancelled = true }
  }, [workspace?.id])

  // Open a project file the assistant mentioned in the editor, in this session's
  // group, as a transient preview tab (VS Code style — a single click reuses it).
  // `inWsId`: another workspace the file is read through (an image from an
  // agent's home or allowed folder, see agentRoots below).
  const openProjectFile = useCallback((absPath: string, inWsId?: string) => {
    const fileWsId = inWsId ?? workspace?.id
    if (!fileWsId) return
    useTabsStore.getState().open(
      {
        id: fileTabId(sid, fileWsId, absPath),
        kind: 'file',
        title: fileBaseName(absPath),
        path: absPath,
        name: fileBaseName(absPath),
        wsId: fileWsId,
        ownerSid: sid
      },
      { preview: true }
    )
  }, [workspace?.id, sid])

  // Files the index doesn't list — gitignored ones (an agent home ignores its
  // work/ and repos/ folders) or ones written after the index loaded — are
  // confirmed on demand: the matcher asks to probe a file-shaped path, and the
  // probe lists its directory through the workspace's provider (so it works on
  // SSH hosts too). Confirmed paths land in `onDisk`, which rebuilds the matcher
  // and re-renders the messages with the link. Listings are cached briefly per
  // directory; a miss can be re-probed once the listing goes stale.
  const probeWsId = workspace?.id ?? null
  const [onDisk, setOnDisk] = useState<ReadonlySet<string>>(() => new Set())
  const dirListings = useRef(new Map<string, { at: number; names: Promise<Set<string> | null> }>())
  const probing = useRef(new Set<string>())
  useEffect(() => {
    dirListings.current.clear()
    probing.current.clear()
    setOnDisk(new Set())
  }, [probeWsId])
  const probeFile = useCallback((abs: string) => {
    if (!probeWsId || probing.current.has(abs)) return
    probing.current.add(abs)
    const slash = abs.lastIndexOf('/')
    const dir = abs.slice(0, slash) || '/'
    const name = abs.slice(slash + 1)
    let listing = dirListings.current.get(dir)
    if (!listing || Date.now() - listing.at > DIR_PROBE_TTL_MS) {
      const names = window.studio.readDir(probeWsId, dir)
        .then((res) => (res.ok ? new Set(res.data.filter((e) => e.kind === 'file').map((e) => e.name)) : null))
        .catch(() => null)
      listing = { at: Date.now(), names }
      dirListings.current.set(dir, listing)
    }
    listing.names.then((names) => {
      if (names?.has(name)) setOnDisk((prev) => (prev.has(abs) ? prev : new Set(prev).add(abs)))
      else probing.current.delete(abs) // not there (yet): allow a later re-check
    })
  }, [probeWsId])

  const fileCtx = useMemo<FileRefCtx>(
    () => ({
      match: projectFiles && wsRoot
        ? makeMatcher({ files: projectFiles, root: wsRoot, cwd, exists: (abs) => onDisk.has(abs), probe: probeFile })
        : null,
      open: openProjectFile
    }),
    [projectFiles, wsRoot, cwd, onDisk, probeFile, openProjectFile]
  )

  // Slash-command autosuggest: active only while typing the command token — a
  // leading "/" with no space yet. Recently used commands rank first, the rest
  // alphabetically. Matched on the text after the slash.
  const cmdQuery = /^\/(\S*)$/.exec(draft)?.[1]?.toLowerCase() ?? null
  const cmdSuggestions = useMemo(() => {
    if (cmdQuery == null || commands.length === 0) return []
    const rank = (name: string) => {
      const i = recentCommands.indexOf(name)
      return i === -1 ? recentCommands.length + 1 : i
    }
    return commands
      .filter((c) => c.name.toLowerCase().includes(cmdQuery))
      .sort((a, b) => rank(a.name) - rank(b.name) || a.name.localeCompare(b.name))
      .slice(0, 8)
  }, [cmdQuery, commands, recentCommands])
  const showCmd = cmdOpen && cmdQuery != null && cmdSuggestions.length > 0

  // Skill @-mentions: a "@" starting a word, matched on what follows it. Only
  // skills the agent can actually load are offered — the project's own
  // .claude/skills plus the host's personal ones — so a mention always resolves.
  // (Library skills have to be injected first; that's the right panel's job.)
  const mentionQuery = /(?:^|\s)@([^\s@]*)$/.exec(draft)?.[1]?.toLowerCase() ?? null
  const mentioning = mentionQuery != null
  // Loaded lazily, on the first "@" of a typing run rather than per keystroke,
  // so an untouched composer never costs a host round-trip and a skill injected
  // a moment ago still shows up.
  useEffect(() => {
    if (!mentioning || !cwd) return
    let cancelled = false
    window.studio.skills
      .forProject({ host, cwd })
      .then((list) => { if (!cancelled) setSkills(list) })
      .catch(() => { if (!cancelled) setSkills([]) })
    return () => { cancelled = true }
  }, [mentioning, host, cwd])
  const mentionSuggestions = useMemo(() => {
    if (mentionQuery == null) return []
    return skills
      .filter((s) => s.name.toLowerCase().includes(mentionQuery) || s.description.toLowerCase().includes(mentionQuery))
      // The project's own skills before the host-wide personal ones.
      .sort((a, b) => (a.scope === b.scope ? a.name.localeCompare(b.name) : a.scope === 'project' ? -1 : 1))
      .slice(0, 8)
  }, [mentionQuery, skills])
  const showMention = mentionOpen && mentionQuery != null && mentionSuggestions.length > 0

  // /resume picker: open while the draft still reads "/resume …".
  const resumeQuery = resumeOpen ? parseResume(draft) : null
  const showResume = resumeQuery != null
  const resumeMatches = useMemo(
    () => (resumeQuery == null || !resumeList ? [] : filterConversations(resumeList, resumeQuery).slice(0, RESUME_MAX_ROWS)),
    [resumeQuery, resumeList]
  )
  const currentConversation = thread?.acpSessionId ?? null
  // Keep the highlighted row in view while arrowing through a long list.
  useEffect(() => {
    if (!showResume) return
    resumeListRef.current
      ?.querySelector<HTMLElement>(`[data-resume-index="${resumeHighlight}"]`)
      ?.scrollIntoView({ block: 'nearest' })
  }, [showResume, resumeHighlight])

  // The list comes from the session's own engine (local or SSH host) and Claude
  // config dir (an agent's account), via the transcripts in its folder.
  const openResume = (fillDraft: boolean) => {
    setResumeOpen(true)
    setResumeHighlight(0)
    setResumeList(null)
    setCmdOpen(false)
    if (fillDraft) {
      setDraft('/resume ')
      requestAnimationFrame(() => taRef.current?.focus())
    }
    acp().listConversations(sid)
      .then((list) => setResumeList(list))
      .catch(() => setResumeList([]))
  }
  const closeResume = () => { setResumeOpen(false); setResumeList(null) }
  // Continue a past conversation in this session, the way /new starts a fresh
  // one here: the thread is replaced by the resumed conversation's history.
  const resumeInto = (sessionId: string) => {
    closeResume()
    setDraft('')
    recordCommand('resume')
    navPos.current = 0
    if (sessionId === currentConversation) return
    stickRef.current = true
    acp().resumeConversation(sid, sessionId)
  }
  // Enter on "/resume [arg]": an id (or unique id prefix) resumes directly;
  // otherwise the highlighted row of the picker, opening it first if needed.
  const submitResume = (arg: string) => {
    if (arg && resumeList) {
      const named = resolveResumeId(resumeList, arg)
      if (named) return resumeInto(named.sessionId)
    }
    if (arg && isSessionId(arg)) return resumeInto(arg.trim())
    if (!showResume) return openResume(!arg)
    const pick = resumeMatches[Math.min(resumeHighlight, resumeMatches.length - 1)]
    if (pick) resumeInto(pick.sessionId)
  }

  /** The thread item at the top of the viewport, and how far into it. */
  const readingSpot = (): { itemId: string; offset: number } | null => {
    const el = scrollRef.current
    if (!el) return null
    const top = el.getBoundingClientRect().top
    for (const row of el.querySelectorAll<HTMLElement>('[data-item-id]')) {
      const r = row.getBoundingClientRect()
      if (r.bottom > top + 24) return { itemId: row.dataset.itemId!, offset: Math.max(0, Math.round(top - r.top)) }
    }
    return null
  }
  // Auto-scroll while parked at the bottom. Scrolled up, pausing to read
  // offers to bookmark the spot.
  const onScroll = () => {
    setSelPop(null)
    const el = scrollRef.current
    if (!el) return
    stickRef.current = el.scrollHeight - el.scrollTop - el.clientHeight < 80
    setAtBottom(stickRef.current)
    window.clearTimeout(offerTimer.current)
    setOffer(null)
    if (!stickRef.current) offerTimer.current = window.setTimeout(() => setOffer(readingSpot()), 900)
  }
  useEffect(() => () => window.clearTimeout(offerTimer.current), [])
  const addBookmark = (spot: { itemId: string; offset: number }) => {
    const i = itemOrder.get(spot.itemId)
    if (i === undefined) return
    useBookmarksStore.getState().add(sid, { ...spot, label: bookmarkLabel(items[i]), createdAt: Date.now() }, itemOrder)
  }
  const removeBookmark = (itemId: string) => useBookmarksStore.getState().remove(sid, itemId)
  const jumpTo = (b: ThreadBookmark) => {
    const el = scrollRef.current
    const row = el?.querySelector<HTMLElement>(`[data-item-id="${CSS.escape(b.itemId)}"]`)
    if (!el || !row) return
    setMarksOpen(false)
    stickRef.current = false
    el.scrollTo({ top: el.scrollTop + row.getBoundingClientRect().top - el.getBoundingClientRect().top + b.offset, behavior: 'smooth' })
  }
  /** Jump to the nearest bookmark above the reading position, so repeated
   *  clicks step back through them; past the first, wrap to the last. */
  const jumpToPrevious = () => {
    const spot = readingSpot()
    const at = spot ? (itemOrder.get(spot.itemId) ?? Infinity) : Infinity
    const above = bookmarks.filter((b) => {
      const i = itemOrder.get(b.itemId)!
      return i < at || (i === at && b.offset < spot!.offset - 4)
    })
    const target = above[above.length - 1] ?? bookmarks[bookmarks.length - 1]
    if (target) jumpTo(target)
  }
  // Close the bookmark list on an outside click or Escape.
  useEffect(() => {
    if (!marksOpen) return
    const onDown = (e: MouseEvent) => {
      if (!marksRef.current?.contains(e.target as Node)) setMarksOpen(false)
    }
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setMarksOpen(false)
    }
    document.addEventListener('mousedown', onDown)
    document.addEventListener('keydown', onKey)
    return () => {
      document.removeEventListener('mousedown', onDown)
      document.removeEventListener('keydown', onKey)
    }
  }, [marksOpen])
  useEffect(() => {
    if (!bookmarks.length) setMarksOpen(false)
  }, [bookmarks.length])
  const scrollToBottom = () => {
    const el = scrollRef.current
    if (!el) return
    stickRef.current = true
    setAtBottom(true)
    el.scrollTop = el.scrollHeight
  }
  useLayoutEffect(() => {
    const el = scrollRef.current
    if (el && stickRef.current) el.scrollTop = el.scrollHeight
  }, [items.length, working])

  useEffect(() => { if (visible) taRef.current?.focus() }, [visible])

  // Resume loading overlay: cover the thread while a resumed/reconnected
  // conversation's history streams in, so the user never watches it grow.
  useEffect(() => {
    if (thread?.historyLoading) setResuming(true)
  }, [thread?.historyLoading, thread?.historyEpoch])
  useEffect(() => {
    if (!resuming) return
    // Lift the overlay once the thread has been quiet for a short beat; a hard
    // cap guards against an empty/failed resume that never streams anything.
    const settle = setTimeout(() => setResuming(false), 500)
    const cap = setTimeout(() => setResuming(false), 12000)
    return () => { clearTimeout(settle); clearTimeout(cap) }
  }, [resuming, items.length])

  const autoGrow = (el: HTMLTextAreaElement | null) => {
    if (!el) return
    el.style.height = 'auto'
    el.style.height = `${Math.min(el.scrollHeight, 200)}px`
  }

  // A collapsed caret sitting on the first/last visual line — the boundary at
  // which an arrow key steps into prompt history instead of moving within the
  // textarea, so multi-line drafts stay navigable.
  const caretOnFirstLine = (el: HTMLTextAreaElement) =>
    el.selectionStart === el.selectionEnd && !el.value.slice(0, el.selectionStart).includes('\n')
  const caretOnLastLine = (el: HTMLTextAreaElement) =>
    el.selectionStart === el.selectionEnd && !el.value.slice(el.selectionEnd).includes('\n')

  // Step through sent prompts: dir 1 = older, dir -1 = newer. Returns true when
  // the key was consumed (so the caller preventDefaults); false lets the arrow
  // fall through to normal caret movement. On the way up, the live draft is
  // stashed and restored when you arrow back down past the newest entry.
  const recallHistory = (dir: 1 | -1): boolean => {
    const hist = promptHistory
    if (hist.length === 0) return false
    let pos = navPos.current
    if (dir === 1) {
      if (pos >= hist.length) return true // already at the oldest — swallow the key
      if (pos === 0) draftStash.current = draft
      pos += 1
    } else {
      if (pos === 0) return false // already live — let the caret move down
      pos -= 1
    }
    navPos.current = pos
    const text = pos === 0 ? draftStash.current : hist[hist.length - pos]
    setDraft(text)
    requestAnimationFrame(() => {
      const el = taRef.current
      if (!el) return
      autoGrow(el)
      el.setSelectionRange(el.value.length, el.value.length)
    })
    return true
  }

  // Pasted images become inline attachments (base64 ACP image blocks), sent
  // alongside the text on the next prompt. Non-image clipboard content pastes
  // as usual (the default text paste is left untouched).
  const onPaste = (e: React.ClipboardEvent<HTMLTextAreaElement>) => {
    const images = Array.from(e.clipboardData.items).filter((it) => it.type.startsWith('image/'))
    if (!images.length) return
    e.preventDefault()
    for (const it of images) {
      const file = it.getAsFile()
      if (!file) continue
      const reader = new FileReader()
      reader.onload = () => {
        const res = String(reader.result)
        const data = res.slice(res.indexOf(',') + 1) // strip the "data:...;base64," prefix
        if (data) {
          setAttachments((prev) => [
            ...prev,
            { id: `att${attachSeq.current++}`, mimeType: file.type || 'image/png', data }
          ])
        }
      }
      reader.readAsDataURL(file)
    }
  }

  const runText = (raw: string) => {
    const text = raw.trim()
    if (!text && attachments.length === 0) return
    // Slash shortcuts only apply to a bare text command (no attachments).
    if (!attachments.length && (text === '/new' || text === '/clear')) {
      acp().newConversation(sid); setDraft(''); setCmdOpen(false); return
    }
    const resumeArg = attachments.length ? null : parseResume(text)
    if (resumeArg != null) { submitResume(resumeArg); return }
    // Remember the command so it ranks first in the autosuggest next time.
    if (text.startsWith('/')) recordCommand(text.slice(1).split(/\s+/)[0])
    const blocks = [
      ...attachments.map((a) => ({ type: 'image', mimeType: a.mimeType, data: a.data })),
      ...(text ? [{ type: 'text', text }] : [])
    ]
    acp().prompt(sid, blocks)
    // Sending a prompt means you've followed up — drop any "unread" flag.
    if (unread) toggleUnread(sid)
    setDraft('')
    setAttachments([])
    setCmdOpen(false)
    navPos.current = 0
    draftStash.current = ''
    stickRef.current = true
    requestAnimationFrame(() => { if (taRef.current) taRef.current.style.height = 'auto' })
  }
  const send = () => runText(draft)

  // Choose a command from the autosuggest: commands taking input get filled in
  // for the user to complete; argument-less commands run immediately.
  const applyCommand = (c: AcpCommand) => {
    setCmdOpen(false)
    if (c.input) {
      setDraft(`/${c.name} `)
      requestAnimationFrame(() => taRef.current?.focus())
    } else {
      runText(`/${c.name}`)
    }
  }

  // Insert a skill mention over the "@…" token being typed, leaving the caret
  // after it so the sentence can carry on.
  const applyMention = (skill: SkillRef) => {
    setMentionOpen(false)
    const text = draft.replace(/@[^\s@]*$/, `@${skill.name} `)
    setDraft(text)
    requestAnimationFrame(() => {
      const el = taRef.current
      if (!el) return
      el.focus()
      el.setSelectionRange(text.length, text.length)
      autoGrow(el)
    })
  }

  // Tab completes the command text without submitting, so the user can add
  // arguments and send it themselves. A trailing space is left for typing.
  const completeCommand = (c: AcpCommand) => {
    setCmdOpen(false)
    setDraft(`/${c.name} `)
    requestAnimationFrame(() => taRef.current?.focus())
  }

  // Show the selection popover once a mouse/keyboard selection inside the thread
  // settles. Deferred a tick so a click that collapses the selection is seen.
  const updateSelPop = () => {
    setTimeout(() => {
      const sel = window.getSelection()
      const scroll = scrollRef.current
      const body = bodyRef.current
      const text = sel?.toString().trim() ?? ''
      if (!sel || sel.isCollapsed || !text || !scroll || !body ||
          !scroll.contains(sel.anchorNode) || !scroll.contains(sel.focusNode)) {
        setSelPop(null)
        return
      }
      const r = sel.getRangeAt(0).getBoundingClientRect()
      const b = body.getBoundingClientRect()
      const below = r.top - b.top < 40
      setSelPop({
        text,
        below,
        top: below ? Math.min(r.bottom - b.top, b.height - 40) : r.top - b.top,
        left: Math.min(Math.max(r.left + r.width / 2 - b.left, 60), b.width - 60)
      })
    }, 0)
  }
  // Drop the popover when the selection goes away (click elsewhere, Escape, …).
  useEffect(() => {
    if (!selPop) return
    const onChange = () => { if (window.getSelection()?.isCollapsed) setSelPop(null) }
    const onKey = (e: KeyboardEvent) => { if (e.key === 'Escape') setSelPop(null) }
    document.addEventListener('selectionchange', onChange)
    document.addEventListener('keydown', onKey)
    return () => {
      document.removeEventListener('selectionchange', onChange)
      document.removeEventListener('keydown', onKey)
    }
  }, [selPop])

  // Copy the live selection the way Cmd+C does, so rich text (headings, lists,
  // code) keeps its formatting; fall back to plain text if that's refused.
  const copySelection = () => {
    if (selPop && !document.execCommand('copy')) navigator.clipboard?.writeText(selPop.text).catch(() => {})
    window.getSelection()?.removeAllRanges()
    setSelPop(null)
  }
  // Quote the selection into the composer as a markdown blockquote, caret after
  // it, so the user can follow up on that specific part of the conversation.
  const mentionSelection = () => {
    if (!selPop) return
    const quote = selPop.text.split('\n').map((l) => `> ${l}`).join('\n')
    const sep = !draft ? '' : draft.endsWith('\n\n') ? '' : draft.endsWith('\n') ? '\n' : '\n\n'
    const text = `${draft}${sep}${quote}\n\n`
    setDraft(text)
    window.getSelection()?.removeAllRanges()
    setSelPop(null)
    requestAnimationFrame(() => {
      const el = taRef.current
      if (!el) return
      el.focus()
      el.setSelectionRange(text.length, text.length)
      autoGrow(el)
    })
  }

  const answerPermission = useCallback((requestId: string, optionId: string | null) => {
    acp().permissionResponse(sid, requestId, optionId)
    resolvePermissionLocal(sid, requestId, optionId)
  }, [sid, resolvePermissionLocal])
  const answerElicitation = useCallback((requestId: string, response: AcpElicitationResponse) => {
    acp().elicitationResponse(sid, requestId, response)
    resolveElicitationLocal(sid, requestId, response)
  }, [sid, resolveElicitationLocal])
  // Open a plan permission's markdown as a full-width, session-scoped tab. The
  // permission card (and its action buttons) stays in the thread — this is just
  // a roomier read for long plans.
  // Images and html blocks in the chat (see ChatMedia.tsx). The gallery is
  // every loaded image in this thread, collected from the DOM in chat order
  // when one is clicked.
  const [gallery, setGallery] = useState<{ images: GalleryImage[]; index: number } | null>(null)
  const closeGallery = useCallback(() => setGallery(null), [])
  const openHtml = useCallback((html: string) => {
    useTabsStore.getState().open({
      id: htmlTabId(sid, textKey(html)),
      kind: 'html',
      title: 'HTML preview',
      html,
      wsId: workspace?.id ?? wsId ?? '',
      ownerSid: sid
    })
  }, [sid, workspace?.id, wsId])
  // An agent's session may also show images from the agent's home (a task's
  // cwd is a worktree under it) and its allowed folders. Each is read through a
  // workspace rooted there, so the provider's confinement still applies.
  const agentId = useSessionsStore((s) => s.sessions.find((x) => x.id === sid)?.agentId ?? null)
  const [agentRoots, setAgentRoots] = useState<{ wsId: string; root: string }[]>([])
  useEffect(() => {
    setAgentRoots([])
    if (!agentId) return
    let cancelled = false
    void (async () => {
      const agents = await window.studio.agents.list().catch(() => [])
      const agent = agents.find((a) => a.id === agentId && (a.host ?? null) === (host ?? null))
      if (!agent) return
      const out: { wsId: string; root: string }[] = []
      for (const root of [agent.home, ...(agent.allowedFolders ?? [])]) {
        if (!root || (wsRoot && agentRootCovered(root, wsRoot))) continue
        const res = await window.studio.ensureProjectForSession(root, host ?? null).catch(() => null)
        if (res?.ok) out.push({ wsId: res.data.id, root: res.data.rootPath })
      }
      if (!cancelled) setAgentRoots(out)
    })()
    return () => { cancelled = true }
  }, [agentId, host, wsRoot])
  const mediaCtx = useMemo<ChatMediaCtx>(() => ({
    wsId: workspace?.id ?? null,
    root: wsRoot,
    cwd,
    extraRoots: agentRoots,
    openGallery: (el) => {
      const root = scrollRef.current
      if (root) setGallery(collectGallery(root, el))
    },
    openHtml
  }), [workspace?.id, wsRoot, cwd, agentRoots, openHtml])

  const openPlan = useCallback((requestId: string, text: string) => {
    useTabsStore.getState().open({
      id: planTabId(sid, requestId),
      kind: 'plan',
      title: 'Plan',
      text,
      wsId: workspace?.id ?? wsId ?? '',
      ownerSid: sid
    })
  }, [sid, workspace?.id, wsId])

  const selectMode = (id: string) => { acp().setMode(sid, id); setModeLocal(sid, id) }
  const selectModel = (id: string) => { acp().setModel(sid, id); setModelLocal(sid, id) }
  const selectEffort = (id: string) => { acp().setEffort(sid, id); setEffortLocal(sid, id) }

  return (
    <div className="acp-thread" style={visible ? undefined : { visibility: 'hidden', pointerEvents: 'none' }}>

      {engineStatus !== 'connected' && (
        <div className="acp-banner">
          {engineStatus === 'lost' ? 'Connection lost.' : 'Connection lost — reconnecting…'}
        </div>
      )}

      <div ref={bodyRef} className="acp-body">
        <div ref={scrollRef} className="acp-scroll" onScroll={onScroll} onMouseUp={updateSelPop} onKeyUp={updateSelPop}>
          <FileRefContext.Provider value={fileCtx}>
            <ChatMediaContext.Provider value={mediaCtx}>
              <MessageList sid={sid} items={items} working={working} bookmarked={bookmarkedIds} onAnswerPermission={answerPermission} onAnswerElicitation={answerElicitation} onOpenPlan={openPlan} />
            </ChatMediaContext.Provider>
          </FileRefContext.Provider>
          {gallery && (
            <ImageLightbox
              images={gallery.images}
              index={gallery.index}
              onIndex={(index) => setGallery((g) => (g ? { ...g, index } : g))}
              onClose={closeGallery}
              onOpenFile={workspace ? (p, inWsId) => { closeGallery(); openProjectFile(p, inWsId) } : undefined}
              onReveal={workspace?.kind === 'local' ? (p) => { void window.studio.revealInFileManager(p) } : undefined}
            />
          )}
        </div>
        {selPop && (
          <div
            className={`acp-sel-pop${selPop.below ? ' below' : ''}`}
            style={{ top: selPop.top, left: selPop.left }}
            // Keep the text selection alive while clicking an action.
            onMouseDown={(e) => e.preventDefault()}
          >
            <button type="button" onClick={copySelection}><Copy size={12} />Copy</button>
            <button type="button" onClick={mentionSelection}><AtSign size={12} />Mention</button>
          </div>
        )}
        {resuming && (
          <div className="acp-overlay">
            <span className="acp-spinner" />
          </div>
        )}
      </div>

      <div className="acp-composer">
        {/* Lives in the composer, which overlays the bottom of the thread, so it
            sits above the input instead of behind it. */}
        {(!atBottom || bookmarks.length > 0) && (
          <div className="acp-float">
            {offer && !atBottom && (
              bookmarkedIds.has(offer.itemId) ? (
                <button type="button" className="acp-float-pill marked" title="Remove this bookmark" onClick={() => removeBookmark(offer.itemId)}>
                  <BookmarkCheck size={13} /> Bookmarked
                </button>
              ) : (
                <button type="button" className="acp-float-pill" title="Bookmark this spot to come back to it later" onClick={() => addBookmark(offer)}>
                  <BookmarkPlus size={13} /> Bookmark this spot
                </button>
              )
            )}
            {bookmarks.length > 0 && (
              <div className="acp-marks" ref={marksRef}>
                <div className={`acp-float-split${marksOpen ? ' active' : ''}`}>
                  <button
                    type="button"
                    className="acp-float-pill"
                    title={bookmarks.length === 1 ? 'Go to bookmark' : 'Go to the previous bookmark (click again to step back)'}
                    onClick={jumpToPrevious}
                  >
                    <Bookmark size={13} /> {bookmarks.length}
                  </button>
                  <button
                    type="button"
                    className="acp-float-pill acp-float-more"
                    title="All bookmarks"
                    aria-expanded={marksOpen}
                    onClick={() => setMarksOpen((o) => !o)}
                  >
                    <ChevronDown size={13} />
                  </button>
                </div>
                {marksOpen && (
                  <div className="acp-marks-list" role="menu">
                    <div className="acp-marks-title">Bookmarks</div>
                    {bookmarks.map((b) => (
                      <div key={b.itemId} className="acp-marks-item" role="menuitem" tabIndex={0} onClick={() => jumpTo(b)}
                        onKeyDown={(e) => { if (e.key === 'Enter') jumpTo(b) }}>
                        <Bookmark size={12} className="acp-marks-icon" />
                        <span className="acp-marks-label">{b.label}</span>
                        <span className="acp-marks-time">{relTime(b.createdAt)}</span>
                        <button type="button" className="acp-marks-remove" title="Remove bookmark"
                          onClick={(e) => { e.stopPropagation(); removeBookmark(b.itemId) }}>
                          <X size={12} />
                        </button>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            )}
            {!atBottom && (
              <button type="button" className="acp-to-bottom" title="Scroll to bottom" onClick={scrollToBottom}>
                <ArrowDown size={14} />
              </button>
            )}
          </div>
        )}
        <div className="acp-composer-inner">
          {waiting && <div className="acp-waiting"><ShieldQuestion size={12} /> Claude is waiting for your permission above.</div>}
          {showMention && (
            <ul className="acp-cmd-suggest" role="listbox">
              {mentionSuggestions.map((s, i) => (
                <li
                  key={s.id}
                  role="option"
                  aria-selected={i === mentionHighlight}
                  className={`acp-cmd-item ${i === mentionHighlight ? 'active' : ''}`}
                  onMouseDown={(e) => { e.preventDefault(); applyMention(s) }}
                  onMouseEnter={() => setMentionHighlight(i)}
                >
                  <span className="acp-cmd-name">@{s.name}</span>
                  {s.description && <span className="acp-cmd-desc">{s.description}</span>}
                  {s.scope === 'host' && <span className="acp-cmd-scope">personal</span>}
                </li>
              ))}
            </ul>
          )}
          {showResume && (
            <ul className="acp-cmd-suggest acp-resume" role="listbox" ref={resumeListRef} aria-label="Resume a conversation">
              <li className="acp-resume-head">Resume a conversation <span>↑↓ choose · Enter resume · Esc close</span></li>
              {resumeList == null ? (
                <li className="acp-resume-note"><Loader2 size={12} className="spin" /> Loading conversations…</li>
              ) : resumeMatches.length === 0 ? (
                <li className="acp-resume-note">
                  {resumeList.length === 0 ? 'No past conversations in this folder.' : 'No conversation matches.'}
                </li>
              ) : (
                resumeMatches.map((c, i) => (
                  <li
                    key={c.sessionId}
                    role="option"
                    data-resume-index={i}
                    aria-selected={i === resumeHighlight}
                    className={`acp-cmd-item acp-resume-item ${i === resumeHighlight ? 'active' : ''}`}
                    title={c.sessionId}
                    onMouseDown={(e) => { e.preventDefault(); resumeInto(c.sessionId) }}
                    onMouseEnter={() => setResumeHighlight(i)}
                  >
                    <span className="acp-resume-title">{c.title || 'Untitled conversation'}</span>
                    {c.sessionId === currentConversation && <span className="acp-cmd-scope">current</span>}
                    <span className="acp-resume-detail">{resumeDetail(c)}</span>
                  </li>
                ))
              )}
            </ul>
          )}
          {showCmd && (
            <ul className="acp-cmd-suggest" role="listbox">
              {cmdSuggestions.map((c, i) => (
                <li
                  key={c.name}
                  role="option"
                  aria-selected={i === cmdHighlight}
                  className={`acp-cmd-item ${i === cmdHighlight ? 'active' : ''}`}
                  // mouseDown fires before the textarea blur, so the click registers.
                  onMouseDown={(e) => { e.preventDefault(); applyCommand(c) }}
                  onMouseEnter={() => setCmdHighlight(i)}
                >
                  <span className="acp-cmd-name">/{c.name}</span>
                  {c.description && <span className="acp-cmd-desc">{c.description}</span>}
                  {recentCommands.includes(c.name) && <Clock className="acp-cmd-recent" size={11} />}
                </li>
              ))}
            </ul>
          )}
          <div className={`acp-input-box ${focused ? 'focused' : ''}`}>
            {attachments.length > 0 && (
              <div className="acp-attachments">
                {attachments.map((a) => (
                  <div key={a.id} className="acp-attachment">
                    <img src={`data:${a.mimeType};base64,${a.data}`} alt="attachment" />
                    <button
                      className="acp-attachment-remove"
                      title="Remove image"
                      onClick={() => setAttachments((prev) => prev.filter((x) => x.id !== a.id))}
                    >
                      <X size={11} />
                    </button>
                  </div>
                ))}
              </div>
            )}
            <textarea
              ref={taRef}
              rows={1}
              value={draft}
              placeholder="Reply to Claude…"
              onFocus={() => setFocused(true)}
              onBlur={() => { setFocused(false); setCmdOpen(false); setMentionOpen(false); closeResume() }}
              onPaste={onPaste}
              onChange={(e) => {
                navPos.current = 0; setDraft(e.target.value); autoGrow(e.target); setCmdOpen(true); setCmdHighlight(0); setMentionOpen(true); setMentionHighlight(0)
                // Typing "/resume " opens the picker; the rest of the line filters it.
                if (/^\/resume\s/.test(e.target.value)) { if (resumeOpen) setResumeHighlight(0); else openResume(false) }
                else if (resumeOpen) closeResume()
              }}
              onKeyDown={(e) => {
                if (showResume) {
                  const n = resumeMatches.length
                  if (e.key === 'ArrowDown') { e.preventDefault(); if (n) setResumeHighlight((h) => (h + 1) % n); return }
                  if (e.key === 'ArrowUp') { e.preventDefault(); if (n) setResumeHighlight((h) => (h - 1 + n) % n); return }
                  if (e.key === 'Escape') { e.preventDefault(); closeResume(); setDraft(''); return }
                  // Enter falls through to send(), which picks via submitResume.
                }
                if (showMention) {
                  const pick = () => mentionSuggestions[Math.min(mentionHighlight, mentionSuggestions.length - 1)]
                  if (e.key === 'ArrowDown') { e.preventDefault(); setMentionHighlight((h) => (h + 1) % mentionSuggestions.length); return }
                  if (e.key === 'ArrowUp') { e.preventDefault(); setMentionHighlight((h) => (h - 1 + mentionSuggestions.length) % mentionSuggestions.length); return }
                  // Enter and Tab both just complete the mention — unlike a slash
                  // command it's part of a sentence, never the whole prompt.
                  if (e.key === 'Enter' || e.key === 'Tab') { e.preventDefault(); applyMention(pick()); return }
                  if (e.key === 'Escape') { e.preventDefault(); setMentionOpen(false); return }
                }
                if (showCmd) {
                  if (e.key === 'ArrowDown') { e.preventDefault(); setCmdHighlight((h) => (h + 1) % cmdSuggestions.length); return }
                  if (e.key === 'ArrowUp') { e.preventDefault(); setCmdHighlight((h) => (h - 1 + cmdSuggestions.length) % cmdSuggestions.length); return }
                  if (e.key === 'Enter') { e.preventDefault(); applyCommand(cmdSuggestions[Math.min(cmdHighlight, cmdSuggestions.length - 1)]); return }
                  if (e.key === 'Tab') { e.preventDefault(); completeCommand(cmdSuggestions[Math.min(cmdHighlight, cmdSuggestions.length - 1)]); return }
                  if (e.key === 'Escape') { e.preventDefault(); setCmdOpen(false); return }
                }
                // Arrow up/down recall previously sent prompts to edit and resend,
                // but only from the first/last line so multi-line editing still works.
                if (e.key === 'ArrowUp' && caretOnFirstLine(e.currentTarget) && recallHistory(1)) { e.preventDefault(); return }
                if (e.key === 'ArrowDown' && caretOnLastLine(e.currentTarget) && recallHistory(-1)) { e.preventDefault(); return }
                if (e.key === 'Escape' && working) { e.preventDefault(); acp().cancel(sid); return }
                if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); send() }
              }}
            />
            <div className="acp-input-row">
              {/* While the adapter is still initializing (no mode/model info yet)
                  show disabled placeholders so the toolbar keeps a stable layout
                  and reads as loading instead of popping in a moment later. */}
              {!modeState && !modelState && !model && (
                <>
                  <span className="acp-btn acp-btn-loading" aria-hidden="true"><Zap size={13} /><span>Mode</span></span>
                  <span className="acp-btn acp-btn-loading" aria-hidden="true"><Cpu size={12} /><span>Model</span></span>
                </>
              )}
              {modeState && (
                <Dropdown label={modeState.availableModes.find((m) => m.id === modeState.currentModeId)?.name ?? modeState.currentModeId} icon={<Zap size={13} />}>
                  {(close) => <ModeMenu modeState={modeState} onSelect={(id) => { selectMode(id); close() }} />}
                </Dropdown>
              )}
              {modelState && modelState.availableModels.length > 0 ? (
                <Dropdown label={modelState.availableModels.find((m) => m.id === modelState.currentModelId)?.name ?? model ?? 'Model'} icon={<Cpu size={12} />} menuClassName="acp-menu--flyout-host">
                  {(close) => <ModelMenu modelState={modelState} onSelect={(id) => { selectModel(id); close() }} />}
                </Dropdown>
              ) : (model && <span className="acp-pill"><Cpu size={12} /> {model}</span>)}
              {effortState && effortState.availableEfforts.length > 0 && (
                <Dropdown label={effortState.availableEfforts.find((e) => e.id === effortState.currentEffortId)?.name ?? 'Effort'} icon={<Gauge size={12} />}>
                  {(close) => <EffortMenu effortState={effortState} onSelect={(id) => { selectEffort(id); close() }} />}
                </Dropdown>
              )}
              {contextPct != null && (
                <span
                  className={`acp-context${contextPct >= 90 ? ' danger' : contextPct >= 75 ? ' warn' : ''}`}
                  title="Context window used"
                >
                  {contextPct}% context
                </span>
              )}
              <span className="acp-input-spacer" />
              {working ? (
                <button className="acp-send" title="Stop" onClick={() => acp().cancel(sid)}><Square size={14} /></button>
              ) : (
                <button className="acp-send" title="Send" disabled={!draft.trim() && attachments.length === 0} onClick={send}><ArrowUp size={16} /></button>
              )}
            </div>
          </div>
        </div>
      </div>
    </div>
  )
}

function ModeMenu({ modeState, onSelect }: { modeState: AcpModeState; onSelect: (id: string) => void }) {
  return (
    <>
      <div className="acp-menu-label">Permission mode</div>
      {modeState.availableModes.map((m) => (
        <button key={m.id} className={`acp-menu-item ${m.id === modeState.currentModeId ? 'active' : ''}`} onClick={() => onSelect(m.id)}>
          {m.name}{m.id === modeState.currentModeId && <Check size={12} style={{ marginLeft: 6 }} />}
          {m.description && <div className="acp-menu-desc">{m.description}</div>}
        </button>
      ))}
    </>
  )
}

// A legacy model is a full, version-pinned family id (e.g. claude-opus-4-6,
// claude-sonnet-4-5-...) rather than a rolling alias (opus[1m], sonnet, haiku)
// or the latest generation. These get tucked under a "More models" submenu so
// the top of the picker stays the current lineup, matching the web app.
function isLegacyModel(id: string): boolean {
  return /^claude-(opus|sonnet|haiku)-\d/i.test(id) && !/\[1m\]$/i.test(id)
}

function ModelMenuItem({ m, current, onSelect }: { m: AcpModelInfo; current: boolean; onSelect: (id: string) => void }) {
  return (
    <button className={`acp-menu-item ${current ? 'active' : ''}`} onClick={() => onSelect(m.id)}>
      {m.name}{current && <Check size={12} style={{ marginLeft: 6 }} />}
      {m.description && <div className="acp-menu-desc">{m.description}</div>}
    </button>
  )
}

function ModelMenu({ modelState, onSelect }: { modelState: AcpModelState; onSelect: (id: string) => void }) {
  const primary = modelState.availableModels.filter((m) => !isLegacyModel(m.id))
  const legacy = modelState.availableModels.filter((m) => isLegacyModel(m.id))
  const currentIsLegacy = legacy.some((m) => m.id === modelState.currentModelId)
  // Open state is controlled (not CSS :hover only) so keyboard and touch users
  // can open the flyout too. Start open when the active model lives inside it so
  // its selection checkmark is visible without hovering.
  const [showMore, setShowMore] = useState(currentIsLegacy)
  return (
    <>
      <div className="acp-menu-label">Model</div>
      {primary.map((m) => (
        <ModelMenuItem key={m.id} m={m} current={m.id === modelState.currentModelId} onSelect={onSelect} />
      ))}
      {legacy.length > 0 && (
        <div className="acp-submenu-host" onMouseEnter={() => setShowMore(true)} onMouseLeave={() => setShowMore(false)}>
          <button
            className={`acp-menu-item acp-menu-item-toggle ${currentIsLegacy ? 'active' : ''}`}
            onClick={() => setShowMore((v) => !v)}
            aria-haspopup="menu"
            aria-expanded={showMore}
          >
            <span>More models</span>
            <ChevronRight size={12} />
          </button>
          {showMore && (
            <div className="acp-submenu" role="menu">
              {legacy.map((m) => (
                <ModelMenuItem key={m.id} m={m} current={m.id === modelState.currentModelId} onSelect={onSelect} />
              ))}
            </div>
          )}
        </div>
      )}
    </>
  )
}

function EffortMenu({ effortState, onSelect }: { effortState: AcpEffortState; onSelect: (id: string) => void }) {
  return (
    <>
      <div className="acp-menu-label">Thinking effort</div>
      {effortState.availableEfforts.map((e) => (
        <button key={e.id} className={`acp-menu-item ${e.id === effortState.currentEffortId ? 'active' : ''}`} onClick={() => onSelect(e.id)}>
          {e.name}{e.id === effortState.currentEffortId && <Check size={12} style={{ marginLeft: 6 }} />}
          {e.description && <div className="acp-menu-desc">{e.description}</div>}
        </button>
      ))}
    </>
  )
}
