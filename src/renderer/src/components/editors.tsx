import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import ReactMarkdown from 'react-markdown'
import remarkGfm from 'remark-gfm'
import type { GitFileChange, ProjectInfo } from '../../../shared/types'
import { imageMimeType } from '../../../shared/imageTypes'
import { videoMimeType } from '../../../shared/videoTypes'
import { pdfMimeType } from '../../../shared/pdfTypes'
import { PREVIEW_PARTITION } from '../../../shared/webTypes'
import { mediaSiteUrl, mediaStreamUrl } from '../../../shared/mediaUrl'
import { monaco } from '../monaco'
import { usePreviewViewStore } from '../preview-view-store'
import { isSideBySide, useDiffViewStore } from '../diff-view-store'
import { useEditorBufferStore } from '../editor-buffer-store'
import { fileIconStyle } from './FileIcon'
import { Mermaid, mermaidSource } from './Mermaid'
import type { WebviewEl } from './BrowserPane'

// File and diff viewers backed by Monaco. The tabbed editor area mounts one
// per open file/diff tab. Text/markdown files open in an editable Monaco whose
// working content lives in the editor-buffer store (so edits survive tab
// switches); diffs stay read-only.

/** Routes video/image/markdown files to their inline viewers; everything else to Monaco. */
export function FileView({
  wsId,
  path,
  tabId,
  untitled
}: {
  wsId: string
  path: string
  tabId: string
  untitled?: boolean
}) {
  // Untitled scratch buffers have no file on disk: skip the read and open an
  // empty editable editor straight away.
  if (untitled) return <MonacoEditor tabId={tabId} path={path} untitled fallback="" />
  if (videoMimeType(path)) return <VideoView wsId={wsId} path={path} />
  const mimeType = imageMimeType(path)
  if (mimeType) return <ImageView wsId={wsId} path={path} mimeType={mimeType} />
  if (pdfMimeType(path)) return <PdfView wsId={wsId} path={path} />
  if (isMarkdown(path)) return <MarkdownFileView wsId={wsId} path={path} tabId={tabId} />
  // An HTML file only reaches here in source mode: its preview is mounted by the
  // editor area's persistent layer (see HtmlPreviewView), so it falls through to
  // the same editable Monaco as any other text file.
  return <TextFileView wsId={wsId} path={path} tabId={tabId} />
}

/** Whether a path is a markdown document (drives the preview toggle in the tab strip). */
export function isMarkdown(path: string): boolean {
  const ext = path.split('.').pop()?.toLowerCase() ?? ''
  return ext === 'md' || ext === 'markdown' || ext === 'mdx' || ext === 'mkd'
}

/** Loads a text file's contents over IPC, cancelling on path change/unmount. */
function useFileContent(wsId: string, path: string) {
  const [content, setContent] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    let cancelled = false
    setContent(null)
    setError(null)
    window.studio.readFile(wsId, path).then((result) => {
      if (cancelled) return
      if (result.ok) setContent(result.data)
      else setError(result.error)
    })
    return () => {
      cancelled = true
    }
  }, [wsId, path])

  return { content, error }
}

/** Streams a video via the studio-media:// protocol (see main/media-protocol.ts). */
function VideoView({ wsId, path }: { wsId: string; path: string }) {
  const src = mediaStreamUrl(wsId, path)
  return (
    <div className="video-viewer">
      <video src={src} controls preload="metadata" />
    </div>
  )
}

/**
 * Streams a PDF via the studio-media:// protocol into Chromium's built-in PDF
 * viewer (an <iframe>, which gives the full toolbar: zoom, page nav, print).
 * The renderer never loads the bytes itself — the protocol handles range
 * requests so large PDFs page in on demand.
 */
function PdfView({ wsId, path }: { wsId: string; path: string }) {
  const src = mediaStreamUrl(wsId, path)
  return (
    <div className="pdf-viewer">
      <iframe src={src} title={baseName(path)} />
    </div>
  )
}

