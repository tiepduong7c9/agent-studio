import { createContext, isValidElement, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react'
import type { ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { Check, ChevronLeft, ChevronRight, Code, Copy, Eye, FolderOpen, ImageOff, SquareArrowOutUpRight, X } from 'lucide-react'
import { mediaStreamUrl } from '../../../shared/mediaUrl'
import { CHAT_HTML_PARTITION } from '../../../shared/webTypes'
import { classifyImageSrc, htmlDataUrl, MAX_HTML_PREVIEW_CHARS } from '../acp/chat-media'
import type { WebviewEl } from './BrowserPane'

// Images and live HTML in the chat. Markdown images (and image blocks returned
// by tools) render inline and open in a lightbox that pages through every image
// in the session; a ```html block renders as a live preview in an isolated
// guest. The thread provides a ChatMediaContext; without one, images that need
// a project (files) show a placeholder.

export type ChatMediaCtx = {
  /** Workspace the session's files are read through, or null when none is open. */
  wsId: string | null
  /** Project root on its host; image files must lie under it. */
  root: string | null
  /** Session cwd; relative image paths resolve against it. */
  cwd: string | null
  /** More folders images may come from, each read through its own workspace:
   *  an agent session's home and allowed folders. */
  extraRoots: readonly { wsId: string; root: string }[]
  /** Opens the gallery at this image (an element carrying data-gallery-src). */
  openGallery: (el: HTMLElement) => void
  /** Opens an html block full size in an editor tab. */
  openHtml: (html: string) => void
}
export const ChatMediaContext = createContext<ChatMediaCtx | null>(null)

// Copy-to-clipboard affordance for code/output blocks; flips to a check briefly.
export function CopyButton({ getText, className }: { getText: () => string; className?: string }) {
  const [done, setDone] = useState(false)
  const onCopy = (e: React.MouseEvent) => {
    e.stopPropagation()
    const text = getText()
    if (!text) return
    navigator.clipboard?.writeText(text).then(() => {
      setDone(true)
      setTimeout(() => setDone(false), 1200)
    }).catch(() => {})
  }
  return (
    <button type="button" className={`acp-copy${className ? ` ${className}` : ''}`} title="Copy" onClick={onCopy}>
      {done ? <Check size={12} /> : <Copy size={12} />}
    </button>
  )
}

// ── Images ──────────────────────────────────────────────────────────────────

/**
 * One image in the chat. `src` is what the message gave: a path (absolute or
 * relative to the session cwd), a data:image URI or an https URL. Files load
 * through the studio-media:// stream, which reads them with the workspace's
 * provider — so SSH projects work, and the provider's confinement to the
 * project folder applies. Anything else shows a placeholder saying why.
 *
 * Loaded images carry data-gallery-* attributes; the lightbox collects them
 * from the thread in DOM (= chat) order.
 */
export function ChatImage({ src, alt, title, className = 'acp-img' }: {
  src: string | undefined
  alt?: string
  title?: string
  className?: string
}) {
  const ctx = useContext(ChatMediaContext)
  const [failed, setFailed] = useState(false)
  // Why a file failed, as the media protocol answered (e.g. "Project is not open").
  const [failReason, setFailReason] = useState<string | null>(null)
  const extraRoots = ctx?.extraRoots
  const resolved = useMemo(
    () => classifyImageSrc(src, { root: ctx?.root ?? null, cwd: ctx?.cwd ?? null, extraRoots: extraRoots?.map((r) => r.root) }),
    [src, ctx?.root, ctx?.cwd, extraRoots]
  )
  const wsId = resolved.kind === 'file' ? fileWsId(ctx, resolved.root) : null
  const url =
    resolved.kind === 'file' ? (wsId ? mediaStreamUrl(wsId, resolved.abs) : null)
    : resolved.kind === 'blocked' ? null
    : resolved.url
  useEffect(() => {
    setFailed(false)
    setFailReason(null)
  }, [url])
  const onError = () => {
    setFailed(true)
    // An <img> error says nothing; ask the protocol for its answer (one byte).
    if (!url?.startsWith('studio-media:')) return
    fetch(url, { headers: { Range: 'bytes=0-0' } })
      .then(async (r) => (r.ok ? null : `${r.status} ${(await r.text()).slice(0, 200)}`.trim()))
      .then((why) => setFailReason(why))
      .catch(() => {})
  }
  const abs = resolved.kind === 'file' ? resolved.abs : undefined
  // Data URIs are long and say nothing; name them by their caption only.
  const shownSrc = resolved.kind === 'data' ? '' : (abs ?? src ?? '')
  const caption = alt || title || shownSrc || 'Image'

  if (!url || failed) {
    const why =
      resolved.kind === 'blocked' ? resolved.reason
      : !url ? 'No project folder is open'
      : `Couldn't load the image${failReason ? ` (${failReason})` : ''}`
    return (
      <span className="acp-img-missing" title={shownSrc || undefined}>
        <ImageOff size={14} />
        <span className="acp-img-missing-text">
          {alt ? <span className="acp-img-missing-alt">{alt}</span> : null}
          <span>{why}{shownSrc ? `: ${shownSrc}` : ''}</span>
        </span>
      </span>
    )
  }
  return (
    <img
      className={className}
      src={url}
      alt={alt ?? ''}
      title={title || alt || shownSrc || undefined}
      loading="lazy"
      draggable={false}
      data-gallery-src={url}
      data-gallery-caption={caption}
      data-gallery-path={abs}
      data-gallery-ws={abs ? (wsId ?? undefined) : undefined}
      onError={onError}
      onClick={(e) => {
        e.preventDefault()
        e.stopPropagation()
        ctx?.openGallery(e.currentTarget)
      }}
    />
  )
}

/** The workspace a file under `root` is read through (see classifyImageSrc). */
function fileWsId(ctx: ChatMediaCtx | null, root: string): string | null {
  if (!ctx) return null
  const trim = (r: string) => r.replace(/\/+$/, '') || '/'
  if (ctx.root && trim(ctx.root) === root) return ctx.wsId
  return ctx.extraRoots.find((r) => trim(r.root) === root)?.wsId ?? null
}

/** `wsId`: the workspace a file image (`path`) is read through. */
export type GalleryImage = { src: string; caption: string; path?: string; wsId?: string }

/** The images loaded in a thread, in DOM (chat) order, and where `el` sits among them. */
export function collectGallery(root: HTMLElement, el: HTMLElement): { images: GalleryImage[]; index: number } {
  const els = Array.from(root.querySelectorAll<HTMLElement>('[data-gallery-src]'))
  const images = els.map((e) => ({
    src: e.dataset.gallerySrc!,
    caption: e.dataset.galleryCaption ?? '',
    path: e.dataset.galleryPath || undefined,
    wsId: e.dataset.galleryWs || undefined
  }))
  return { images, index: Math.max(0, els.indexOf(el)) }
}

/**
 * Full-size viewer over the app: ←/→ page through the session's images, Esc
 * closes. File images offer "Open file" (the editor's image viewer) and, for a
 * local project, "Reveal" in the OS file manager.
 */
export function ImageLightbox({ images, index, onIndex, onClose, onOpenFile, onReveal }: {
  images: GalleryImage[]
  index: number
  onIndex: (i: number) => void
  onClose: () => void
  onOpenFile?: (path: string, wsId?: string) => void
  onReveal?: (path: string) => void
}) {
  const ref = useRef<HTMLDivElement>(null)
  const count = images.length
  const cur = images[Math.min(index, count - 1)]
  const go = useCallback((d: number) => onIndex((index + d + count) % count), [index, count, onIndex])
  useEffect(() => {
    ref.current?.focus()
    // Capture phase, so the composer or a focused editor never sees the keys.
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose()
      else if (e.key === 'ArrowLeft' && count > 1) go(-1)
      else if (e.key === 'ArrowRight' && count > 1) go(1)
      else return
      e.preventDefault()
      e.stopPropagation()
    }
    window.addEventListener('keydown', onKey, true)
    return () => window.removeEventListener('keydown', onKey, true)
  }, [go, onClose, count])
  if (!cur) return null
  return createPortal(
    <div
      ref={ref}
      className="acp-lightbox"
      role="dialog"
      aria-modal="true"
      aria-label="Image viewer"
      tabIndex={-1}
      onClick={(e) => { if (e.target === e.currentTarget) onClose() }}
    >
      <button type="button" className="acp-lightbox-close" title="Close (Esc)" onClick={onClose}><X size={18} /></button>
      {count > 1 && (
        <button type="button" className="acp-lightbox-nav prev" title="Previous (←)" onClick={() => go(-1)}>
          <ChevronLeft size={22} />
        </button>
      )}
      <img key={cur.src} className="acp-lightbox-img" src={cur.src} alt={cur.caption} />
      {count > 1 && (
        <button type="button" className="acp-lightbox-nav next" title="Next (→)" onClick={() => go(1)}>
          <ChevronRight size={22} />
        </button>
      )}
      <div className="acp-lightbox-bar">
        {count > 1 && <span className="acp-lightbox-count">{index + 1} / {count}</span>}
        <span className="acp-lightbox-caption" title={cur.path ?? cur.caption}>
          {cur.caption}
          {cur.path && cur.path !== cur.caption ? <span className="acp-lightbox-path">{cur.path}</span> : null}
        </span>
        {cur.path && onOpenFile && (
          <button type="button" className="acp-lightbox-action" onClick={() => onOpenFile(cur.path!, cur.wsId)}>
            <SquareArrowOutUpRight size={13} /> Open file
          </button>
        )}
        {cur.path && onReveal && (
          <button type="button" className="acp-lightbox-action" onClick={() => onReveal(cur.path!)}>
            <FolderOpen size={13} /> Reveal
          </button>
        )}
      </div>
    </div>,
    document.body
  )
}

// ── HTML ────────────────────────────────────────────────────────────────────

/**
 * If `children` (a markdown <pre>'s content) is a ```html fenced block, return
 * its source text; otherwise null. Same shape as mermaidSource.
 */
export function htmlSource(children: ReactNode): string | null {
  const child = Array.isArray(children) ? children[0] : children
  if (!isValidElement(child)) return null
  const props = child.props as { className?: string; children?: ReactNode }
  if (!/(?:^|\s)language-html?(?:\s|$)/.test(props.className ?? '')) return null
  const c = props.children
  if (typeof c === 'string') return c
  if (Array.isArray(c) && c.every((x) => typeof x === 'string')) return c.join('')
  return null
}

type GuestEl = WebviewEl & { executeJavaScript(code: string): Promise<unknown> }

// Reports the document's height to the host through the console (the guest has
// no preload, so there is no IPC). A page can log the same line itself; all it
// can do with that is pick its own height, within the cap.
const HEIGHT_TAG = '__studio_chat_html_height:'
const HEIGHT_PROBE = `(() => {
  if (window.__studioHeightProbe) return;
  window.__studioHeightProbe = true;
  const send = () => console.log(${JSON.stringify(HEIGHT_TAG)} + Math.ceil(document.documentElement.getBoundingClientRect().height));
  new ResizeObserver(send).observe(document.documentElement);
  send();
})()`

/**
 * An html snippet rendered in an isolated <webview>: its own ephemeral
 * partition with no file protocol, no preload, no Node and a sandboxed
 * renderer (see main/index.ts and main/preview-links.ts), loaded from a data:
 * URL, so it has an opaque origin and shares nothing with the app. Scripts run;
 * links open in the browser; navigation, popups, permissions and downloads are
 * refused. Inline it sizes itself to the page, up to `maxHeight`; with `fill`
 * it takes its container (the editor tab).
 */
export function HtmlGuest({ html, fill = false, maxHeight = 480 }: { html: string; fill?: boolean; maxHeight?: number }) {
  const ref = useRef<GuestEl | null>(null)
  const src = useMemo(() => htmlDataUrl(html), [html])
  const [height, setHeight] = useState(120)
  useEffect(() => {
    const wv = ref.current
    if (!wv || fill) return
    const onReady = () => { wv.executeJavaScript(HEIGHT_PROBE).catch(() => {}) }
    const onConsole = (e: Event) => {
      const msg = (e as Event & { message?: string }).message ?? ''
      if (!msg.startsWith(HEIGHT_TAG)) return
      const h = Number(msg.slice(HEIGHT_TAG.length))
      if (Number.isFinite(h)) setHeight(Math.min(maxHeight, Math.max(24, h)))
    }
    wv.addEventListener('dom-ready', onReady)
    wv.addEventListener('console-message', onConsole)
    return () => {
      wv.removeEventListener('dom-ready', onReady)
      wv.removeEventListener('console-message', onConsole)
    }
  }, [fill, maxHeight])
  if (html.length > MAX_HTML_PREVIEW_CHARS) {
    return <div className="acp-html-note">Too large to preview.</div>
  }
  return (
    <webview
      ref={ref as never}
      className={`acp-html-guest${fill ? ' fill' : ''}`}
      style={fill ? undefined : { height }}
      partition={CHAT_HTML_PARTITION}
      src={src}
      // Lets target=_blank / window.open reach main's window-open handler,
      // which always denies and opens web links in the browser.
      allowpopups={true}
    />
  )
}

/** Mounts children only once the placeholder has come near the viewport. */
function useNearViewport<T extends Element>(): [React.RefObject<T | null>, boolean] {
  const ref = useRef<T | null>(null)
  const [near, setNear] = useState(false)
  useEffect(() => {
    const el = ref.current
    if (!el || near) return
    const io = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting)) setNear(true)
    }, { rootMargin: '400px 0px' })
    io.observe(el)
    return () => io.disconnect()
  }, [near])
  return [ref, near]
}

