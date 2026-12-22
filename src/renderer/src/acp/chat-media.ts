// Images and HTML in assistant messages: where a markdown image's src points,
// whether a fenced block has finished streaming, and how an ```html block is
// wrapped for its preview. Pure (no imports) so scripts/check-chat-media.mjs can
// exercise it under plain Node.

export type ImageSrc =
  /** A `data:image/…` URI, shown as is. */
  | { kind: 'data'; url: string }
  /** An https URL, loaded from the web. */
  | { kind: 'remote'; url: string }
  /** A file on the project host (absolute, posix), loaded through the provider
   *  of `root` — the most specific allowed folder it lies under. */
  | { kind: 'file'; abs: string; root: string }
  /** Not shown: `reason` says why, for the placeholder. */
  | { kind: 'blocked'; reason: string }

export type ImageSrcOptions = {
  /** Project root on its host; files must lie under it (as for file links). */
  root: string | null
  /** Session cwd; relative paths resolve against it (else against the root). */
  cwd: string | null
  /** More folders on the same host files may lie under — an agent session's
   *  home and allowed folders. */
  extraRoots?: readonly string[]
}

const trimRoot = (r: string): string => r.replace(/\/+$/, '') || '/'
const under = (abs: string, root: string): boolean =>
  root === '/' ? abs.startsWith('/') : abs === root || abs.startsWith(root + '/')

// Raster and SVG images only — never data:text/html and friends. SVG is safe
// here: an <img> never runs a document's scripts.
const DATA_IMAGE_RE = /^data:image\/[a-z0-9.+-]+(;[a-z0-9.+=-]+)*,/i
const SCHEME_RE = /^([a-z][a-z0-9+.-]*):/i

// Collapse "." and ".." segments in a posix path, keeping it absolute.
function normalizePosix(path: string): string {
  const out: string[] = []
  for (const seg of path.split('/')) {
    if (seg === '' || seg === '.') continue
    if (seg === '..') out.pop()
    else out.push(seg)
  }
  return '/' + out.join('/')
}

// Markdown percent-encodes spaces and the like in a destination; file names
// want the decoded form. A stray "%" just stays as written.
function decode(p: string): string {
  try {
    return decodeURIComponent(p)
  } catch {
    return p
  }
}

/**
 * Classifies a markdown image src. Files resolve the way chat file links do:
 * absolute, or relative to the session cwd, and only when they lie under the
 * project root (or, for an agent's session, its home or allowed folders) — the
 * folders the session's provider reads are confined to, so this never reaches
 * further than file links and previews already do.
 */