function TextFileView({ wsId, path, tabId }: { wsId: string; path: string; tabId: string }) {
  const { content, error } = useFileContent(wsId, path)
  if (error) return <ViewerMessage message={error} />
  if (content === null) return <ViewerMessage message="Loading…" />
  return <MonacoEditor tabId={tabId} path={path} untitled={false} fallback={content} />
}

// Fenced code block in the preview, wrapped with a hover copy button. A
// ```mermaid block renders as a diagram; the copy button still yields its source.
function MarkdownCodeBlock({ children }: React.ComponentPropsWithoutRef<'pre'>) {
  const ref = useRef<HTMLPreElement>(null)
  const [copied, setCopied] = useState(false)
  const mermaid = mermaidSource(children)
  const onCopy = () => {
    const text = mermaid ?? ref.current?.textContent ?? ''
    if (!text) return
    navigator.clipboard
      ?.writeText(text)
      .then(() => {
        setCopied(true)
        setTimeout(() => setCopied(false), 1200)
      })
      .catch(() => {})
  }
  return (
    <div className="markdown-code">
      <button
        type="button"
        className={`markdown-copy codicon ${copied ? 'codicon-check' : 'codicon-copy'}`}
        title="Copy"
        onClick={onCopy}
      />
      {mermaid != null ? <Mermaid code={mermaid} /> : <pre ref={ref}>{children}</pre>}
    </div>
  )
}

/**
 * Resolves a markdown `<img>` src for display. Remote/data/blob URLs pass
 * through untouched; a repo-local path (absolute or relative to the markdown
 * file) is streamed via the studio-media:// protocol, since the renderer's
 * origin can't read project files directly.
 */
function resolveMarkdownImageSrc(
  src: string | undefined,
  wsId: string,
  fileDir: string
): string | undefined {
  if (!src) return src
  // Anything with an explicit scheme (http:, https:, data:, blob:…) or a
  // protocol-relative URL is left as-is.
  if (/^[a-z][a-z0-9+.-]*:/i.test(src) || src.startsWith('//')) return src
  const abs = normalizePath(src.startsWith('/') ? src : joinPath(fileDir, src))
  return mediaStreamUrl(wsId, abs)
}

/** Builds the markdown preview's element overrides, bound to the file's location. */
function markdownComponents(wsId: string, fileDir: string) {
  return {
    // Prevent link clicks from navigating the renderer away from the app.
    a: ({ children, href, ...props }: React.ComponentPropsWithoutRef<'a'>) => (
      <a {...props} href={href} title={href} onClick={(e) => e.preventDefault()}>
        {children}
      </a>
    ),
    // Resolve repo-local image paths so they load through the media protocol.
    img: ({ src, alt, ...props }: React.ComponentPropsWithoutRef<'img'>) => (
      <img {...props} src={resolveMarkdownImageSrc(src, wsId, fileDir)} alt={alt ?? ''} />
    ),
    pre: MarkdownCodeBlock
  }
}

/**
 * Renders an in-memory markdown string as a rendered preview (no file on disk),
 * reusing the same element overrides as the file preview. Used by the plan tab
 * to give an ExitPlanMode plan the full editor width.
 */
export function MarkdownTextView({ text, wsId, dir }: { text: string; wsId: string; dir: string }) {
  const components = useMemo(() => markdownComponents(wsId, dir), [wsId, dir])
  return (
    <div className="markdown-preview">
      <ReactMarkdown remarkPlugins={[remarkGfm]} components={components}>
        {text}
      </ReactMarkdown>
    </div>
  )
}

/**
 * Markdown files open in a rendered preview by default. The preview/source
 * toggle lives in the tab strip (see EditorArea) so it costs no editor space;
 * this reads the resulting mode from the shared store, keyed by tab id.
 */