/**
 * A ```html block in an assistant message: a live preview with a small
 * toolbar (Code, Open in panel, Copy). While the message is still streaming
 * the block isn't `complete` yet, so it shows the code and renders the preview
 * only once the closing fence arrives — the page loads once, not per token.
 * Guests mount when scrolled near, so a long chat doesn't start them all.
 */
export function HtmlBlock({ code, complete }: { code: string; complete: boolean }) {
  const ctx = useContext(ChatMediaContext)
  const [showCode, setShowCode] = useState(false)
  const [nearRef, near] = useNearViewport<HTMLDivElement>()
  const codeView = !complete || showCode
  return (
    <div className="acp-code acp-html" ref={nearRef}>
      <div className="acp-html-bar">
        <span className="acp-html-label">HTML</span>
        {!complete && <span className="acp-html-hint">Preview shows when the block is complete…</span>}
        <span className="acp-html-spacer" />
        <button
          type="button"
          className={`acp-html-btn${showCode ? ' on' : ''}`}
          disabled={!complete}
          title={showCode ? 'Show the preview' : 'Show the code'}
          onClick={() => setShowCode((s) => !s)}
        >
          {showCode ? <Eye size={12} /> : <Code size={12} />} {showCode ? 'Preview' : 'Code'}
        </button>
        {ctx && (
          <button type="button" className="acp-html-btn" disabled={!complete} title="Open in a tab" onClick={() => ctx.openHtml(code)}>
            <SquareArrowOutUpRight size={12} /> Open in panel
          </button>
        )}
        <CopyButton className="acp-html-copy" getText={() => code} />
      </div>
      {codeView ? (
        <pre className="acp-html-src"><code className="language-html">{code}</code></pre>
      ) : near ? (
        <HtmlGuest html={code} />
      ) : (
        <div className="acp-html-guest" style={{ height: 120 }} />
      )}
    </div>
  )
}
