import { session, shell, type WebContents } from 'electron'
import { PREVIEW_PARTITION } from '../shared/webTypes'
import { classifyPreviewNav } from '../shared/previewLinks'
import { resolveSite } from './media-protocol'

/**
 * Keeps an HTML-preview guest on its document. Links (plain, target=_blank,
 * window.open, script-driven location changes) never navigate the preview or
 * open an Electron window: web and mailto links go to the OS handler, links to
 * other project files open in the app's file viewer (the host renderer is told
 * on `preview:open-file`), and anything else is dropped. Same-document #anchor
 * links still scroll the page.
 *
 * Called for every <webview> the main window attaches; guests outside the
 * preview partition (the in-app browser tab) are left alone.
 */
export function guardPreviewGuest(guest: WebContents, host: WebContents): void {
  if (guest.session !== session.fromPartition(PREVIEW_PARTITION)) return

  const follow = (target: string): void => {
    const nav = classifyPreviewNav(target, guest.getURL())
    if (nav.kind === 'external') {
      void shell.openExternal(nav.url).catch(() => {})
    } else if (nav.kind === 'project') {
      void openProjectFile(nav.url, host)
    }
  }

  guest.setWindowOpenHandler(({ url }) => {
    follow(url)
    return { action: 'deny' }
  })

  guest.on('will-navigate', (event, url) => {
    if (classifyPreviewNav(url, guest.getURL()).kind === 'in-page') return
    event.preventDefault()
    follow(url)
  })
}

async function openProjectFile(url: string, host: WebContents): Promise<void> {
  const resolved = await resolveSite(new URL(url)).catch(() => null)
  if (!resolved || 'error' in resolved || host.isDestroyed()) return
  host.send('preview:open-file', { wsId: resolved.provider.info.id, path: resolved.filePath })
}