function MarkdownFileView({ wsId, path, tabId }: { wsId: string; path: string; tabId: string }) {
  const { content, error } = useFileContent(wsId, path)
  const sourceMode = usePreviewViewStore((s) => !!s.sourceMode[tabId])
  // Once the file has been edited in source mode the preview should reflect the
  // unsaved working copy, not the stale on-disk content.
  const edited = useEditorBufferStore((s) => s.buffers[tabId]?.content)

  const components = useMemo(() => markdownComponents(wsId, dirName(path)), [wsId, path])

  if (error) return <ViewerMessage message={error} />
  if (content === null) return <ViewerMessage message="Loading…" />
  if (sourceMode) return <MonacoEditor tabId={tabId} path={path} untitled={false} fallback={content} />

  return (
    <div className="markdown-preview">
      <ReactMarkdown remarkPlugins={[remarkGfm]} components={components}>
        {edited ?? content}
      </ReactMarkdown>
    </div>
  )
}

/**
 * A live preview of an HTML document: an isolated <webview> pointed at the file
 * through the studio-media:// site route, so the page runs the way it would in
 * a browser — inline and file-local scripts execute, and remote assets (a CDN
 * <script>/<link>) load over the network. Serving from the project root means
 * both "./app.js" and "/app.js" resolve to project files.
 *
 * The guest is a separate process with no node integration, no popups, its own
 * session (so it shares no cookies or storage with the app or the browser tab)
 * and no permission prompts. What it can do is what a project served by a local
 * dev server could: run the repository's scripts, read any file under the
 * project root through its own origin, and talk to the network. Previewing a
 * page therefore means trusting the repository, the way `npm run dev` does.
 *
 * The preview always shows what's on disk. Unsaved edits in the source view
 * appear once the file is saved and the preview is reloaded — hence the reload
 * button the tab strip picks up from the store.
 *
 * Mounted by the editor area's persistent layer, not by FileView: a guest that
 * unmounted on every tab switch would reload the page and throw away whatever
 * state it had built up.
 */
export function HtmlPreviewView({
  wsId,
  rootPath,
  path,
  tabId
}: {
  wsId: string
  rootPath: string
  path: string
  tabId: string
}) {
  const ref = useRef<WebviewEl | null>(null)
  const setReloader = usePreviewViewStore((s) => s.setReloader)
  // Site URLs are relative to the project root, so a file outside it (or a tab
  // whose workspace has gone away) has no address to preview — say so rather
  // than mount a webview that can only 404.
  const posixRoot = rootPath.replace(/\\/g, '/')
  const posixPath = path.replace(/\\/g, '/')
  const rel = relativeToRoot(posixRoot, posixPath)
  const inProject = posixRoot !== '' && rel !== posixPath

  useEffect(() => {
    if (!inProject) return
    setReloader(tabId, () => ref.current?.reload())
    return () => setReloader(tabId, null)
  }, [tabId, inProject, setReloader])

  if (!inProject) {
    return <ViewerMessage message="Preview needs the file to be inside an open project folder." />
  }

  return (
    <div className="html-preview">
      <webview
        ref={ref as never}
        className="html-preview-webview"
        partition={PREVIEW_PARTITION}
        src={mediaSiteUrl(wsId, rel)}
        // Lets target=_blank / window.open reach main's window-open handler,
        // which always denies and opens the link outside (or in the viewer).
        allowpopups={true}
      />
    </div>
  )
}

const MIN_ZOOM = 0.1
const MAX_ZOOM = 32
const ZOOM_STEP = 1.2

function clampZoom(z: number): number {
  return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, z))
}

// Pan/zoom state: the image's top-left corner in viewport pixels (x, y) and its
// scale. The image is drawn with a transform, so it can be moved and zoomed
// anywhere — including past the edges — rather than scrolled within bounds.
type ImageViewState = { zoom: number; x: number; y: number }

