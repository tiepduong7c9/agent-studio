// Where a link clicked in the HTML preview should go (see main/preview-links.ts).
// Pure, so scripts/check-preview-links.mjs can exercise it without Electron.
//
// The preview <webview> must never navigate away from the previewed document:
//   - http/https/mailto links open outside the app (browser / mail client);
//   - links to other files under the project (the studio-media:// site the
//     preview is served from) open in the app's own file viewer;
//   - a link that only changes the #fragment scrolls inside the page;
//   - anything else (javascript:, file:, data:, custom schemes…) is dropped.

export type PreviewNav =
  | { kind: 'external'; url: string }
  | { kind: 'in-page' }
  | { kind: 'project'; url: string }
  | { kind: 'ignore' }

const EXTERNAL_PROTOCOLS = new Set(['http:', 'https:', 'mailto:'])

/**
 * Classifies a navigation from `current` (the preview's document URL) to
 * `target`. A project link keeps the full URL: the main process resolves its
 * host and path to a file the same way the media protocol serves it.
 */
export function classifyPreviewNav(target: string, current: string): PreviewNav {
  let to: URL
  try {
    to = new URL(target, current || undefined)
  } catch {
    return { kind: 'ignore' }
  }
  if (EXTERNAL_PROTOCOLS.has(to.protocol)) return { kind: 'external', url: to.href }

  let from: URL | null = null
  try {
    from = current ? new URL(current) : null
  } catch {
    from = null
  }
  if (to.protocol !== 'studio-media:' || !from || from.protocol !== 'studio-media:') {
    return { kind: 'ignore' }
  }
  // Only the site the page was served from: another workspace's host (or the
  // single-file stream host) is not this preview's project.
  if (to.host !== from.host) return { kind: 'ignore' }
  // The same document: a #fragment scrolls; without one it would only reload.
  if (to.pathname === from.pathname && to.search === from.search) {
    return to.hash !== '' ? { kind: 'in-page' } : { kind: 'ignore' }
  }
  return { kind: 'project', url: to.href }
}
