import { promises as fsp } from 'fs'
import * as path from 'path'
import { app, BrowserWindow, dialog, ipcMain, Notification, shell } from 'electron'
import type { GitFileChange, Result, SshConnectOptions } from '../shared/types'
import { listBrowsers, openInBrowser, openInWindow } from './browsers'
import { engineHostKey, workspaceId } from '../shared/types'
import { wsHostId } from '../shared/mediaUrl'
import { clearSshEngine, LOCAL_HOST_KEY, registerEngineTarget, sshTargetFor } from './engine'
import { localWorktreeInfo, remoteWorktreeInfo } from './git/worktree'
import { LocalProjectProvider } from './providers/local'
import {
  establishSshSession,
  listRemoteDirs,
  makeRemoteDir,
  resolveRemoteDir,
  SshProjectProvider,
  type SshSession
} from './providers/ssh'
import type { ProjectProvider } from './providers/types'
import { ProviderRegistry } from './provider-registry'
import { loadSavedHosts, removeHost, saveHost } from './remote-hosts'
import { libraryRoot } from './skills-library'

// Several projects can be open at once — a local folder and one or more SSH
// remotes — so providers are held in a registry keyed by workspace id. File/git
// IPC calls carry the workspace id so they route to the right provider. SSH
// folders are re-rooted on the host's current connection after a reconnect (see
// provider-registry.ts).
const providers = new ProviderRegistry<ProjectProvider>((host, rootPath) => {
  const session = sshHosts.get(host)
  return session ? SshProjectProvider.shared(session.client, session.sftp, rootPath, host) : undefined
})

// The ACP engine hub, so opening/closing a project can spin up / tear down the
// engine for its host. Injected by index.ts (both live in the main process).
export interface AcpHub {
  ensureHost(hostKey: string): void
  ensureHostReady(hostKey: string): Promise<void>
  releaseHost(hostKey: string): void
}
let acpHub: AcpHub | null = null

// Connected SSH hosts, keyed by host key ("user@host"). A connection is kept
// open for the life of the host (independent of any opened folder): its remote
// ~/.claude/projects and sessions surface as soon as it connects, and the same
// ssh2 client backs the engine tunnel and every rooted provider on that host.
const sshHosts = new Map<string, SshSession>()

function endSshHosts(): void {
  for (const session of sshHosts.values()) session.client.end()
  sshHosts.clear()
}

// Outstanding OS notifications (session done / waiting), cleared together when
// the user returns to the app. See the app:notify handler for why per-click
// close() alone is unreliable on Linux.
const activeNotifications = new Set<Notification>()

/** Close every on-screen session notification. Called on notification click and
 *  on window focus. */
export function dismissAllNotifications(): void {
  for (const notification of activeNotifications) notification.close()
  activeNotifications.clear()
}

function addProvider(provider: ProjectProvider): ProjectProvider {
  // Re-opening the same folder returns the existing provider.
  const added = providers.add(provider)
  acpHub?.ensureHost(engineHostKey(added.info))
  return added
}

/** Close one workspace. The ssh host connection stays up (it's owned by the
 *  host, not the folder) — closing a folder just drops its provider. */
function closeProvider(wsId: string): void {
  providers.close(wsId)
}

/** Establish (or reuse) an SSH host connection and eagerly provision/update its
 *  engine daemon. Returns the "user@host" key. On a fresh connection whose
 *  engine fails to come up, tears the half-open connection down so a retry is
 *  clean; a reused live host is left intact. */
async function connectSshHost(opts: SshConnectOptions): Promise<string> {
  const host = `${opts.username}@${opts.host}`
  const isNew = !sshHosts.has(host)
  if (isNew) {
    const session = await establishSshSession(opts)
    sshHosts.set(host, session)
    registerEngineTarget({ kind: 'ssh', host, client: session.client, sftp: session.sftp })
  }
  try {
    await acpHub?.ensureHostReady(`ssh:${host}`)
  } catch (err) {
    if (isNew) disconnectHost(host, { keepFolders: true })
    throw err
  }
  return host
}