function ImageView({ wsId, path, mimeType }: { wsId: string; path: string; mimeType: string }) {
  const [src, setSrc] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  // Intrinsic pixel size, known once the image loads; null until then.
  const [natural, setNatural] = useState<{ w: number; h: number } | null>(null)
  const [view, setView] = useState<ImageViewState>({ zoom: 1, x: 0, y: 0 })
  // In fit mode the view tracks the container (recomputed on resize); any pan
  // or zoom pins it until the user clicks "Fit" (or double-clicks) again.
  const [fit, setFit] = useState(true)
  const [dragging, setDragging] = useState(false)
  const viewportRef = useRef<HTMLDivElement>(null)
  // Latest view for the native wheel / pointer handlers, which outlive renders.
  const viewRef = useRef(view)
  viewRef.current = view

  useEffect(() => {
    let cancelled = false
    setSrc(null)
    setError(null)
    setNatural(null)
    setFit(true)
    window.studio.readFileBase64(wsId, path).then((result) => {
      if (cancelled) return
      if (result.ok) setSrc(`data:${mimeType};base64,${result.data}`)
      else setError(result.error)
    })
    return () => {
      cancelled = true
    }
  }, [wsId, path, mimeType])

  // The view that centers the image at `zoom`, or — without one — fits it in
  // the viewport (never upscaling past 100%).
  const centered = useCallback((zoom?: number): ImageViewState => {
    const el = viewportRef.current
    if (!el || !natural) return { zoom: 1, x: 0, y: 0 }
    const pad = 16
    const z = zoom ?? Math.max(MIN_ZOOM, Math.min(1, (el.clientWidth - 2 * pad) / natural.w, (el.clientHeight - 2 * pad) / natural.h))
    return { zoom: z, x: (el.clientWidth - natural.w * z) / 2, y: (el.clientHeight - natural.h * z) / 2 }
  }, [natural])

  // While fitting, follow the container size.
  useLayoutEffect(() => {
    if (!fit || !natural) return
    const el = viewportRef.current
    if (!el) return
    const apply = () => setView(centered())
    apply()
    const ro = new ResizeObserver(apply)
    ro.observe(el)
    return () => ro.disconnect()
  }, [fit, natural, centered])

  // Zoom by `factor`, keeping the image point under (px, py) — viewport
  // coordinates — fixed. Defaults to the viewport centre (toolbar buttons).
  const zoomAt = useCallback((factor: number, px?: number, py?: number) => {
    const el = viewportRef.current
    if (!el) return
    const cx = px ?? el.clientWidth / 2
    const cy = py ?? el.clientHeight / 2
    const v = viewRef.current
    const zoom = clampZoom(v.zoom * factor)
    const k = zoom / v.zoom
    setFit(false)
    setView({ zoom, x: cx - (cx - v.x) * k, y: cy - (cy - v.y) * k })
  }, [])

  // Wheel: Ctrl/Cmd + wheel (and trackpad pinch, which arrives as a ctrl-wheel)
  // zooms toward the cursor; a plain wheel or two-finger scroll pans. Attached
  // natively so we can preventDefault (React's wheel listener is passive).
  useEffect(() => {
    const el = viewportRef.current
    if (!el) return
    const onWheel = (e: WheelEvent) => {
      e.preventDefault()
      const scale = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? el.clientHeight : 1
      const dx = e.deltaX * scale
      const dy = e.deltaY * scale
      if (e.ctrlKey || e.metaKey) {
        const r = el.getBoundingClientRect()
        // Proportional to the delta: smooth for trackpads (many small deltas),
        // about one ZOOM_STEP per mouse-wheel notch (~100px).
        zoomAt(Math.exp(-Math.max(-100, Math.min(100, dy)) * 0.002), e.clientX - r.left, e.clientY - r.top)
      } else {
        // Shift + wheel scrolls sideways on a plain mouse.
        const [px, py] = e.shiftKey && !dx ? [dy, 0] : [dx, dy]
        setFit(false)
        setView((v) => ({ ...v, x: v.x - px, y: v.y - py }))
      }
    }
    el.addEventListener('wheel', onWheel, { passive: false })
    return () => el.removeEventListener('wheel', onWheel)
  }, [zoomAt])

  // Drag anywhere in the viewport to pan.
  const onPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0 || !natural) return
    e.preventDefault()
    const el = e.currentTarget
    el.setPointerCapture(e.pointerId)
    const start = { px: e.clientX, py: e.clientY, x: viewRef.current.x, y: viewRef.current.y }
    setDragging(true)
    const onMove = (ev: PointerEvent) => {
      setFit(false)
      setView((v) => ({ ...v, x: start.x + ev.clientX - start.px, y: start.y + ev.clientY - start.py }))
    }
    const onUp = () => {
      setDragging(false)
      el.removeEventListener('pointermove', onMove)
      el.removeEventListener('pointerup', onUp)
      el.removeEventListener('pointercancel', onUp)
    }
    el.addEventListener('pointermove', onMove)
    el.addEventListener('pointerup', onUp)
    el.addEventListener('pointercancel', onUp)
  }

  // Double-click: from fit, jump to 100% at the cursor; otherwise back to fit.
  const onDoubleClick = (e: React.MouseEvent<HTMLDivElement>) => {
    if (!natural) return
    if (fit) {
      const r = e.currentTarget.getBoundingClientRect()
      zoomAt(1 / viewRef.current.zoom, e.clientX - r.left, e.clientY - r.top)
    } else {
      setFit(true)
    }
  }

  if (error) return <ViewerMessage message={error} />

  const zoom = view.zoom
  const imgStyle: React.CSSProperties | undefined = natural
    ? {
        width: `${natural.w}px`,
        height: `${natural.h}px`,
        transform: `translate(${view.x}px, ${view.y}px) scale(${zoom})`,
        // Crisp pixels once zoomed in far enough to see them.
        imageRendering: zoom >= 3 ? 'pixelated' : 'auto'
      }
    : { visibility: 'hidden' }

  return (
    <div className="image-editor">
      <div className="image-toolbar">
        <span className="image-toolbar-info">
          {natural ? `${natural.w} × ${natural.h}` : ''}
        </span>
        <span className="topbar-spacer" />
        <button
          className="icon-button codicon codicon-zoom-out"
          title="Zoom Out (Ctrl+Scroll)"
          disabled={!natural || zoom <= MIN_ZOOM}
          onClick={() => zoomAt(1 / ZOOM_STEP)}
        />
        <span className="image-toolbar-zoom">{Math.round(zoom * 100)}%</span>
        <button
          className="icon-button codicon codicon-zoom-in"
          title="Zoom In (Ctrl+Scroll)"
          disabled={!natural || zoom >= MAX_ZOOM}
          onClick={() => zoomAt(ZOOM_STEP)}
        />
        <span className="diff-toolbar-sep" />
        <button
          className="image-toolbar-btn"
          title="Actual Size (100%)"
          disabled={!natural}
          onClick={() => { setFit(false); setView(centered(1)) }}
        >
          1:1
        </button>
        <button
          className={`image-toolbar-btn ${fit ? 'active' : ''}`}
          title="Fit to Window (double-click)"
          disabled={!natural}
          onClick={() => setFit(true)}
        >
          Fit
        </button>
      </div>
      <div
        className={`image-viewer ${dragging ? 'dragging' : ''}`}
        ref={viewportRef}
        onPointerDown={onPointerDown}
        onDoubleClick={onDoubleClick}
      >
        {src && (
          <img
            src={src}
            alt={baseName(path)}
            style={imgStyle}
            draggable={false}
            onLoad={(e) =>
              setNatural({ w: e.currentTarget.naturalWidth, h: e.currentTarget.naturalHeight })
            }
          />
        )}
      </div>
    </div>
  )
}

