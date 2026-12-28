import { contextBridge, ipcRenderer, webUtils } from 'electron'
import type {
  AgentImportOptions,
  AgentImportStage,
  AgentInfo,
  AgentSettings,
  ClaudeAccount,
  AcpConversation,
  AcpEventPayload,
  AcpSnapshot,
  AcpUsageDetail,
  ProjectConversations,
  SessionMeta,
  SkillFiles,
  SkillRef,
  SkillScope,
  SkillsListing
} from '../shared/acp'
import type {
  BrowserChoice,
  FileEntry,
  GitBranches,
  GitFileChange,
  GitLog,
  GitStatus,
  GitWorktreeInfo,
  ProjectInfo,
  RemoteDirListing,
  Result,
  SshConnection,
  SshConnectOptions,
  TransferProgress
} from '../shared/types'

const api = {
  /** Folder to open automatically on launch (STUDIO_OPEN_PATH) */
  initialProjectPath: process.env.STUDIO_OPEN_PATH || null,
  /** Dev aid: render sample sessions (STUDIO_DEMO_SESSIONS=1) */
  demoSessions: process.env.STUDIO_DEMO_SESSIONS === '1',
  openLocalProject: (): Promise<Result<ProjectInfo | null>> =>
    ipcRenderer.invoke('project:openLocal'),
  openLocalPath: (dirPath: string): Promise<Result<ProjectInfo>> =>
    ipcRenderer.invoke('project:openLocalPath', dirPath),
  /** Root a provider at a session's cwd (without opening it as a workspace) so
   *  the file/git panels can follow the selected session's directory. */
  ensureProjectForSession: (cwd: string, host: string | null): Promise<Result<ProjectInfo>> =>
    ipcRenderer.invoke('project:ensureForSession', cwd, host),
  connectSsh: (opts: SshConnectOptions): Promise<Result<SshConnection>> =>
    ipcRenderer.invoke('project:connectSsh', opts),
  sshListDir: (host: string, dirPath: string): Promise<Result<RemoteDirListing>> =>
    ipcRenderer.invoke('ssh:listDir', host, dirPath),
  sshMakeDir: (host: string, parentPath: string, name: string): Promise<Result<string>> =>
    ipcRenderer.invoke('ssh:makeDir', host, parentPath, name),
  sshOpenRemote: (host: string, dirPath: string): Promise<Result<ProjectInfo>> =>
    ipcRenderer.invoke('ssh:openRemote', host, dirPath),
  sshDisconnect: (host: string): Promise<Result<void>> =>
    ipcRenderer.invoke('ssh:disconnect', host),
  /** Reconnect all remembered SSH hosts; resolves with every remembered host and
   *  whether it came back up (unreachable ones are still reported so the sidebar
   *  can surface them as disconnected). Called once on startup. */
  reconnectSavedHosts: (): Promise<Result<{ host: string; connected: boolean }[]>> =>
    ipcRenderer.invoke('ssh:reconnectSaved'),
  /** Reconnect a single remembered host (the sidebar's Reconnect action on a
   *  disconnected host); resolves with the host key on success. */
  reconnectSsh: (host: string): Promise<Result<string>> =>
    ipcRenderer.invoke('ssh:reconnect', host),
  // File/git calls carry the workspace id so the main process routes them to the
  // right provider (a local folder and several ssh remotes can be open at once).
  closeProject: (wsId: string): Promise<Result<void>> => ipcRenderer.invoke('project:close', wsId),
  readDir: (wsId: string, dirPath: string): Promise<Result<FileEntry[]>> =>
    ipcRenderer.invoke('fs:readDir', wsId, dirPath),
  listFiles: (wsId: string): Promise<Result<string[]>> =>
    ipcRenderer.invoke('fs:listFiles', wsId),
  readFile: (wsId: string, filePath: string): Promise<Result<string>> =>
    ipcRenderer.invoke('fs:readFile', wsId, filePath),
  /** Overwrite (or create) a text file with `content`. Backs saving an edited file. */
  writeFile: (wsId: string, filePath: string, content: string): Promise<Result<void>> =>
    ipcRenderer.invoke('fs:writeFile', wsId, filePath, content),
  readFileBase64: (wsId: string, filePath: string): Promise<Result<string>> =>
    ipcRenderer.invoke('fs:readFileBase64', wsId, filePath),
  gitStatus: (wsId: string): Promise<Result<GitStatus>> => ipcRenderer.invoke('git:status', wsId),
  /** The project's `origin` (or first) git remote URL, or null when it isn't a
   *  repo / has no remote. Backs surfacing the repository in the session links. */
  gitRemoteUrl: (wsId: string): Promise<Result<string | null>> =>
    ipcRenderer.invoke('git:remoteUrl', wsId),
  gitShowHead: (wsId: string, relPath: string): Promise<Result<string | null>> =>
    ipcRenderer.invoke('git:showHead', wsId, relPath),
  gitLog: (wsId: string, limit?: number, allBranches?: boolean): Promise<Result<GitLog>> =>
    ipcRenderer.invoke('git:log', wsId, limit, allBranches),
  /** Discard local changes for the given files, reverting each to its HEAD state
   *  (untracked/new files are deleted). Irreversible. */
  gitDiscard: (wsId: string, changes: GitFileChange[]): Promise<Result<void>> =>
    ipcRenderer.invoke('git:discard', wsId, changes),
  /** Local and remote-tracking branches, for the branch switcher. */
  gitBranches: (wsId: string): Promise<Result<GitBranches>> =>
    ipcRenderer.invoke('git:branches', wsId),
  /** Branch + worktree identity of a session's cwd on `host` (null = local).
   *  Null when the folder isn't a git repo or its host isn't connected. */
  gitWorktreeInfo: (cwd: string, host: string | null): Promise<Result<GitWorktreeInfo | null>> =>
    ipcRenderer.invoke('git:worktreeInfo', cwd, host),
  /** Switch to `branch`; `discardLocal` forces past uncommitted tracked changes. */
  gitCheckout: (wsId: string, branch: string, discardLocal: boolean): Promise<Result<void>> =>
    ipcRenderer.invoke('git:checkout', wsId, branch, discardLocal),
  /** Pull the current branch (fast-forward), or hard-reset to upstream when
   *  `discardLocal` is set. Resolves with a short summary of what happened. */
  gitPull: (wsId: string, discardLocal: boolean): Promise<Result<string>> =>
    ipcRenderer.invoke('git:pull', wsId, discardLocal),
  createFile: (wsId: string, filePath: string): Promise<Result<void>> =>
    ipcRenderer.invoke('fs:createFile', wsId, filePath),
  createDir: (wsId: string, dirPath: string): Promise<Result<void>> =>
    ipcRenderer.invoke('fs:createDir', wsId, dirPath),
  renamePath: (wsId: string, oldPath: string, newPath: string): Promise<Result<void>> =>
    ipcRenderer.invoke('fs:rename', wsId, oldPath, newPath),
  deletePath: (wsId: string, entryPath: string): Promise<Result<void>> =>
    ipcRenderer.invoke('fs:delete', wsId, entryPath),
  revealInFileManager: (entryPath: string): Promise<Result<void>> =>
    ipcRenderer.invoke('app:reveal', entryPath),
  /** The app's version string (from the packaged app's package.json). */
  getVersion: (): Promise<Result<string>> => ipcRenderer.invoke('app:version'),
  /** Write <userData>/electron-export.json (the renderer's persisted view
   *  state, for the Rust app; docs/rewrite/ELECTRON-DATA.md). */
  writeElectronExport: (json: string): Promise<Result<void>> => ipcRenderer.invoke('app:writeElectronExport', json),
  /** Upload files/folders into `destDir` on the project host. With `sourcePaths`
   *  (from a drag-drop) it uploads those directly; otherwise a native picker
   *  collects them. Resolves with how many top-level items were uploaded. */
  uploadFiles: (
    wsId: string,
    destDir: string,
    sourcePaths?: string[]
  ): Promise<Result<{ uploaded: number }>> =>
    ipcRenderer.invoke('fs:upload', wsId, destDir, sourcePaths),
  /** Download a project file/folder to a local path chosen via a native dialog.
   *  Resolves with the saved path, or saved:false on cancel. */
  downloadPath: (
    wsId: string,
    srcPath: string,
    kind: 'file' | 'dir'
  ): Promise<Result<{ saved: boolean; path?: string }>> =>
    ipcRenderer.invoke('fs:download', wsId, srcPath, kind),
  /** Resolve the absolute filesystem path of a dropped File (Electron's
   *  File.path replacement), for uploading OS drag-drops. '' if not path-backed. */
  getPathForFile: (file: File): string => webUtils.getPathForFile(file),
  /** Subscribe to upload/download progress. Returns an unsubscribe fn. */
  onTransferProgress: (cb: (p: TransferProgress) => void): (() => void) => {
    const h = (_e: unknown, p: TransferProgress) => cb(p)
    ipcRenderer.on('fs:progress', h)
    return () => ipcRenderer.removeListener('fs:progress', h)
  },
  /** Set the app icon's badge count (macOS dock); 0 clears it. */
  setBadgeCount: (count: number): Promise<Result<void>> => ipcRenderer.invoke('app:badge', count),
  /** Fire a native OS notification for a background session state change. */
  notify: (opts: { sid: string; title: string; body: string }): Promise<Result<void>> =>
    ipcRenderer.invoke('app:notify', opts),
  /** A notification was clicked; carries the session id to surface. Returns an
   *  unsubscribe fn. */
  onNotificationActivate: (cb: (sid: string) => void): (() => void) => {
    const h = (_e: unknown, sid: string) => cb(sid)
    ipcRenderer.on('app:notification-activate', h)
    return () => ipcRenderer.removeListener('app:notification-activate', h)
  },
  /** A link in the HTML preview points at another project file; open it in the
   *  file viewer. Returns an unsubscribe fn. */
  onPreviewOpenFile: (cb: (target: { wsId: string; path: string }) => void): (() => void) => {
    const h = (_e: unknown, target: { wsId: string; path: string }) => cb(target)
    ipcRenderer.on('preview:open-file', h)
    return () => ipcRenderer.removeListener('preview:open-file', h)
  },
  windowControl: (action: 'minimize' | 'maximize' | 'close'): Promise<Result<boolean>> =>
    ipcRenderer.invoke('window:control', action),

  // Skills: manage Claude Code skills across the app-owned library and every
  // connected host/project. Like the acp calls these reject on error (no Result
  // envelope) — the renderer store handles failures.
  skills: {
    /** The managed collection (the app-owned library plus skills pending
     *  approval). Cheap local read. */
    list: (): Promise<SkillsListing> => ipcRenderer.invoke('skills:list'),
    /** Scan connected hosts and stage newly-discovered skills for approval.
     *  Returns the refreshed listing plus hosts that couldn't be scanned. */
    scan: (): Promise<SkillsListing> => ipcRenderer.invoke('skills:scan'),
    /** Approve a pending (scanned) skill into the library. */
    approve: (arg: { dir: string }): Promise<SkillRef> => ipcRenderer.invoke('skills:approve', arg),
    /** Reject a pending (scanned) skill; a later scan won't stage it again. */
    reject: (arg: { dir: string }): Promise<void> => ipcRenderer.invoke('skills:reject', arg),
    /** A single skill's files (SKILL.md + resources) for the viewer/editor. */
    read: (arg: { host: string | null; scope: SkillScope; dir: string }): Promise<SkillFiles> =>
      ipcRenderer.invoke('skills:read', arg),
    /** Create a new, empty skill in the app-owned library. */
    create: (arg: { name: string; description?: string }): Promise<SkillRef> =>
      ipcRenderer.invoke('skills:create', arg),
    /** Overwrite one text file within a library skill (inline editor Save). */
    writeFile: (arg: { dir: string; rel: string; content: string }): Promise<void> =>
      ipcRenderer.invoke('skills:writeFile', arg),
    /** Permanently delete a library skill. */
    remove: (arg: { dir: string }): Promise<void> => ipcRenderer.invoke('skills:delete', arg),
    /** Copy a skill (any source) into the library under `name` — Add to Library
     *  / Duplicate. */
    import: (arg: {
      host: string | null
      scope: SkillScope
      dir: string
      name: string
      /** Start the copy in the active set (a duplicate inherits its source's). */
      active?: boolean
    }): Promise<SkillRef> => ipcRenderer.invoke('skills:import', arg),
    /** Mark a library skill active — i.e. part of the curated set the session
     *  Skills tab offers for injection. */
    setActive: (arg: { dir: string; active: boolean }): Promise<void> =>
      ipcRenderer.invoke('skills:setActive', arg),
    /** Skills available to a project/session: the host's personal skills plus the
     *  project-level skills under `cwd`. Backs the right panel's Skills tab. */
    forProject: (arg: { host: string | null; cwd: string }): Promise<SkillRef[]> =>
      ipcRenderer.invoke('skills:forProject', arg),
    /** Open the app-owned library folder in the OS file manager (creating it if
     *  it doesn't exist yet). `dir` opens one skill's folder instead. */
    revealLibrary: (dir?: string): Promise<void> =>
      ipcRenderer.invoke('skills:revealLibrary', dir),
    /** Inject a library skill (`sourceDir`) into an open project's .claude/skills.
     *  Result-wrapped (routed through the workspace provider). */
    inject: (wsId: string, sourceDir: string): Promise<Result<{ name: string }>> =>
      ipcRenderer.invoke('skills:inject', wsId, sourceDir)
  },

  // Session links: enumerate the browsers installed on the host, and open a URL
  // in a chosen one (or the system default). Opening in-app is handled entirely
  // in the renderer via a <webview> tab; these only cover the external browsers.
  links: {
    listBrowsers: (): Promise<Result<BrowserChoice[]>> => ipcRenderer.invoke('links:listBrowsers'),
    openIn: (url: string, browserId: string): Promise<Result<void>> =>
      ipcRenderer.invoke('links:openIn', url, browserId),
    /** Open a link in a standalone app-owned browser window (separate OS window). */
    openInWindow: (url: string): Promise<Result<void>> =>
      ipcRenderer.invoke('links:openWindow', url)
  },

  // Integrated terminal: a PTY per tab, living in the main process. create()
  // spawns it (local child or ssh channel); input/resize/kill drive it; output
  // and exit are pushed back on the terminal:data / terminal:exit channels.
  terminal: {
    create: (opts: {
      cwd: string
      host: string | null
      cols: number
      rows: number
    }): Promise<Result<{ id: string }>> => ipcRenderer.invoke('terminal:create', opts),
    input: (id: string, data: string): void => ipcRenderer.send('terminal:input', id, data),
    resize: (id: string, cols: number, rows: number): void =>
      ipcRenderer.send('terminal:resize', id, cols, rows),
    kill: (id: string): void => ipcRenderer.send('terminal:kill', id),
    /** Pop the native right-click menu; resolves with the action the user picked. */
    contextMenu: (opts: {
      hasSelection: boolean
    }): Promise<'copy' | 'paste' | 'selectAll' | null> =>
      ipcRenderer.invoke('terminal:contextMenu', opts),
    /** Subscribe to a terminal's output; returns an unsubscribe fn. */
    onData: (cb: (payload: { id: string; data: string }) => void): (() => void) => {
      const h = (_e: unknown, payload: { id: string; data: string }) => cb(payload)
      ipcRenderer.on('terminal:data', h)
      return () => ipcRenderer.removeListener('terminal:data', h)
    },
    /** Subscribe to terminal exits; returns an unsubscribe fn. */
    onExit: (cb: (payload: { id: string; exitCode: number }) => void): (() => void) => {
      const h = (_e: unknown, payload: { id: string; exitCode: number }) => cb(payload)
      ipcRenderer.on('terminal:exit', h)
      return () => ipcRenderer.removeListener('terminal:exit', h)
    }
  },

  // ACP agent sessions, driven by the engine daemon. Unlike the file/git calls
  // above these reject on error (no Result envelope) to keep the ported ACP
  // store close to its original.
  /** Persistent agents, one home folder each, on any connected host. */
  agents: {
    /** Every connected host's agents, host-decorated. */
    list: (): Promise<AgentInfo[]> => ipcRenderer.invoke('agents:list'),
    /** Creates an agent and its front chat, which opens with the setup interview. */
    create: (opts: {
      host?: string | null
      name: string
      role?: string
      allowedFolders?: string[]
      allowGh?: boolean
      accountId?: string | null
    }): Promise<{ agent: AgentInfo; session: SessionMeta }> => ipcRenderer.invoke('agents:create', opts),
    /** Updates its settings; its idle sessions restart to pick them up. */
    update: (host: string | null, id: string, settings: AgentSettings): Promise<AgentInfo> =>
      ipcRenderer.invoke('agents:update', { host, id, settings }),
    /** Claude accounts on a host (null = this machine) that agents can run on. */
    accounts: {
      list: (host: string | null): Promise<ClaudeAccount[]> => ipcRenderer.invoke('accounts:list', host),
      create: (host: string | null, name: string): Promise<ClaudeAccount> =>
        ipcRenderer.invoke('accounts:create', { host, name }),
      remove: (host: string | null, id: string): Promise<boolean> => ipcRenderer.invoke('accounts:remove', { host, id }),
      /** The shell command that signs it in, to run in a terminal on its host. */
      loginCommand: (host: string | null, id: string): Promise<string> =>
        ipcRenderer.invoke('accounts:loginCommand', { host, id })
    },
    /** Pick a folder on this machine (null = cancelled). */
    pickFolder: (): Promise<string | null> => ipcRenderer.invoke('agents:pickFolder'),
    /** The agent's front chat, starting a new one if it has none. */
    open: (host: string | null, id: string): Promise<SessionMeta> => ipcRenderer.invoke('agents:open', { host, id }),
    /** Ends its sessions and moves its home to the host's agents/.trash. */
    remove: (host: string | null, id: string): Promise<boolean> => ipcRenderer.invoke('agents:delete', { host, id }),
    /** Moving agents between hosts: export to a file, import a file, copy. */
    transfer: {
      /** Asks where to save, then writes its archive there (null = cancelled). */
      exportToFile: (opts: {
        host: string | null
        id: string
        name: string
        includeHistory: boolean
        app?: Record<string, unknown> | null
      }): Promise<{ path: string; size: number; skipped: string[] } | null> => ipcRenderer.invoke('agents:export', opts),
      /** Pick an archive file to import (null = cancelled). */
      pickFile: (): Promise<{ sourceId: string; fileName: string } | null> => ipcRenderer.invoke('agents:importPick'),
      /** Export the agent from its host into a temp source, for Copy to host. */
      fromAgent: (host: string | null, id: string, app?: Record<string, unknown> | null): Promise<{ sourceId: string }> =>
        ipcRenderer.invoke('agents:copySource', { host, id, app }),
      /** Upload a source to a host and preview the import there. */
      stage: (sourceId: string, host: string | null): Promise<AgentImportStage & { token: string }> =>
        ipcRenderer.invoke('agents:stageImport', { sourceId, host }),
      /** Import the source staged on `host` as a new agent there. */
      commit: (sourceId: string, host: string | null, options: AgentImportOptions): Promise<AgentInfo> =>
        ipcRenderer.invoke('agents:importCommit', { sourceId, host, options }),
      /** Drop a source (and its staged copies, and a Copy's temp file). */
      discard: (sourceId: string): Promise<void> => ipcRenderer.invoke('agents:discardSource', sourceId)
    }
  },
  acp: {
    listSessions: (): Promise<SessionMeta[]> => ipcRenderer.invoke('acp:list'),
    /** All projects + their conversations across every connected host. */
    listProjects: (): Promise<ProjectConversations[]> => ipcRenderer.invoke('acp:listProjects'),
    /** Account + subscription usage for a host (null/undefined = local engine)
     *  and one of its Claude accounts (null/undefined = the host user's own). */
    getUsage: (host?: string | null, accountId?: string | null): Promise<AcpUsageDetail> =>
      ipcRenderer.invoke('acp:getUsage', host ?? null, accountId ?? null),
    createSession: (cwd: string, host?: string | null, name?: string): Promise<SessionMeta> =>
      ipcRenderer.invoke('acp:create', { cwd, host, name }),
    /** Start receiving this session's events and get its replay snapshot. */
    attach: (sid: string): Promise<AcpSnapshot | null> => ipcRenderer.invoke('acp:attach', sid),
    detach: (sid: string): Promise<void> => ipcRenderer.invoke('acp:detach', sid),
    prompt: (sid: string, blocks: any[]): Promise<void> =>
      ipcRenderer.invoke('acp:prompt', { sid, blocks }),
    cancel: (sid: string): Promise<void> => ipcRenderer.invoke('acp:cancel', sid),
    permissionResponse: (sid: string, requestId: string, optionId: string | null): Promise<void> =>
      ipcRenderer.invoke('acp:permissionResponse', { sid, requestId, optionId }),
    elicitationResponse: (sid: string, requestId: string, response: unknown): Promise<void> =>
      ipcRenderer.invoke('acp:elicitationResponse', { sid, requestId, response }),
    setMode: (sid: string, modeId: string): Promise<void> =>
      ipcRenderer.invoke('acp:setMode', { sid, modeId }),
    setModel: (sid: string, modelId: string): Promise<void> =>
      ipcRenderer.invoke('acp:setModel', { sid, modelId }),
    setEffort: (sid: string, effortId: string): Promise<void> =>
      ipcRenderer.invoke('acp:setEffort', { sid, effortId }),
    listConversations: (sid: string): Promise<AcpConversation[]> =>
      ipcRenderer.invoke('acp:listConversations', sid),
    newConversation: (sid: string): Promise<void> => ipcRenderer.invoke('acp:newConversation', sid),
    resumeConversation: (sid: string, sessionId: string): Promise<void> =>
      ipcRenderer.invoke('acp:resumeConversation', { sid, sessionId }),
    rename: (sid: string, name: string): Promise<SessionMeta | null> =>
      ipcRenderer.invoke('acp:rename', { sid, name }),
    /** Ask Claude to recap the conversation into a fresh title (out-of-band). */
    regenerateTitle: (sid: string): Promise<SessionMeta | null> =>
      ipcRenderer.invoke('acp:regenerateTitle', sid),
    kill: (sid: string): Promise<boolean> => ipcRenderer.invoke('acp:kill', sid),
    /** Restart the session's adapter to pick up host-side config changes (e.g.
     *  newly-added MCP servers), reloading the prior conversation. */
    restart: (sid: string): Promise<boolean> => ipcRenderer.invoke('acp:restart', sid),
    /** Make a local session the controller — the one session given the
     *  agent-studio MCP tools — or clear the role with null. */
    setController: (sid: string | null): Promise<void> => ipcRenderer.invoke('acp:setController', sid),
    /** Subscribe to per-session thread events; returns an unsubscribe fn. */
    onEvent: (cb: (payload: AcpEventPayload) => void): (() => void) => {
      const h = (_e: unknown, payload: AcpEventPayload) => cb(payload)
      ipcRenderer.on('acp:event', h)
      return () => ipcRenderer.removeListener('acp:event', h)
    },
    /** Subscribe to session-list changes; returns an unsubscribe fn. */
    onSessions: (cb: (sessions: SessionMeta[]) => void): (() => void) => {
      const h = (_e: unknown, list: SessionMeta[]) => cb(list)
      ipcRenderer.on('acp:sessions', h)
      return () => ipcRenderer.removeListener('acp:sessions', h)
    },
    /** Fresh snapshot pushed after a reconnect, to re-sync an attached session. */
    onResync: (cb: (payload: { sid: string; snapshot: AcpSnapshot }) => void): (() => void) => {
      const h = (_e: unknown, payload: { sid: string; snapshot: AcpSnapshot }) => cb(payload)
      ipcRenderer.on('acp:resync', h)
      return () => ipcRenderer.removeListener('acp:resync', h)
    },
    /** Engine connection status. connected=false while recovering; permanent=true
     *  once reconnection has been given up (e.g. the SSH connection itself died). */
    onEngineStatus: (cb: (status: { hostKey: string; connected: boolean; permanent?: boolean }) => void): (() => void) => {
      const h = (_e: unknown, status: { hostKey: string; connected: boolean; permanent?: boolean }) => cb(status)
      ipcRenderer.on('acp:engine-status', h)
      return () => ipcRenderer.removeListener('acp:engine-status', h)
    }
  }
}

export type StudioApi = typeof api

contextBridge.exposeInMainWorld('studio', api)