/** Disconnect an SSH host: drop its rooted folders, its engine, and end the
 *  ssh client. `keepFolders` (a reconnect) remembers the folders so they're
 *  re-rooted on the next connection; an explicit disconnect forgets them, as
 *  the renderer drops them too. */
function disconnectHost(host: string, { keepFolders = false } = {}): void {
  providers.dropHost(host, { keepFolders })
  clearSshEngine(host)
  acpHub?.releaseHost(`ssh:${host}`)
  const session = sshHosts.get(host)
  session?.client.end()
  sshHosts.delete(host)
}

// Expand a leading ~ against the connected session's home (SFTP realpath does
// not do shell tilde expansion).
function expandRemote(session: SshSession, p: string): string {
  if (p === '~') return session.home
  if (p.startsWith('~/')) return `${session.home.replace(/\/+$/, '')}/${p.slice(2)}`
  return p
}

function requireProvider(wsId: string): ProjectProvider {
  const provider = providers.get(wsId)
  if (!provider) throw new Error('Project is not open')
  return provider
}

/** The provider for a workspace, or undefined. Used by the media protocol. */
export function getProvider(wsId: string): ProjectProvider | undefined {
  return providers.get(wsId)
}

/**
 * The open provider whose workspace id maps to `host` — the hashed handle the
 * media protocol's site URLs carry in place of the (un-hostname-able) workspace
 * id. Few workspaces are ever open, so a scan is cheaper than another index.
 */
export function getProviderByWsHost(host: string): ProjectProvider | undefined {
  return providers.find((id) => wsHostId(id) === host)
}

function handle<T>(channel: string, fn: (...args: any[]) => Promise<T>): void {
  ipcMain.handle(channel, async (_event, ...args): Promise<Result<T>> => {
    try {
      return { ok: true, data: await fn(...args) }
    } catch (err: any) {
      return { ok: false, error: err?.message || String(err) }
    }
  })
}