export function DiffView({
  project,
  change,
  tabId
}: {
  project: ProjectInfo
  change: GitFileChange
  tabId: string
}) {
  const [contents, setContents] = useState<{ original: string; modified: string } | null>(null)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    let cancelled = false
    const load = async () => {
      const headPath = change.origPath ?? change.path
      const original = await window.studio.gitShowHead(project.id, headPath)
      if (!original.ok) throw new Error(original.error)

      const deleted = change.worktree === 'D' || (change.index === 'D' && change.worktree === '.')
      let modified = ''
      if (!deleted) {
        const result = await window.studio.readFile(project.id, joinPath(project.rootPath, change.path))
        if (!result.ok) throw new Error(result.error)
        modified = result.data
      }
      return { original: original.data ?? '', modified }
    }
    load().then(
      (data) => !cancelled && setContents(data),
      (err) => !cancelled && setError(err.message)
    )
    return () => {
      cancelled = true
    }
  }, [project, change])

  if (error) return <ViewerMessage message={error} />
  if (!contents) return <ViewerMessage message="Loading…" />
  return (
    <MonacoDiffViewer
      original={contents.original}
      modified={contents.modified}
      path={change.path}
      tabId={tabId}
    />
  )
}

/**
 * Editable Monaco editor bound to the editor-buffer store. The model is seeded
 * from any existing buffer (preserving unsaved edits across tab switches),
 * falling back to `fallback` (the on-disk content) on first open; every change
 * is written back to the store. Saving to disk is handled at the app level
 * (Ctrl/Cmd+S), which reads the buffer this keeps current.
 */