export function classifyImageSrc(src: string | null | undefined, opts: ImageSrcOptions): ImageSrc {
  const s = (src ?? '').trim()
  if (!s) return { kind: 'blocked', reason: 'No image source' }
  if (s.startsWith('//')) return { kind: 'blocked', reason: 'Only https images can load' }
  const scheme = SCHEME_RE.exec(s)?.[1]?.toLowerCase()
  let path: string
  if (scheme === 'data') {
    return DATA_IMAGE_RE.test(s) ? { kind: 'data', url: s } : { kind: 'blocked', reason: 'Not an image' }
  } else if (scheme === 'https') {
    return { kind: 'remote', url: s }
  } else if (scheme === 'http') {
    return { kind: 'blocked', reason: 'Only https images can load' }
  } else if (scheme === 'file') {
    // file:///abs/path (an empty or "localhost" host only).
    const m = /^file:\/\/(?:localhost)?(\/[^?#]*)/i.exec(s)
    if (!m) return { kind: 'blocked', reason: 'Unsupported file URL' }
    path = decode(m[1])
  } else if (scheme) {
    return { kind: 'blocked', reason: `Unsupported image source (${scheme}:)` }
  } else {
    path = decode(s.replace(/[?#].*$/, ''))
  }
  if (path.startsWith('~')) return { kind: 'blocked', reason: 'Home-relative paths are not supported' }
  const root = opts.root ? trimRoot(opts.root) : null
  if (!root) return { kind: 'blocked', reason: 'No project folder is open' }
  const base = opts.cwd || root
  const abs = normalizePosix(path.startsWith('/') ? path : `${base}/${path}`)
  // The most specific folder holding it, so it's read through that folder's provider.
  let match: string | null = null
  for (const r of [root, ...(opts.extraRoots ?? []).filter(Boolean).map(trimRoot)]) {
    if (abs !== r && under(abs, r) && (!match || r.length > match.length)) match = r
  }
  if (!match) return { kind: 'blocked', reason: 'Outside the project folder' }
  return { kind: 'file', abs, root: match }
}

// A fence line: up to 3 spaces of indent, then 3+ backticks or tildes. Lines
// inside a blockquote carry ">" markers in the source; they're stripped first.
const FENCE_RE = /^ {0,3}(`{3,}|~{3,})/

function unquote(line: string): string {
  return line.replace(/^(?:\s*>)+ ?/, '')
}

/**
 * Whether the source of one fenced code block (from its opening fence to the
 * end of the block, as the parser's position reports it) has its closing fence
 * yet. While a message streams, an unclosed fence runs to the end of the text;
 * the block is final only once the closing fence has arrived.
 */
export function isFenceClosed(block: string): boolean {
  const lines = block.replace(/\s+$/, '').split('\n').map(unquote)
  if (lines.length < 2) return false
  const open = FENCE_RE.exec(lines[0])
  if (!open) return false
  const last = lines[lines.length - 1].trim()
  const close = /^(`{3,}|~{3,})$/.exec(last)
  return !!close && close[1][0] === open[1][0] && close[1].length >= open[1].length
}

/**
 * The document an ```html block previews. A full document (doctype or <html>)
 * is used as written; a fragment gets a minimal shell so it renders in UTF-8
 * with readable defaults.
 */
export function htmlDocument(code: string): string {
  if (/^\s*(<!doctype\s|<html[\s>])/i.test(code)) return code
  return `<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><style>body{margin:12px;font-family:system-ui,-apple-system,sans-serif}</style></head><body>${code}</body></html>`
}

/** Chromium refuses URLs longer than 2 MB; leave room for the prefix. */
export const MAX_HTML_PREVIEW_CHARS = 1_500_000

/** The data: URL an html block is loaded from in its isolated guest. */
export function htmlDataUrl(code: string): string {
  return `data:text/html;charset=utf-8,${encodeURIComponent(htmlDocument(code))}`
}

/**
 * Images a tool returned (e.g. a screenshot), as data: URIs in content order.
 * ACP wraps them as `{ type: 'content', content: { type: 'image', data,
 * mimeType } }`; a bare image block is accepted too. Non-image MIME types are
 * skipped.
 */
export function toolImageUrls(content: readonly { type: string; content?: unknown; [k: string]: unknown }[]): string[] {
  const out: string[] = []
  for (const c of content) {
    const block = (c.type === 'content' ? c.content : c) as { type?: unknown; data?: unknown; mimeType?: unknown } | undefined
    if (!block || block.type !== 'image') continue
    const { data, mimeType } = block
    if (typeof data !== 'string' || !data || typeof mimeType !== 'string') continue
    if (!/^image\/[a-z0-9.+-]+$/i.test(mimeType)) continue
    out.push(`data:${mimeType};base64,${data}`)
  }
  return out
}

/** A short, stable key for a piece of text (FNV-1a), e.g. to dedupe tabs. */
export function textKey(text: string): string {
  let h = 0x811c9dc5
  for (let i = 0; i < text.length; i++) {
    h ^= text.charCodeAt(i)
    h = Math.imul(h, 0x01000193) >>> 0
  }
  return h.toString(16).padStart(8, '0') + text.length.toString(16)
}