export function registerIpcHandlers(getWindow: () => BrowserWindow | null, hub: AcpHub): void {
  acpHub = hub

  handle('project:openLocal', async () => {
    const win = getWindow()
    if (!win) throw new Error('No window')
    const result = await dialog.showOpenDialog(win, {
      title: 'Open Project Folder',
      // createDirectory adds the native "New Folder" affordance so a folder can
      // be created and opened in one step.
      properties: ['openDirectory', 'createDirectory']
    })
    if (result.canceled || result.filePaths.length === 0) return null
    return addProvider(new LocalProjectProvider(result.filePaths[0])).info
  })

  // Open a folder directly by path (no dialog) — used by STUDIO_OPEN_PATH
  // and later by things like a recent-projects list.
  handle('project:openLocalPath', async (dirPath: string) => {
    return addProvider(new LocalProjectProvider(dirPath)).info
  })

  // Ensure a provider is rooted at a session's working directory so the file/git
  // panels can follow it, even when that folder was never opened as a workspace.
  // Local folders open directly; remote folders reuse the host's engine ssh
  // connection (so it must already be connected).
  handle('project:ensureForSession', async (cwd: string, host: string | null) => {
    if (!host) return addProvider(new LocalProjectProvider(cwd)).info
    const existing = providers.get(workspaceId({ kind: 'ssh', host, rootPath: cwd }))
    if (existing) return existing.info
    const target = sshTargetFor(host)
    if (!target) throw new Error(`Not connected to ${host}`)
    return addProvider(SshProjectProvider.shared(target.client, target.sftp, cwd, host)).info
  })

  // Authenticate and wire the host's engine so its remote projects/sessions
  // surface immediately — no folder selection required (same as the local host).
  // Re-connecting to an already-connected host reuses the live session. The
  // remote daemon is provisioned/updated eagerly here (version-gated), so a
  // provisioning failure is reported at connect time rather than swallowed.
  handle('project:connectSsh', async (opts: SshConnectOptions) => {
    const host = await connectSshHost(opts)
    // Remember for auto-reconnect on the next launch (only once it works).
    saveHost(opts)
    return { home: sshHosts.get(host)!.home, host }
  })

  // Lists subdirectories on a connected host (remote folder picker).
  handle('ssh:listDir', async (host: string, dirPath: string) => {
    const session = sshHosts.get(host)
    if (!session) throw new Error(`Not connected to ${host}`)
    return listRemoteDirs(session.sftp, expandRemote(session, dirPath))
  })

  // Create a new folder `name` inside `parentPath` on a connected host; returns
  // its absolute path so the folder picker can descend into it.
  handle('ssh:makeDir', async (host: string, parentPath: string, name: string) => {
    const session = sshHosts.get(host)
    if (!session) throw new Error(`Not connected to ${host}`)
    return makeRemoteDir(session.sftp, expandRemote(session, parentPath), name)
  })

  // Root a project at the chosen folder on a connected host, so it opens as a
  // workspace. The host's shared ssh connection backs the provider.
  handle('ssh:openRemote', async (host: string, dirPath: string) => {
    const session = sshHosts.get(host)
    if (!session) throw new Error(`Not connected to ${host}`)
    const root = await resolveRemoteDir(session.sftp, expandRemote(session, dirPath))
    return addProvider(SshProjectProvider.shared(session.client, session.sftp, root, host)).info
  })

  // Disconnect a host: drop its open folders, engine, and ssh connection, and
  // forget it so it isn't auto-reconnected on the next launch.
  handle('ssh:disconnect', async (host: string) => {
    disconnectHost(host)
    removeHost(host)
  })

  // Reconnect every remembered host (called on startup). Each is attempted
  // independently; one bad host (server down, auth changed) doesn't block the
  // rest. Returns every remembered host with whether it came back up, so the
  // sidebar can still surface a host that's currently unreachable (with a
  // disconnected indicator + Reconnect action) rather than hiding it.
  handle('ssh:reconnectSaved', async () => {
    return Promise.all(
      loadSavedHosts().map((opts) => {
        const host = `${opts.username}@${opts.host}`
        return connectSshHost(opts).then(
          () => ({ host, connected: true }),
          () => ({ host, connected: false })
        )
      })
    )
  })

  // Reconnect a single remembered host on demand — the "Reconnect" action on a
  // disconnected host in the sidebar (and the renderer's background auto-retry).
  // Its credentials come from the saved set. A host reaches this state mainly
  // when its ssh transport died, so tear down any stale session first and
  // re-establish a fresh connection rather than reusing the broken one.
  handle('ssh:reconnect', async (hostKey: string) => {
    const opts = loadSavedHosts().find((o) => `${o.username}@${o.host}` === hostKey)
    if (!opts) throw new Error(`No saved credentials for ${hostKey}`)
    if (sshHosts.has(hostKey)) disconnectHost(hostKey, { keepFolders: true })
    return connectSshHost(opts)
  })

  handle('project:close', async (wsId: string) => {
    closeProvider(wsId)
  })

  handle('fs:readDir', async (wsId: string, dirPath: string) => {
    return requireProvider(wsId).readDir(dirPath)
  })

  handle('fs:readFile', async (wsId: string, filePath: string) => {
    return requireProvider(wsId).readFile(filePath)
  })

  handle('fs:writeFile', async (wsId: string, filePath: string, content: string) => {
    await requireProvider(wsId).writeFile(filePath, content)
  })

  handle('fs:listFiles', async (wsId: string) => {
    return requireProvider(wsId).listFiles()
  })

  handle('fs:readFileBase64', async (wsId: string, filePath: string) => {
    return requireProvider(wsId).readFileBase64(filePath)
  })

  handle('git:status', async (wsId: string) => {
    return requireProvider(wsId).gitStatus()
  })

  handle('git:remoteUrl', async (wsId: string) => {
    return requireProvider(wsId).gitRemoteUrl()
  })

  handle('git:showHead', async (wsId: string, relPath: string) => {
    return requireProvider(wsId).gitShowHead(relPath)
  })

  handle('git:log', async (wsId: string, limit?: number, allBranches?: boolean) => {
    return requireProvider(wsId).gitLog(limit, allBranches)
  })

  handle('git:discard', async (wsId: string, changes: GitFileChange[]) => {
    await requireProvider(wsId).gitDiscard(changes)
  })

  handle('git:branches', async (wsId: string) => {
    return requireProvider(wsId).gitBranches()
  })

  // Worktree/branch of an arbitrary session cwd — no workspace required, so the
  // sessions list can label rows for folders that were never opened. A remote
  // cwd needs its host connected; an unknown host answers null rather than
  // failing the row.
  handle('git:worktreeInfo', async (cwd: string, host: string | null) => {
    if (!host) return localWorktreeInfo(cwd)
    const session = sshHosts.get(host)
    return session ? remoteWorktreeInfo(session.client, cwd) : null
  })

  handle('git:checkout', async (wsId: string, branch: string, discardLocal: boolean) => {
    await requireProvider(wsId).gitCheckout(branch, discardLocal)
  })

  handle('git:pull', async (wsId: string, discardLocal: boolean) => {
    return requireProvider(wsId).gitPull(discardLocal)
  })

  handle('fs:createFile', async (wsId: string, filePath: string) => {
    await requireProvider(wsId).createFile(filePath)
  })

  handle('fs:createDir', async (wsId: string, dirPath: string) => {
    await requireProvider(wsId).createDir(dirPath)
  })

  handle('fs:rename', async (wsId: string, oldPath: string, newPath: string) => {
    await requireProvider(wsId).rename(oldPath, newPath)
  })

  handle('fs:delete', async (wsId: string, entryPath: string) => {
    const provider = requireProvider(wsId)
    if (provider.info.kind === 'local') {
      try {
        await shell.trashItem(entryPath)
        return
      } catch {
        // fall through to permanent delete
      }
    }
    await provider.deleteEntry(entryPath)
  })

  handle('app:reveal', async (entryPath: string) => {
    shell.showItemInFolder(entryPath)
  })

  // Inject a library skill into an open project: copy the library skill folder
  // (`sourceDir`, under the app library) into the project's .claude/skills, via
  // the workspace provider so it works for local and ssh projects alike.
  // Re-injecting replaces the existing folder wholesale (uploadDir only merges,
  // so we delete first) — otherwise a resource dropped from the library would be
  // left behind as a stale file in the project.
  handle('skills:inject', async (wsId: string, sourceDir: string) => {
    const provider = requireProvider(wsId)
    const root = path.resolve(libraryRoot())
    const src = path.resolve(sourceDir)
    if (src !== root && !src.startsWith(root + path.sep)) {
      throw new Error('Not a library skill')
    }
    const name = path.basename(src)
    const claudeDir = joinRemote(provider.info.rootPath, '.claude')
    const skillsDir = joinRemote(claudeDir, 'skills')
    const dest = joinRemote(skillsDir, name)
    // Best-effort parent creation (mkdir errors if the dir already exists).
    await provider.createDir(claudeDir).catch(() => {})
    await provider.createDir(skillsDir).catch(() => {})
    // Clear any prior copy so removed files don't linger (no-op if absent).
    await provider.deleteEntry(dest).catch(() => {})
    await provider.uploadDir(src, dest)
    return { name }
  })

  handle('app:version', async () => app.getVersion())

  // The renderer's persisted view state for the Rust app (PLAN D10,
  // docs/rewrite/ELECTRON-DATA.md): written atomically, never read back here.
  handle('app:writeElectronExport', async (json: string) => {
    if (typeof json !== 'string' || json.length > 16 * 1024 * 1024) throw new Error('Bad export')
    const file = path.join(app.getPath('userData'), 'electron-export.json')
    const tmp = `${file}.${process.pid}.tmp`
    await fsp.writeFile(tmp, json, 'utf8')
    await fsp.rename(tmp, file)
  })

  // The board's "needs you" count, mirrored onto the macOS dock icon (and the
  // Unity launcher on Linux, where supported). 0 clears the badge.
  handle('app:badge', async (count: number) => {
    app.setBadgeCount(Math.max(0, Math.floor(count) || 0))
  })

  // Upload local files/folders into `destDir` on the project host. `sourcePaths`
  // comes from a drag-drop (paths already chosen); when absent, a native open
  // dialog collects them. Existing files with the same name are overwritten.
  // Progress streams on the fs:progress channel; the return value reports the
  // count so the renderer can toast (0 on cancel).
  handle('fs:upload', async (wsId: string, destDir: string, sourcePaths?: string[]) => {
    const provider = requireProvider(wsId)
    let sources = sourcePaths
    if (!sources || sources.length === 0) {
      const win = getWindow()
      if (!win) throw new Error('No window')
      const result = await dialog.showOpenDialog(win, {
        title: 'Upload',
        buttonLabel: 'Upload',
        properties: ['openFile', 'multiSelections']
      })
      if (result.canceled || result.filePaths.length === 0) return { uploaded: 0 }
      sources = result.filePaths
    }

    // Pre-scan for a byte total so the indicator can show a percentage. Sources
    // are always local (dragged/picked on this machine), so the walk is cheap.
    let total = 0
    const stats = await Promise.all(sources.map((s) => fsp.stat(s)))
    for (let i = 0; i < sources.length; i++) {
      total += stats[i].isDirectory() ? await localTreeSize(sources[i]) : stats[i].size
    }

    const transfer = beginTransfer(getWindow(), 'upload', uploadLabel(sources), total)
    try {
      for (let i = 0; i < sources.length; i++) {
        const dest = joinRemote(destDir, path.basename(sources[i]))
        if (stats[i].isDirectory()) {
          await provider.uploadDir(sources[i], dest, transfer.advance)
        } else {
          await provider.uploadFile(sources[i], dest, transfer.advance)
        }
      }
    } finally {
      transfer.end()
    }
    return { uploaded: sources.length }
  })

  // Download a project file/folder to the local machine (chosen via a native save
  // dialog for files, or a directory picker for folders). Progress streams on the
  // fs:progress channel. Returns the saved local path, or saved: false on cancel.
  handle('fs:download', async (wsId: string, srcPath: string, kind: 'file' | 'dir') => {
    const win = getWindow()
    if (!win) throw new Error('No window')
    const provider = requireProvider(wsId)
    const name = srcPath.split('/').pop() || srcPath

    let dest: string
    let total = 0
    if (kind === 'dir') {
      const result = await dialog.showOpenDialog(win, {
        title: 'Download Folder',
        buttonLabel: 'Download Here',
        properties: ['openDirectory', 'createDirectory']
      })
      if (result.canceled || result.filePaths.length === 0) return { saved: false }
      dest = path.join(result.filePaths[0], name)
    } else {
      const result = await dialog.showSaveDialog(win, {
        title: 'Download File',
        buttonLabel: 'Download',
        defaultPath: name
      })
      if (result.canceled || !result.filePath) return { saved: false }
      dest = result.filePath
      total = await provider.mediaFileSize(srcPath).catch(() => 0)
    }

    const transfer = beginTransfer(getWindow(), 'download', name, total)
    try {
      if (kind === 'dir') {
        await provider.downloadDir(srcPath, dest, transfer.advance)
      } else {
        await provider.downloadFile(srcPath, dest, transfer.advance)
      }
    } finally {
      transfer.end()
    }
    return { saved: true, path: dest }
  })

  // Native OS notification for a background session state change (turn finished
  // / waiting for input). Clicking it brings the window forward and tells the
  // renderer which session to surface.
  //
  // Dismissal is deliberately not left to the single notification's click event:
  // on Linux/GNOME that event is flaky and close() can race the notification
  // daemon, so a click sometimes leaves the banner on screen. Instead every
  // outstanding notification is tracked and cleared together on any click and,
  // more reliably, whenever the window regains focus (dismissAllNotifications,
  // wired to the window's 'focus' event) — returning to the app is the real
  // signal that these are no longer needed.
  handle('app:notify', async (opts: { sid: string; title: string; body: string }) => {
    if (!Notification.isSupported()) return
    const notification = new Notification({ title: opts.title, body: opts.body })
    activeNotifications.add(notification)
    notification.on('close', () => activeNotifications.delete(notification))
    notification.on('click', () => {
      dismissAllNotifications()
      const win = getWindow()
      if (!win) return
      if (win.isMinimized()) win.restore()
      win.show()
      win.focus()
      win.webContents.send('app:notification-activate', opts.sid)
    })
    notification.show()
  })

  // Session links: list installed browsers, and open a link in a chosen one.
  handle('links:listBrowsers', async () => listBrowsers())
  handle('links:openIn', async (url: string, browserId: string) => {
    await openInBrowser(url, browserId)
  })
  // Open a link in the system browser, forced into a fresh window (single tab).
  handle('links:openWindow', async (url: string) => {
    await openInWindow(url)
  })

  handle('window:control', async (action: 'minimize' | 'maximize' | 'close') => {
    const win = getWindow()
    if (!win) return false
    if (action === 'minimize') {
      win.minimize()
    } else if (action === 'close') {
      win.close()
    } else {
      win.isMaximized() ? win.unmaximize() : win.maximize()
    }
    return win.isMaximized()
  })

  // Local engine host is always available; ensure it's wired at startup so
  // local sessions appear even before a folder is opened.
  hub.ensureHost(LOCAL_HOST_KEY)
}