function MonacoEditor({
  tabId,
  path,
  untitled,
  fallback
}: {
  tabId: string
  path: string
  untitled: boolean
  fallback: string
}) {
  const ref = useRef<HTMLDivElement>(null)

  useEffect(() => {
    const store = useEditorBufferStore.getState()
    const existing = store.buffers[tabId]
    const initial = existing ? existing.content : fallback
    store.ensure(tabId, initial, untitled)
    // Untitled buffers get a per-tab uri (no extension → plaintext); saved files
    // key off their path so Monaco infers the language from the extension.
    const uri = untitled
      ? monaco.Uri.from({ scheme: 'untitled', path: `/${tabId}` })
      : viewerUri('view', path)
    const model = monaco.editor.getModel(uri) ?? monaco.editor.createModel(initial, undefined, uri)
    if (model.getValue() !== initial) model.setValue(initial)
    const editor = monaco.editor.create(ref.current!, {
      model,
      readOnly: false,
      automaticLayout: true,
      fontSize: 13,
      renderWhitespace: 'none',
      scrollBeyondLastLine: false
    })
    // A fresh scratch buffer (Ctrl/Cmd+N) should be ready to type into without a
    // click. Existing files aren't auto-focused, so single-click tree previews
    // keep focus in the explorer for arrow-key navigation.
    if (untitled) editor.focus()
    const sub = model.onDidChangeContent(() =>
      useEditorBufferStore.getState().setContent(tabId, model.getValue())
    )
    return () => {
      sub.dispose()
      editor.dispose()
      model.dispose()
    }
  }, [tabId, path, untitled, fallback])

  return <div ref={ref} className="monaco-host" />
}

