import { session, shell, type WebContents } from 'electron'
import { CHAT_HTML_PARTITION, PREVIEW_PARTITION } from '../shared/webTypes'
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
 * preview partitions (the in-app browser tab) are left alone. Chat html blocks
 * (CHAT_HTML_PARTITION) follow the same rules; being data: documents, they only
 * ever produce external links.
 */
export function guardPreviewGuest(guest: WebContents, host: WebContents): void {
  if (
    guest.session !== session.fromPartition(PREVIEW_PARTITION) &&
    guest.session !== session.fromPartition(CHAT_HTML_PARTITION)
  ) {
    return
  }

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

/**
 * Locks down the session chat html blocks run in. Call once, after app `ready`.
 * It has no studio-media:// handler (so no file access), never grants a
 * permission (camera, microphone, location, notifications…) and never starts
 * a download — a snippet only renders.
 */
export function hardenChatHtmlSession(): void {
  const chat = session.fromPartition(CHAT_HTML_PARTITION)
  chat.setPermissionRequestHandler((_wc, _permission, callback) => callback(false))
  chat.setPermissionCheckHandler(() => false)
  chat.on('will-download', (event) => event.preventDefault())
}

async function openProjectFile(url: string, host: WebContents): Promise<void> {
  const resolved = await resolveSite(new URL(url)).catch(() => null)
  if (!resolved || 'error' in resolved || host.isDestroyed()) return
  host.send('preview:open-file', { wsId: resolved.provider.info.id, path: resolved.filePath })
}
