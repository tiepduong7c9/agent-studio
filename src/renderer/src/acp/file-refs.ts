// Detecting file paths in assistant messages and resolving them to real files,
// so the chat can turn them into one-click "open in editor" links. Pure (no
// imports) so scripts/check-file-refs.mjs can exercise it under plain Node.

export type FileMatch = { rel: string; abs: string }
export type FileMatcher = (token: string) => FileMatch | null

// Collapse "." and ".." segments in a posix path, keeping it absolute.
export function normalizePosix(path: string): string {
  const out: string[] = []
  for (const seg of path.split('/')) {
    if (seg === '' || seg === '.') continue
    if (seg === '..') out.pop()
    else out.push(seg)
  }
  return '/' + out.join('/')
}

// Characters a path token may contain. ":" "#" "?" and whitespace end a token,
// so URLs, "owner/repo#12" and "file.ts:12" split apart before matching.
const PATH_RE = /[A-Za-z0-9_@+.~/-]+/g
// Prose punctuation glued to the end of a token ("see a/b.ts.").
const TRAILING = /[).,;:'"`\]}!?]+$/

/**
 * Path-like tokens in a run of text, with their offsets. Only tokens that
 * could name a file are returned: they contain a "/" or end in an extension.
 * A token right after ":" (the "//host/…" of a URL) is skipped.
 */
export function pathTokens(value: string): { index: number; text: string }[] {
  const out: { index: number; text: string }[] = []
  let m: RegExpExecArray | null
  PATH_RE.lastIndex = 0
  while ((m = PATH_RE.exec(value))) {
    const core = m[0].replace(TRAILING, '')
    if (!core || (!core.includes('/') && !/\.[A-Za-z0-9]+$/.test(core))) continue
    const prev = m.index > 0 ? value[m.index - 1] : ''
    if (prev === ':' || core.startsWith('//')) continue
    out.push({ index: m.index, text: core })
  }
  return out
}

// A last path segment that is a file name with an extension: something before
// the dot, and an extension that starts with a letter (so "1.2" or "v2.0" are
// not files, while "report.html" and "a.test.ts" are).
const FILE_NAME_RE = /^[^/]*[^./]\.[A-Za-z][A-Za-z0-9]{0,9}$/

/**
 * Whether a path (relative or absolute, line ref already stripped) is shaped
 * enough like a file to be worth checking on disk when it isn't in the project
 * index: at least one "/", no empty segments, and a final segment with an
 * extension. Excludes "and/or", "1/2", dates, URLs and bare words.
 */
export function isFileShaped(p: string): boolean {
  if (p.startsWith('~')) return false
  const body = p.startsWith('/') ? p.slice(1) : p
  if (!body.includes('/')) return false
  const segs = body.split('/')
  if (segs.some((s) => s === '')) return false
  return FILE_NAME_RE.test(segs[segs.length - 1])
}

export type MatcherOptions = {
  /** Project files relative to the root (the git index, or a tree walk). */
  files: Set<string>
  /** Project root, absolute on the project host. */
  root: string
  /** Session cwd; relative paths resolve against it first. */
  cwd: string | null
  /**
   * Files outside the index (e.g. gitignored, or created after the index was
   * loaded) known to exist: absolute path → true. Filled in by `probe`.
   */
  exists?: (abs: string) => boolean
  /** Asks for an absolute path to be checked on disk (async, best-effort). */
  probe?: (abs: string) => void
}

/**
 * Build a resolver that maps a raw path token to the project file it names, or
 * null. Accepts a path relative to the session cwd, relative to the project
 * root, an absolute path under root, or an unambiguous basename; a trailing
 * :line[:col] reference is stripped. Returns null unless it names a real
 * project file: one in the index, or a file-shaped path `exists` confirms
 * (a miss asks `probe` to check, so a later render can link it).
 */
export function makeMatcher(opts: MatcherOptions): FileMatcher {
  const { files, cwd, exists, probe } = opts
  const r = opts.root.replace(/\/+$/, '')
  // basename → rel, but only where a basename names exactly one file (null marks
  // an ambiguous basename, so it never resolves to an arbitrary match).
  const byBase = new Map<string, string | null>()
  for (const rel of files) {
    const base = rel.slice(rel.lastIndexOf('/') + 1)
    byBase.set(base, byBase.has(base) ? null : rel)
  }
  const relOf = (abs: string): string | null => (abs.startsWith(r + '/') ? abs.slice(r.length + 1) : null)
  const hit = (rel: string): FileMatch | null => (files.has(rel) ? { rel, abs: `${r}/${rel}` } : null)
  const under = (abs: string): FileMatch | null => {
    const rel = relOf(abs)
    return rel ? hit(rel) : null
  }
  // A file-shaped path under root that isn't indexed: linked once `exists`
  // confirms it, otherwise queued for a check.
  const onDisk = (abs: string): FileMatch | null => {
    const rel = relOf(abs)
    if (!rel) return null
    if (exists?.(abs)) return { rel, abs }
    probe?.(abs)
    return null
  }
  return (token: string) => {
    const p = token.replace(/:\d+(?::\d+)?$/, '') // drop a trailing line[:col] ref
    if (!p) return null
    const tries: string[] = []
    if (p.startsWith('/')) tries.push(normalizePosix(p))
    else {
      if (cwd) tries.push(normalizePosix(`${cwd}/${p}`))
      tries.push(normalizePosix(`${r}/${p}`))
    }
    for (const abs of tries) { const m = under(abs); if (m) return m }
    if (!p.startsWith('/') && !p.includes('/')) { const rel = byBase.get(p); if (rel) return hit(rel) }
    if (!isFileShaped(p)) return null
    for (const abs of tries) { const m = onDisk(abs); if (m) return m }
    return null
  }
}