function MonacoDiffViewer({
  original,
  modified,
  path,
  tabId
}: {
  original: string
  modified: string
  path: string
  tabId: string
}) {
  const ref = useRef<HTMLDivElement>(null)
  const editorRef = useRef<monaco.editor.IStandaloneDiffEditor | null>(null)
  // Side-by-side vs inline is owned by the tab strip (see EditorArea), which
  // hosts the diff controls; default to side-by-side when unset.
  const sideBySide = useDiffViewStore((s) => isSideBySide(s.sideBySide, tabId))
  const setController = useDiffViewStore((s) => s.setController)

  useEffect(() => {
    const originalModel = monaco.editor.createModel(original, undefined, viewerUri('orig', path))
    const modifiedModel = monaco.editor.createModel(modified, undefined, viewerUri('mod', path))
    const editor = monaco.editor.createDiffEditor(ref.current!, {
      readOnly: true,
      automaticLayout: true,
      fontSize: 13,
      renderSideBySide: true,
      scrollBeyondLastLine: false,
      renderOverviewRuler: false
    })
    editor.setModel({ original: originalModel, modified: modifiedModel })
    editorRef.current = editor
    const goToDiff = (dir: 'previous' | 'next') => editor.goToDiff(dir)
    // getLineChanges is only populated once the diff has been computed. The
    // event can fire more than once (e.g. layout/option changes), so scroll to
    // the first hunk only on the initial computation that yields changes.
    let revealed = false
    const sub = editor.onDidUpdateDiff(() => {
      const changes = editor.getLineChanges() ?? []
      // Publish the change count to the tab strip so it can enable/disable the
      // navigation buttons (new object identity re-renders subscribers).
      setController(tabId, { changeCount: changes.length, goToDiff })
      if (!revealed && changes.length > 0) {
        revealed = true
        const first = changes[0]
        // Prefer the modified side; fall back to the original for pure deletions.
        const line = first.modifiedStartLineNumber || first.originalStartLineNumber
        const target = first.modifiedStartLineNumber
          ? editor.getModifiedEditor()
          : editor.getOriginalEditor()
        target.revealLineNearTop(line, monaco.editor.ScrollType.Immediate)
      }
    })
    return () => {
      sub.dispose()
      editor.dispose()
      editorRef.current = null
      originalModel.dispose()
      modifiedModel.dispose()
      setController(tabId, null)
    }
  }, [original, modified, path, tabId, setController])

  useEffect(() => {
    editorRef.current?.updateOptions({ renderSideBySide: sideBySide })
  }, [sideBySide])

  return <div ref={ref} className="monaco-host" />
}

export function ViewerMessage({ message }: { message: string }) {
  return <div className="viewer-message">{message}</div>
}

/**
 * VS Code-style breadcrumb bar: the file's repo-relative path split into
 * chevron-separated folder crumbs, ending in the file (with its icon).
 * `relPath` is already relative to the workspace root.
 */
export function Breadcrumbs({ relPath }: { relPath: string }) {
  const segments = relPath.split('/').filter(Boolean)
  if (segments.length === 0) return null
  const last = segments.length - 1
  const { glyph, color } = fileIconStyle(segments[last])
  return (
    <div className="breadcrumbs" role="navigation" aria-label="Breadcrumbs">
      {segments.map((seg, i) => (
        <span key={i} className="breadcrumb-item" title={seg}>
          {i > 0 && <span className="breadcrumb-sep codicon codicon-chevron-right" />}
          {i === last ? (
            <span className="seti-icon breadcrumb-icon" style={{ color }}>
              {glyph}
            </span>
          ) : (
            <span className="codicon codicon-folder breadcrumb-icon" />
          )}
          <span className="breadcrumb-label">{seg}</span>
        </span>
      ))}
    </div>
  )
}

/** Strips the workspace root prefix, yielding a repo-relative path. */
export function relativeToRoot(root: string | undefined, path: string): string {
  if (!root) return path
  const trimmed = root.replace(/\/+$/, '')
  return path.startsWith(trimmed + '/') ? path.slice(trimmed.length + 1) : path
}

/**
 * Per-view URI scheme avoids model collisions while keeping the file
 * extension so Monaco detects the language.
 */
function viewerUri(scheme: string, path: string) {
  return monaco.Uri.from({ scheme, path: path.startsWith('/') ? path : `/${path}` })
}

export function baseName(p: string): string {
  return p.split('/').pop() || p
}

function joinPath(root: string, rel: string): string {
  return `${root.replace(/\/+$/, '')}/${rel}`
}

/** The directory portion of an absolute path (its parent, or "/" at the root). */
function dirName(p: string): string {
  const i = p.lastIndexOf('/')
  return i <= 0 ? '/' : p.slice(0, i)
}

/** Collapses `.`/`..` segments in a path (POSIX-style), preserving leading `/`. */
function normalizePath(p: string): string {
  const isAbs = p.startsWith('/')
  const out: string[] = []
  for (const seg of p.split('/')) {
    if (seg === '' || seg === '.') continue
    if (seg === '..') {
      if (out.length && out[out.length - 1] !== '..') out.pop()
      else if (!isAbs) out.push('..')
    } else {
      out.push(seg)
    }
  }
  return (isAbs ? '/' : '') + out.join('/')
}