// Join a project-host directory and a name with a POSIX separator. Project paths
// use '/' for both local (the app runs on Linux) and SSH providers, and each
// provider confines the result to its root before touching the filesystem.
function joinRemote(dir: string, name: string): string {
  return `${dir.replace(/\/+$/, '')}/${name}`
}

// A live transfer, pushed to the renderer's status-bar indicator over the
// fs:progress channel: one 'start', throttled cumulative 'progress' updates, and
// one 'end' (in the caller's finally, so cancels/errors always clear the UI).
let transferSeq = 0
function beginTransfer(
  win: BrowserWindow | null,
  kind: 'upload' | 'download',
  name: string,
  total: number
): { advance: (delta: number) => void; end: () => void } {
  const id = `xfer-${++transferSeq}`
  const send = (payload: object) => win?.webContents.send('fs:progress', payload)
  send({ id, phase: 'start', kind, name, total })
  let transferred = 0
  let lastSent = 0
  return {
    advance(delta: number) {
      transferred += delta
      const now = Date.now()
      // Throttle to ~12/s: fastPut/stream steps fire far more often than the UI
      // needs, and each is an IPC hop.
      if (now - lastSent >= 80) {
        lastSent = now
        send({ id, phase: 'progress', transferred })
      }
    },
    end() {
      send({ id, phase: 'end' })
    }
  }
}

// Total byte size of a local file/dir tree, for the upload progress total.
async function localTreeSize(p: string): Promise<number> {
  const stat = await fsp.stat(p)
  if (!stat.isDirectory()) return stat.size
  const entries = await fsp.readdir(p, { withFileTypes: true })
  let sum = 0
  for (const e of entries) {
    if (e.isDirectory() || e.isFile()) sum += await localTreeSize(path.join(p, e.name))
  }
  return sum
}

// Label for an upload transfer: the single item's name, or "N items".
function uploadLabel(sources: string[]): string {
  return sources.length === 1 ? path.basename(sources[0]) : `${sources.length} items`
}

export function disposeProvider(): void {
  providers.clear()
  endSshHosts()
}
