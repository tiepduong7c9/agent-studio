// The open project providers, keyed by workspace id. Several projects can be
// open at once — a local folder and one or more SSH remotes — and file/git IPC
// calls and studio-media:// requests carry the workspace id to reach the right
// one. No electron/ssh imports, so scripts/check-provider-registry.mjs can run
// it under plain Node with fake providers.
//
// SSH folders outlive their connection. A reconnect replaces a host's ssh
// connection, and the providers rooted on the old one go with it — but the
// renderer still holds those workspaces (open projects, and the folders it
// follows for sessions: an agent's home, a task's worktree). So the registry
// remembers every SSH folder until it's closed or its host is disconnected on
// purpose, and re-roots it on the host's current connection the next time it's
// asked for. Without that, every file read, git call and chat image for those
// workspaces failed with "Project is not open" after a dropped connection.

export interface RegisteredProvider {
  readonly info: { id: string; kind: string; host?: string; rootPath: string }
  dispose(): void
}

export class ProviderRegistry<P extends RegisteredProvider> {
  private readonly open = new Map<string, P>()
  private readonly sshRoots = new Map<string, { host: string; rootPath: string }>()
  private readonly reroot: (host: string, rootPath: string) => P | undefined

  /**
   * `reroot` roots a provider at `rootPath` on `host`'s current connection
   * (undefined when the host isn't connected). It must give the provider the
   * same workspace id, which workspaceId() does for the same host and root.
   */
  constructor(reroot: (host: string, rootPath: string) => P | undefined) {
    this.reroot = reroot
  }

  /** Registers a provider; re-opening the same folder returns the existing one. */
  add(provider: P): P {
    const id = provider.info.id
    const existing = this.open.get(id)
    if (existing) {
      provider.dispose()
      return existing
    }
    this.open.set(id, provider)
    if (provider.info.kind === 'ssh' && provider.info.host) {
      this.sshRoots.set(id, { host: provider.info.host, rootPath: provider.info.rootPath })
    }
    return provider
  }

  /**
   * The provider for a workspace: the open one, or for an SSH folder whose
   * provider went with a dropped connection, a new one rooted at the same folder
   * (same id, same root, same confinement). Undefined when the folder isn't
   * open or its host isn't connected.
   */
  get(wsId: string): P | undefined {
    const open = this.open.get(wsId)
    if (open) return open
    const root = this.sshRoots.get(wsId)
    if (!root) return undefined
    const revived = this.reroot(root.host, root.rootPath)
    if (!revived || revived.info.id !== wsId) {
      revived?.dispose()
      return undefined
    }
    this.open.set(wsId, revived)
    return revived
  }

  /** The provider whose workspace id satisfies `match` (open or re-rootable). */
  find(match: (wsId: string) => boolean): P | undefined {
    for (const [id, p] of this.open) if (match(id)) return p
    for (const id of this.sshRoots.keys()) if (match(id)) return this.get(id)
    return undefined
  }

  /** Closes one workspace for good. */
  close(wsId: string): void {
    this.sshRoots.delete(wsId)
    const provider = this.open.get(wsId)
    if (!provider) return
    this.open.delete(wsId)
    provider.dispose()
  }

  /**
   * Drops the providers rooted on an SSH host whose connection is going away.
   * `keepFolders` (a reconnect, or a failed connect) remembers the folders so
   * they're re-rooted on the next connection; an explicit disconnect forgets
   * them, as the renderer drops them too.
   */
  dropHost(host: string, { keepFolders = false }: { keepFolders?: boolean } = {}): void {
    if (!keepFolders) {
      for (const [id, root] of [...this.sshRoots]) if (root.host === host) this.sshRoots.delete(id)
    }
    for (const [id, p] of [...this.open]) {
      if (p.info.kind === 'ssh' && p.info.host === host) {
        this.open.delete(id)
        p.dispose()
      }
    }
  }

  /** Disposes everything (app shutdown). */
  clear(): void {
    for (const provider of this.open.values()) provider.dispose()
    this.open.clear()
    this.sshRoots.clear()
  }
}
