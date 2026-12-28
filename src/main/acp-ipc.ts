import { app, BrowserWindow, dialog, ipcMain, shell } from 'electron'
import { randomUUID } from 'crypto'
import { promises as fsp } from 'fs'
import * as os from 'os'
import * as path from 'path'
import type {
  AgentImportOptions,
  AgentImportStage,
  AgentInfo,
  AgentSettings,
  ClaudeAccount,
  Disposable,
  ProjectConversations,
  SessionMeta,
  SkillFiles,
  SkillRef,
  SkillScope,
  SkillsListing
} from '../shared/acp'
import {
  getEngine,
  invalidateEngine,
  knownHostKeys,
  LOCAL_HOST_KEY,
  type Engine
} from './engine'
import { createStudioTools } from './studio-tools'
import {
  addCollectedKeys,
  approvePendingSkill,
  createLibrarySkill,
  deleteLibrarySkill,
  getCollectedKeys,
  importIntoLibrary,
  libraryHasSkill,
  libraryRoot,
  listLibrarySkills,
  listPendingSkills,
  readLibrarySkill,
  readPendingSkill,
  rejectPendingSkill,
  setSkillActive,
  stagePendingSkill,
  writeLibraryFile
} from './skills-library'

// Bridges the renderer's window.studio.acp calls to the engines' sessionManager
// channels. Several hosts can be connected at once — the local daemon plus one
// or more SSH remotes — so this maintains a per-host connection, aggregates
// every host's session list into one host-tagged list for the renderer, routes
// session-scoped calls to the owning host, and transparently recovers each
// host's transport from a drop (SSH blip, daemon restart) with backoff.

export interface AcpHub {
  dispose(): void
  /** Connect + wire a host's engine so its sessions surface (called on open). */
  ensureHost(hostKey: string): void
  /** Like ensureHost, but awaitable: resolves once the engine is connected
   *  (provisioning the remote daemon), rejects if that fails. */
  ensureHostReady(hostKey: string): Promise<void>
  /** Tear down a host's forwarders (called when its last project closes). */
  releaseHost(hostKey: string): void
}

interface HostConn {
  key: string
  engine: Engine | null
  connecting: Promise<Engine> | null
  /** Per-session event forwarders, keyed by sid. */
  subs: Map<string, Disposable>
  sessionsSub: Disposable | null
  /** Agent-studio MCP calls relayed from this host's sessions. */
  studioSub: Disposable | null
  /** This host's last known session list, host-decorated. */
  sessions: SessionMeta[]
  reconnecting: boolean
}

const MAX_RECONNECT_ATTEMPTS = 10

function hostFromKey(key: string): string | null {
  return key === LOCAL_HOST_KEY ? null : key.slice('ssh:'.length)
}

export function registerAcpIpc(getWindow: () => BrowserWindow | null): AcpHub {
  const send = (channel: string, payload: unknown) => getWindow()?.webContents.send(channel, payload)

  let disposed = false
  const hosts = new Map<string, HostConn>()
  // sid -> owning host key, rebuilt whenever any host's session list changes.
  const sidToHost = new Map<string, string>()

  const forward = (sm: Engine['sm'], sid: string): Disposable =>
    sm.onSessionEvent(sid)((event) => send('acp:event', { sid, event }))

  const decorate = (list: SessionMeta[], key: string): SessionMeta[] => {
    const host = hostFromKey(key)
    return list.map((m) => ({ ...m, host }))
  }

  const mergedList = (): SessionMeta[] => {
    const merged: SessionMeta[] = []
    for (const hc of hosts.values()) merged.push(...hc.sessions)
    return merged
  }

  const rebuildAndBroadcast = (): void => {
    sidToHost.clear()
    for (const hc of hosts.values()) for (const m of hc.sessions) sidToHost.set(m.id, hc.key)
    send('acp:sessions', mergedList())
  }

  const ensureHostConn = (key: string): HostConn => {
    let hc = hosts.get(key)
    if (!hc) {
      hc = { key, engine: null, connecting: null, subs: new Map(), sessionsSub: null, studioSub: null, sessions: [], reconnecting: false }
      hosts.set(key, hc)
    }
    return hc
  }

  // Watch a freshly-connected engine: re-broadcast on its session changes and
  // recover on a transport drop.
  const wire = (hc: HostConn, e: Engine): void => {
    hc.sessionsSub?.dispose()
    hc.sessionsSub = e.sm.onDidChangeSessions((list) => {
      hc.sessions = decorate(list, hc.key)
      rebuildAndBroadcast()
    })
    // A session on this host called an agent-studio MCP tool. Claim it first:
    // another Agent Studio window/machine attached to the same engine may also
    // see the request, and only one of us should act on it.
    hc.studioSub?.dispose()
    hc.studioSub = e.sm.onStudioRequest(async (req) => {
      if (!(await e.sm.studioClaim(req.id).catch(() => false))) return
      const result = await runStudioTool(req)
      await e.sm.studioRespond(req.id, result).catch(() => {})
    })
    const onDrop = () => handleDrop(hc, e)
    e.stream.once('close', onDrop)
    e.stream.once('error', onDrop)
  }

  // Connect a host's engine (idempotent), seed its session list, and re-attach
  // any forwarders (so a reconnect re-syncs attached sessions).
  const connectHost = (hc: HostConn): Promise<Engine> => {
    if (hc.engine) return Promise.resolve(hc.engine)
    if (hc.connecting) return hc.connecting
    const p = (async () => {
      const e = await getEngine(hc.key)
      wire(hc, e)
      hc.engine = e
      hc.sessions = decorate(await e.sm.list().catch(() => []), hc.key)
      for (const sid of [...hc.subs.keys()]) {
        hc.subs.get(sid)?.dispose()
        hc.subs.set(sid, forward(e.sm, sid))
        const snapshot = await e.sm.snapshot(sid).catch(() => null)
        if (snapshot) send('acp:resync', { sid, snapshot })
      }
      rebuildAndBroadcast()
      // Announce the host as connected. Previously only reconnect() emitted this,
      // so a host that connected normally on startup never reported 'connected' —
      // leaving its status undefined and the renderer unable to tell it had
      // finished loading its sessions.
      send('acp:engine-status', { hostKey: hc.key, connected: true })
      return e
    })()
    hc.connecting = p
    p.then(
      () => { hc.connecting = null },
      () => { hc.connecting = null }
    )
    return p
  }

  const ensureAll = async (): Promise<void> => {
    await Promise.all(knownHostKeys().map((k) => connectHost(ensureHostConn(k)).catch(() => {})))
  }

  // Resolve (connecting if needed) the host that owns a session.
  const hcForSid = async (sid: string): Promise<HostConn> => {
    let key = sidToHost.get(sid)
    if (!key) { await ensureAll(); key = sidToHost.get(sid) }
    if (!key) throw new Error(`Unknown session ${sid}`)
    const hc = ensureHostConn(key)
    await connectHost(hc)
    return hc
  }

  const smForSid = async (sid: string): Promise<Engine['sm']> => (await hcForSid(sid)).engine!.sm

  // The agent-studio MCP tools run here, against every connected host.
  const runStudioTool = createStudioTools({
    list: async () => { await ensureAll(); return mergedList() },
    hostKeys: () => [...hosts.values()].filter((hc) => hc.engine).map((hc) => hc.key),
    snapshot: async (sid) => (await smForSid(sid)).snapshot(sid),
    prompt: async (sid, blocks) => { await (await smForSid(sid)).prompt(sid, blocks) },
    cancel: async (sid) => { await (await smForSid(sid)).cancel(sid) },
    create: async (key, cwd, name) => {
      const e = await connectHost(ensureHostConn(key))
      const meta = await e.sm.create({ cwd, name })
      sidToHost.set(meta.id, key)
      return { ...meta, host: hostFromKey(key) }
    },
    watch: async (sid, cb) => {
      const d = (await smForSid(sid)).onSessionEvent(sid)(cb)
      return () => d.dispose()
    }
  })

  const handleDrop = (hc: HostConn, dropped: Engine): void => {
    if (disposed || dropped !== hc.engine) return
    if (!hosts.has(hc.key)) return // host was released
    hc.engine = null
    invalidateEngine(hc.key)
    send('acp:engine-status', { hostKey: hc.key, connected: false })
    void reconnect(hc)
  }

  const reconnect = async (hc: HostConn): Promise<void> => {
    if (hc.reconnecting || disposed) return
    hc.reconnecting = true
    const delays = [500, 1000, 2000, 4000, 8000]
    let recovered = false
    for (let attempt = 0; attempt < MAX_RECONNECT_ATTEMPTS && !disposed; attempt++) {
      const wait = delays[Math.min(attempt, delays.length - 1)] + Math.floor(Math.random() * 400)
      await new Promise((r) => setTimeout(r, wait))
      if (disposed || !hosts.has(hc.key)) { recovered = true; break } // released — abandon quietly
      try {
        await connectHost(hc) // re-forwards subs + pushes resync snapshots
        send('acp:engine-status', { hostKey: hc.key, connected: true })
        recovered = true
        break
      } catch {
        // keep retrying with backoff
      }
    }
    // Give up rather than spin forever — e.g. the SSH connection itself dropped,
    // so the reused ssh2 client can never recover.
    if (!recovered && !disposed && hosts.has(hc.key)) {
      send('acp:engine-status', { hostKey: hc.key, connected: false, permanent: true })
    }
    hc.reconnecting = false
  }

  ipcMain.handle('acp:list', async () => {
    await ensureAll()
    return mergedList()
  })

  // Discover every project + its conversations on every connected host, each
  // decorated with the host it lives on (null = local). Hosts that fail to scan
  // are skipped rather than failing the whole list.
  ipcMain.handle('acp:listProjects', async (): Promise<ProjectConversations[]> => {
    await ensureAll()
    const perHost = await Promise.all(
      [...hosts.values()].map(async (hc) => {
        if (!hc.engine) return [] as ProjectConversations[]
        const host = hostFromKey(hc.key)
        const list = await hc.engine.sm.listProjects().catch(() => [] as ProjectConversations[])
        return list.map((p) => ({ ...p, host }))
      })
    )
    return perHost.flat()
  })

  // The managed collection: the app-owned library plus the skills a Scan has
  // staged for approval. Skills discovered on hosts/projects are staged by an
  // explicit Scan (below), so listing itself is a cheap local read with no host
  // round-trips or writes.
  const localListing = async (unreachable: string[]): Promise<SkillsListing> => {
    const [skills, pending] = await Promise.all([
      listLibrarySkills().catch(() => [] as SkillRef[]),
      listPendingSkills().catch(() => [] as SkillRef[])
    ])
    return { skills, pending, unreachable, root: libraryRoot() }
  }

  ipcMain.handle('skills:list', async (): Promise<SkillsListing> => localListing([]))

  // Read a single skill's files (SKILL.md + resources). Library skills read from
  // the local store; host/project skills read on the owning host's engine.
  const readSkillFiles = async (arg: {
    host: string | null
    scope: SkillScope
    dir: string
  }): Promise<SkillFiles> => {
    if (arg.scope === 'library') return readLibrarySkill(arg.dir)
    if (arg.scope === 'pending') return readPendingSkill(arg.dir)
    const key = arg.host ? `ssh:${arg.host}` : LOCAL_HOST_KEY
    const engine = await connectHost(ensureHostConn(key))
    return engine.sm.readSkill(arg.dir)
  }

  ipcMain.handle('skills:read', async (_e, arg: { host: string | null; scope: SkillScope; dir: string }) =>
    readSkillFiles(arg)
  )

  // Skills available to one project/session on `host`: the host's personal
  // skills (~/.claude/skills) plus the project-level skills under `cwd`. Backs
  // the right panel's per-session Skills tab. `cwd` is passed to the engine so
  // it's scanned even before it has any conversation (a fresh worktree isn't in
  // Claude's project history yet, so it would otherwise be skipped).
  const samePath = (a: string | undefined, b: string) =>
    !!a && a.replace(/[\\/]+$/, '') === b.replace(/[\\/]+$/, '')
  ipcMain.handle(
    'skills:forProject',
    async (_e, arg: { host: string | null; cwd: string }): Promise<SkillRef[]> => {
      const key = arg.host ? `ssh:${arg.host}` : LOCAL_HOST_KEY
      const engine = await connectHost(ensureHostConn(key))
      const host = arg.host ?? null
      const list = await engine.sm.listSkills(arg.cwd)
      return list
        .filter((s) => s.scope === 'host' || (s.scope === 'project' && samePath(s.projectPath, arg.cwd)))
        .map((s) => ({ ...s, host, id: `${host ?? 'local'}:${s.id}` }))
    }
  )

  // Scan every connected host for skills and stage any not-yet-collected ones in
  // the pending area, where they wait for the user to approve them into the
  // library. A per-source ledger means a source is pulled in at most once, so a
  // skill the user rejects (or later deletes from the library) won't reappear,
  // and staged/library copies persist even after the source is removed from its
  // host. Same-name collisions with the library or pending area are treated as
  // already-present (first source wins). Returns the refreshed listing plus
  // hosts that couldn't be scanned.
  ipcMain.handle('skills:scan', async (): Promise<SkillsListing> => {
    await ensureAll()
    const unreachable: string[] = []
    const discovered: SkillRef[] = []
    await Promise.all(
      [...hosts.values()].map(async (hc) => {
        if (!hc.engine) {
          unreachable.push(hc.key)
          return
        }
        const host = hostFromKey(hc.key)
        try {
          const list = await hc.engine.sm.listSkills()
          for (const s of list) discovered.push({ ...s, host, id: `${host ?? 'local'}:${s.id}` })
        } catch {
          unreachable.push(hc.key)
        }
      })
    )

    const collected = await getCollectedKeys()
    const newlyCollected: string[] = []
    for (const s of discovered) {
      if (collected.has(s.id)) continue
      // A same-named skill is already in the library/pending → first source wins; record
      // this one as collected so we don't retry it forever.
      if (await libraryHasSkill(s.name)) {
        newlyCollected.push(s.id)
        continue
      }
      try {
        const files = await readSkillFiles({ host: s.host ?? null, scope: s.scope, dir: s.dir })
        await stagePendingSkill(s.name, files.files, {
          host: s.host ?? null,
          scope: s.scope,
          dir: s.dir,
          projectPath: s.projectPath
        })
        newlyCollected.push(s.id) // only after a successful stage
      } catch {
        // Transient read/import failure (e.g. an SSH drop mid-scan) — leave the
        // source uncollected so a later scan retries it.
      }
    }
    await addCollectedKeys(newlyCollected)

    return localListing(unreachable)
  })

  // Approve a scanned skill: move it from the pending area into the library.
  ipcMain.handle('skills:approve', async (_e, arg: { dir: string }) => approvePendingSkill(arg.dir))

  // Reject a scanned skill: discard it (a later scan won't stage it again).
  ipcMain.handle('skills:reject', async (_e, arg: { dir: string }) => {
    await rejectPendingSkill(arg.dir)
  })

  // Open the library folder in the OS file manager. The store isn't created
  // until something is written to it, so make it first — otherwise the very
  // action meant to show the user where skills live would silently fail.
  ipcMain.handle('skills:revealLibrary', async (_e, dir?: string): Promise<void> => {
    const root = libraryRoot()
    await fsp.mkdir(root, { recursive: true })
    // An optional `dir` opens one skill's folder — confined to the library so a
    // crafted path can't turn this into "open anything on the machine".
    let target = root
    if (dir) {
      const resolved = path.resolve(dir)
      if (resolved !== root && !resolved.startsWith(root + path.sep)) {
        throw new Error('Not a library skill')
      }
      target = resolved
    }
    const err = await shell.openPath(target)
    if (err) throw new Error(err)
  })

  // Create a new, empty skill in the library.
  ipcMain.handle('skills:create', async (_e, arg: { name: string; description?: string }) =>
    createLibrarySkill(arg.name, arg.description)
  )

  // Overwrite one text file within a library skill (the inline editor's Save).
  ipcMain.handle('skills:writeFile', async (_e, arg: { dir: string; rel: string; content: string }) => {
    await writeLibraryFile(arg.dir, arg.rel, arg.content)
  })

  // Permanently delete a library skill.
  ipcMain.handle('skills:delete', async (_e, arg: { dir: string }) => {
    await deleteLibrarySkill(arg.dir)
  })

  // Copy a skill into the library under `name` — "Add to Library" from any
  // host/project source, or "Duplicate" of an existing (library) skill. The
  // source files are read wherever they live (local store or a host engine),
  // then written into the local library.
  ipcMain.handle(
    'skills:import',
    async (
      _e,
      arg: { host: string | null; scope: SkillScope; dir: string; name: string; active?: boolean }
    ) => {
      const files = await readSkillFiles(arg)
      return importIntoLibrary(arg.name, files.files, arg.active === true)
    }
  )

  // Mark a library skill active (in the curated set offered to projects) or not.
  ipcMain.handle('skills:setActive', async (_e, arg: { dir: string; active: boolean }) => {
    await setSkillActive(arg.dir, arg.active)
  })

  // Account + subscription usage for a host's Claude credentials (null host =
  // local; accountId = one of its Claude accounts, null = the host user's own
  // login). Fetched on the owning engine, so each host reports its own limits.
  // Returns nulls rather than throwing if the host isn't reachable.
  ipcMain.handle('acp:getUsage', async (_e, host?: string | null, accountId?: string | null) => {
    const key = host ? `ssh:${host}` : LOCAL_HOST_KEY
    try {
      const e = await connectHost(ensureHostConn(key))
      return await e.sm.getUsage(accountId ?? null)
    } catch {
      return { account: null, usage: null }
    }
  })

  ipcMain.handle('acp:create', async (_e, arg: { cwd: string; host?: string | null; name?: string }) => {
    const key = arg.host ? `ssh:${arg.host}` : LOCAL_HOST_KEY
    const e = await connectHost(ensureHostConn(key))
    const meta = await e.sm.create({ cwd: arg.cwd, name: arg.name })
    // Route immediately so a follow-up prompt/attach finds the right host, even
    // before the engine's own session-list push arrives.
    sidToHost.set(meta.id, key)
    return { ...meta, host: arg.host ?? null }
  })

  // Attach: start forwarding this session's events, then return the snapshot.
  // Subscribe-before-snapshot so no event is lost in the gap (renderer dedupes by seq).
  // ── agents ────────────────────────────────────────────────────────────────
  // Each host's engine owns its agents. Engines that predate agents reject the
  // calls, so a list from one just comes back empty.

  const agentHost = (host?: string | null): string => (host ? `ssh:${host}` : LOCAL_HOST_KEY)

  ipcMain.handle('agents:list', async (): Promise<AgentInfo[]> => {
    await ensureAll()
    const perHost = await Promise.all(
      [...hosts.values()].map(async (hc) => {
        if (!hc.engine) return [] as AgentInfo[]
        const host = hostFromKey(hc.key)
        const list = await hc.engine.sm.listAgents().catch(() => [] as AgentInfo[])
        return list.map((a) => ({ ...a, host }))
      })
    )
    return perHost.flat()
  })

  ipcMain.handle('agents:create', async (_e, arg: { host?: string | null; name: string; role?: string; allowedFolders?: string[]; allowGh?: boolean; accountId?: string | null }) => {
    const key = agentHost(arg.host)
    const e = await connectHost(ensureHostConn(key))
    let res: { agent: AgentInfo; session: SessionMeta }
    try {
      res = await e.sm.createAgent({ name: arg.name, role: arg.role, allowedFolders: arg.allowedFolders, allowGh: arg.allowGh, accountId: arg.accountId })
    } catch (err: any) {
      if (/unknown command/i.test(err?.message || '')) {
        throw new Error('This host is running an older Agent Studio engine without agents. Reconnect the host to update it; ' +
          'if that does not help, stop the old engine on the host with: kill "$(cat ~/.agent-studio/daemon.pid)"')
      }
      throw err
    }
    sidToHost.set(res.session.id, key)
    const host = arg.host ?? null
    return { agent: { ...res.agent, host }, session: { ...res.session, host } }
  })

  ipcMain.handle('agents:open', async (_e, arg: { host?: string | null; id: string }) => {
    const key = agentHost(arg.host)
    const e = await connectHost(ensureHostConn(key))
    const meta = await e.sm.openAgent(arg.id)
    sidToHost.set(meta.id, key)
    return { ...meta, host: arg.host ?? null }
  })

  ipcMain.handle('agents:delete', async (_e, arg: { host?: string | null; id: string }) => {
    const e = await connectHost(ensureHostConn(agentHost(arg.host)))
    return e.sm.deleteAgent(arg.id)
  })

  ipcMain.handle('acp:attach', async (_e, sid: string) => {
    const hc = await hcForSid(sid)
    if (!hc.subs.has(sid)) hc.subs.set(sid, forward(hc.engine!.sm, sid))
    return hc.engine!.sm.snapshot(sid)
  })

  ipcMain.handle('acp:detach', async (_e, sid: string) => {
    const key = sidToHost.get(sid)
    const hc = key ? hosts.get(key) : undefined
    hc?.subs.get(sid)?.dispose()
    hc?.subs.delete(sid)
  })

  ipcMain.handle('acp:prompt', async (_e, arg: { sid: string; blocks: any[] }) => { await (await smForSid(arg.sid)).prompt(arg.sid, arg.blocks) })
  ipcMain.handle('acp:cancel', async (_e, sid: string) => { await (await smForSid(sid)).cancel(sid) })
  ipcMain.handle('acp:permissionResponse', async (_e, arg: { sid: string; requestId: string; optionId: string | null }) => {
    await (await smForSid(arg.sid)).permissionResponse(arg.sid, arg.requestId, arg.optionId)
  })
  ipcMain.handle('acp:elicitationResponse', async (_e, arg: { sid: string; requestId: string; response: unknown }) => {
    await (await smForSid(arg.sid)).elicitationResponse(arg.sid, arg.requestId, arg.response)
  })
  ipcMain.handle('acp:setMode', async (_e, arg: { sid: string; modeId: string }) => { await (await smForSid(arg.sid)).setMode(arg.sid, arg.modeId) })
  ipcMain.handle('acp:setModel', async (_e, arg: { sid: string; modelId: string }) => { await (await smForSid(arg.sid)).setModel(arg.sid, arg.modelId) })
  ipcMain.handle('acp:setEffort', async (_e, arg: { sid: string; effortId: string }) => { await (await smForSid(arg.sid)).setEffort(arg.sid, arg.effortId) })
  ipcMain.handle('acp:listConversations', async (_e, sid: string) => (await smForSid(sid)).listConversations(sid))
  ipcMain.handle('acp:newConversation', async (_e, sid: string) => { await (await smForSid(sid)).newConversation(sid) })
  ipcMain.handle('acp:resumeConversation', async (_e, arg: { sid: string; sessionId: string }) => {
    await (await smForSid(arg.sid)).resumeConversation(arg.sid, arg.sessionId)
  })
  ipcMain.handle('acp:rename', async (_e, arg: { sid: string; name: string }) => (await smForSid(arg.sid)).rename(arg.sid, arg.name))
  ipcMain.handle('acp:regenerateTitle', async (_e, sid: string) => (await smForSid(sid)).regenerateTitle(sid))
  ipcMain.handle('acp:kill', async (_e, sid: string) => {
    const hc = await hcForSid(sid)
    hc.subs.get(sid)?.dispose()
    hc.subs.delete(sid)
    return hc.engine!.sm.kill(sid)
  })
  // Restart the session's adapter to pick up host-side config (e.g. new MCP
  // servers). The engine swaps in a brand-new adapter with a fresh listener
  // set, so the event forwarder bound to the old adapter goes deaf. Re-attach
  // it (as connectHost does on reconnect) so thread events — message chunks,
  // tool calls, permission prompts — keep reaching the renderer, then push a
  // resync snapshot (the resumed adapter streams its replayed history in).
  const restartSid = async (sid: string): Promise<boolean> => {
    const hc = await hcForSid(sid)
    // Await the swap before re-forwarding: the client call resolves once the
    // engine has replaced rec.acp, so the new forwarder binds to the fresh
    // adapter's listener set rather than the discarded one.
    const ok = await hc.engine!.sm.restart(sid)
    if (hc.subs.has(sid)) {
      hc.subs.get(sid)?.dispose()
      hc.subs.set(sid, forward(hc.engine!.sm, sid))
      const snapshot = await hc.engine!.sm.snapshot(sid).catch(() => null)
      if (snapshot) send('acp:resync', { sid, snapshot })
    }
    return ok
  }
  ipcMain.handle('acp:restart', async (_e, sid: string) => restartSid(sid))

  // An agent's settings (allowed folders, gh). Its sessions only take them up
  // when their adapter starts, so the live idle ones are restarted (conversation reloads).
  ipcMain.handle('agents:update', async (_e, arg: { host?: string | null; id: string; settings: AgentSettings }) => {
    const e = await connectHost(ensureHostConn(agentHost(arg.host)))
    let res: { agent: AgentInfo; restart: string[] }
    try {
      res = await e.sm.updateAgent(arg.id, arg.settings)
    } catch (err: any) {
      if (/unknown command/i.test(err?.message || '')) {
        throw new Error("This host's Agent Studio engine is too old for agent settings. Reconnect it to update the engine.")
      }
      throw err
    }
    await Promise.all(res.restart.map((sid) => restartSid(sid).catch(() => false)))
    return { ...res.agent, host: arg.host ?? null }
  })

  // Claude accounts on a host (for agents to run on). Engines that predate them
  // reject the calls: the list comes back empty, the rest say to update.
  const accountsEngine = async (host?: string | null) => (await connectHost(ensureHostConn(agentHost(host)))).sm
  const tooOld = (err: any): never => {
    if (/unknown command/i.test(err?.message || '')) throw new Error("This host's Agent Studio engine is too old for Claude accounts. Reconnect it to update the engine.")
    throw err
  }
  ipcMain.handle('accounts:list', async (_e, host?: string | null): Promise<ClaudeAccount[]> =>
    (await accountsEngine(host)).listAccounts().catch(() => []))
  ipcMain.handle('accounts:create', async (_e, arg: { host?: string | null; name: string }) =>
    (await accountsEngine(arg.host)).createAccount(arg.name).catch(tooOld))
  ipcMain.handle('accounts:remove', async (_e, arg: { host?: string | null; id: string }) =>
    (await accountsEngine(arg.host)).removeAccount(arg.id).catch(tooOld))
  ipcMain.handle('accounts:loginCommand', async (_e, arg: { host?: string | null; id: string }) =>
    (await accountsEngine(arg.host)).accountLoginCommand(arg.id).catch(tooOld))

  // ── moving agents between hosts ──────────────────────────────────────────
  // The engine of the agent's host writes its archive (engine
  // agent-transfer.ts); it comes here in chunks over the engine connection
  // (local or SSH) and goes to a file (Export) or on to another host's engine
  // (Import, Copy). A "source" is an archive on this machine the import/copy
  // dialog works from: the user's file, or for Copy a temp file deleted when
  // the dialog closes. Staging uploads it to a target host and previews there.

  const TRANSFER_CHUNK = 1024 * 1024
  interface TransferSource {
    file: string
    temp: boolean
    /** Host key → transfer token of the copy staged there. */
    staged: Map<string, string>
  }
  const sources = new Map<string, TransferSource>()
  const transferTooOld = (err: any): never => {
    if (/unknown command/i.test(err?.message || '')) {
      throw new Error("This host's Agent Studio engine is too old to move agents. Reconnect it to update the engine.")
    }
    throw err
  }
  const hostLabelOf = (host: string | null): string => host ?? os.hostname()

  /** Exports agent `id` on its host into `dest` on this machine. */
  const downloadExport = async (
    sm: Engine['sm'],
    id: string,
    options: { includeHistory: boolean; sourceLabel: string; app: Record<string, unknown> | null },
    dest: string
  ) => {
    const res = await sm.exportAgent(id, options).catch(transferTooOld)
    const part = `${dest}.part`
    const fh = await fsp.open(part, 'w')
    try {
      for (let off = 0; off < res.size; ) {
        const b64 = await sm.readTransfer(res.token, off, TRANSFER_CHUNK)
        if (!b64) throw new Error('The export ended early. Try again.')
        const buf = Buffer.from(b64, 'base64')
        await fh.write(buf)
        off += buf.length
      }
    } catch (err) {
      await fh.close()
      await fsp.rm(part, { force: true })
      throw err
    } finally {
      void sm.closeTransfer(res.token).catch(() => {})
    }
    await fh.close()
    await fsp.rename(part, dest)
    return res
  }

  /** Sends a local archive to a host's engine; returns its transfer token. */
  const uploadArchive = async (sm: Engine['sm'], file: string): Promise<string> => {
    const token = await sm.beginImport().catch(transferTooOld)
    const fh = await fsp.open(file, 'r')
    const buf = Buffer.alloc(TRANSFER_CHUNK)
    try {
      for (;;) {
        const { bytesRead } = await fh.read(buf, 0, TRANSFER_CHUNK, null)
        if (!bytesRead) break
        await sm.writeImport(token, buf.subarray(0, bytesRead).toString('base64'))
      }
    } catch (err) {
      void sm.closeTransfer(token).catch(() => {})
      throw err
    } finally {
      await fh.close()
    }
    return token
  }

  const sourceOf = (id: string): TransferSource => {
    const s = sources.get(id)
    if (!s) throw new Error('This import was closed. Start again.')
    return s
  }

  // Export: pick where to save, then stream the archive there.
  ipcMain.handle(
    'agents:export',
    async (_e, arg: { host?: string | null; id: string; name: string; includeHistory: boolean; app?: Record<string, unknown> | null }) => {
      const win = getWindow()
      const safe = arg.name.trim().replace(/[\\/:*?"<>|\x00-\x1f]+/g, '-').replace(/^\.+/, '') || 'agent'
      const opts = {
        title: `Export ${arg.name}`,
        defaultPath: `${safe}.agent-studio-agent`,
        buttonLabel: 'Export',
        filters: [{ name: 'Agent Studio agent', extensions: ['agent-studio-agent'] }]
      }
      const pick = win ? await dialog.showSaveDialog(win, opts) : await dialog.showSaveDialog(opts)
      if (pick.canceled || !pick.filePath) return null
      const sm = (await connectHost(ensureHostConn(agentHost(arg.host)))).sm
      const res = await downloadExport(
        sm,
        arg.id,
        { includeHistory: arg.includeHistory, sourceLabel: hostLabelOf(arg.host ?? null), app: arg.app ?? null },
        pick.filePath
      )
      return { path: pick.filePath, size: res.size, skipped: res.skipped }
    }
  )

  // Import: pick an archive file on this machine.
  ipcMain.handle('agents:importPick', async () => {
    const win = getWindow()
    const opts = {
      title: 'Import agent',
      buttonLabel: 'Import',
      properties: ['openFile' as const],
      filters: [{ name: 'Agent Studio agent', extensions: ['agent-studio-agent'] }]
    }
    const pick = win ? await dialog.showOpenDialog(win, opts) : await dialog.showOpenDialog(opts)
    if (pick.canceled || !pick.filePaths.length) return null
    const id = randomUUID()
    sources.set(id, { file: pick.filePaths[0], temp: false, staged: new Map() })
    return { sourceId: id, fileName: path.basename(pick.filePaths[0]) }
  })

  // Copy: export the agent from its host into a temp file here.
  ipcMain.handle('agents:copySource', async (_e, arg: { host?: string | null; id: string; app?: Record<string, unknown> | null }) => {
    const id = randomUUID()
    const file = path.join(app.getPath('temp'), `agent-studio-copy-${id}.agent-studio-agent`)
    const sm = (await connectHost(ensureHostConn(agentHost(arg.host)))).sm
    await downloadExport(sm, arg.id, { includeHistory: true, sourceLabel: hostLabelOf(arg.host ?? null), app: arg.app ?? null }, file)
    sources.set(id, { file, temp: true, staged: new Map() })
    return { sourceId: id }
  })

  // Stage a source on a target host and preview the import there.
  ipcMain.handle('agents:stageImport', async (_e, arg: { sourceId: string; host?: string | null }): Promise<AgentImportStage & { token: string }> => {
    const src = sourceOf(arg.sourceId)
    const key = agentHost(arg.host)
    const sm = (await connectHost(ensureHostConn(key))).sm
    const old = src.staged.get(key)
    if (old) {
      src.staged.delete(key)
      void sm.closeTransfer(old).catch(() => {})
    }
    const token = await uploadArchive(sm, src.file)
    src.staged.set(key, token)
    const [preview, agents] = await Promise.all([sm.inspectImport(token), sm.listAgents()]).catch((err) => {
      src.staged.delete(key)
      void sm.closeTransfer(token).catch(() => {})
      throw err
    })
    return { ...preview, token, takenNames: agents.map((a) => a.name) }
  })

  ipcMain.handle('agents:importCommit', async (_e, arg: { sourceId: string; host?: string | null; options: AgentImportOptions }) => {
    const src = sourceOf(arg.sourceId)
    const key = agentHost(arg.host)
    const token = src.staged.get(key)
    if (!token) throw new Error('This import is not ready on that host. Pick the host again.')
    const sm = (await connectHost(ensureHostConn(key))).sm
    const agent = await sm.importAgent(token, arg.options)
    return { ...agent, host: arg.host ?? null }
  })

  // Close a source: drop its staged copies on every host, delete a temp file.
  ipcMain.handle('agents:discardSource', async (_e, sourceId: string) => {
    const src = sources.get(sourceId)
    if (!src) return
    sources.delete(sourceId)
    for (const [key, token] of src.staged) {
      const e = hosts.get(key)?.engine
      if (e) void e.sm.closeTransfer(token).catch(() => {})
    }
    if (src.temp) await fsp.rm(src.file, { force: true })
  })

  // A folder on this machine, for an agent's allowed folders.
  ipcMain.handle('agents:pickFolder', async () => {
    const win = getWindow()
    const opts = { title: 'Allow a folder', buttonLabel: 'Allow', properties: ['openDirectory' as const, 'createDirectory' as const] }
    const result = win ? await dialog.showOpenDialog(win, opts) : await dialog.showOpenDialog(opts)
    return result.canceled || !result.filePaths.length ? null : result.filePaths[0]
  })

  // Make a local session the controller (the one with the agent-studio MCP
  // tools), or clear the role. The engine only hands MCP servers to an adapter
  // when it spawns, so live sessions whose role changed are restarted (their
  // conversation reloads). Dormant ones pick it up when they next resume.
  ipcMain.handle('acp:setController', async (_e, sid: string | null) => {
    if (sid && sidToHost.get(sid) !== LOCAL_HOST_KEY) throw new Error('Only a session on this machine can be the controller')
    const e = await connectHost(ensureHostConn(LOCAL_HOST_KEY))
    const changed = await e.sm.setController(sid)
    const live = new Set(mergedList().filter((m) => m.status === 'running').map((m) => m.id))
    await Promise.all(changed.filter((id) => live.has(id)).map((id) => restartSid(id).catch(() => false)))
  })

  return {
    ensureHost: (key: string) => { connectHost(ensureHostConn(key)).catch(() => {}) },
    ensureHostReady: async (key: string) => { await connectHost(ensureHostConn(key)) },
    releaseHost: (key: string) => {
      const hc = hosts.get(key)
      if (!hc) return
      hc.sessionsSub?.dispose()
      hc.studioSub?.dispose()
      for (const d of hc.subs.values()) d.dispose()
      hc.subs.clear()
      hc.engine = null
      hosts.delete(key)
      rebuildAndBroadcast()
    },
    // Cleanup for app shutdown: stop reconnecting and drop all forwarders.
    dispose: () => {
      disposed = true
      for (const s of sources.values()) if (s.temp) void fsp.rm(s.file, { force: true }).catch(() => {})
      sources.clear()
      for (const hc of hosts.values()) {
        hc.sessionsSub?.dispose()
        hc.studioSub?.dispose()
        for (const d of hc.subs.values()) d.dispose()
        hc.subs.clear()
      }
      hosts.clear()
    }
  }
}
