import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import type { AcpConversation, ClaudeStatus, ProjectConversations, SessionMeta } from '../../shared/acp'
import type { ProjectInfo, ProjectKind } from '../../shared/types'
import { workspaceId } from '../../shared/types'
import { useAcpStore } from './acp/store'
import { useSessionsStore } from './acp/sessions-store'
import { usageKey, usageTargetOf, useUsageStore } from './acp/usage-store'
import { useUsageWarnings } from './acp/usage-warnings'
import { useDrafts } from './acp/drafts-store'
import { CommandPalette } from './components/CommandPalette'
import { EditorArea } from './components/EditorArea'
import { QuickOpen } from './components/QuickOpen'
import { RemoteFolderPicker } from './components/RemoteFolderPicker'
import { RightPanel, type PanelTab } from './components/RightPanel'
import { SessionRoster } from './components/SessionRoster'
import { RunningBar } from './components/RunningBar'
import { Banner } from './components/Banner'
import { NewAgentDialog } from './components/NewAgentDialog'
import { AgentSettingsDialog, DeleteAgentDialog } from './components/AgentSettingsDialog'
import { AgentTransferDialogs } from './components/AgentTransferDialog'
import { ActivityBar } from './components/ActivityBar'
import { Sash } from './components/Sash'
import { SessionsPanel } from './components/SessionsPanel'
import { SessionsBoard, useBoardNeedsCount } from './components/SessionsBoard'
import { SessionSwitcher } from './components/SessionSwitcher'
import { SshDialog } from './components/SshDialog'
import { StatusBar } from './components/StatusBar'
import { TitleBar } from './components/TitleBar'
import { Toasts } from './components/Toasts'
import { baseName } from './components/editors'
import { notifySession } from './notify'
import type { Selection } from './selection'
import { chatTabId, diffTabId, fileTabId, newChatTabId, useTabsStore, type EditorTab } from './tabs-store'
import { bufferContent, useEditorBufferStore } from './editor-buffer-store'
import { useFilesRefreshStore } from './files-refresh-store'
import { PromptDialog } from './components/Dialogs'
import { useTransferStore } from './transfer-store'
import { useViewPrefsStore } from './view-prefs-store'
import { useCaptureStore } from './capture-store'
import { useBookmarksStore } from './acp/bookmarks-store'
import { useCharactersStore, type Character } from './characters-store'
import { extractCaptures } from './session-links'
import { workspaceForSession } from './workspace'
import type { AcpEvent } from './acp/protocol'
import { OPEN_SESSION_EVENT } from './components/AppMessageCard'

const MIN_PANEL_WIDTH = 170
// The left sessions sidebar is deprecated in favour of the sessions board.
// Kept (not deleted) so it can be switched back on: flip to true to restore
// the sidebar on the left and the files/git panel on the right.
const SESSIONS_SIDEBAR = false
/** Width of the activity bar (incl. its border) — matches .activity-bar. */
const ACTIVITY_BAR_WIDTH = 48

function clampWidth(w: number): number {
  return Math.min(Math.max(w, MIN_PANEL_WIDTH), Math.floor(window.innerWidth * 0.4))
}

/** The roster: wide enough for an avatar and a short name, at most a third of
 *  the window. */
function clampRosterWidth(w: number): number {
  return Math.round(Math.min(Math.max(w, 160), Math.max(160, Math.floor(window.innerWidth / 3))))
}

const normRoot = (p: string): string => p.replace(/\/+$/, '') || '/'

/** A workspace rooted exactly at a session's own cwd/host. */
function matchesSessionDir(w: ProjectInfo, s: SessionMeta): boolean {
  return (w.host ?? null) === (s.host ?? null) && normRoot(w.rootPath) === normRoot(s.cwd)
}

// Keep the persisted PR/ticket capture cache warm from loaded threads. The
// per-session event stream only flows for sessions attached this run, so this is
// the one place captures get (re)computed; the cache then feeds the sidebar for
// every previously-opened session, surviving restarts. Recompute a session only
// when its events reference changes, or when the patterns themselves change.
function useCaptureSync(): void {
  const threads = useAcpStore((s) => s.threads)
  const patterns = useCaptureStore((s) => s.patterns)
  const lastEvents = useRef<Map<string, AcpEvent[]>>(new Map())
  const lastPatterns = useRef(patterns)
  useEffect(() => {
    const { setCaptures } = useCaptureStore.getState()
    const patternsChanged = lastPatterns.current !== patterns
    lastPatterns.current = patterns
    for (const [sid, thread] of threads) {
      if (!patternsChanged && lastEvents.current.get(sid) === thread.events) continue
      // Don't re-scan mid-turn: the events array is replaced every frame while
      // streaming, and URLs only land in settled messages. Leave lastEvents
      // untouched so the scan runs once the turn goes idle. (extractLinks over
      // the whole thread each frame would be O(n²) across a long turn.)
      if (thread.claudeStatus === 'working') continue
      lastEvents.current.set(sid, thread.events)
      setCaptures(sid, extractCaptures(thread.events, patterns))
    }
    for (const sid of [...lastEvents.current.keys()]) {
      if (!threads.has(sid)) lastEvents.current.delete(sid)
    }
  }, [threads, patterns])
}

export function App() {
  const [workspaces, setWorkspaces] = useState<ProjectInfo[]>([])
  // Providers rooted at a session's own cwd, so the right panel can follow a
  // selected session whose folder was never opened as a workspace.
  const [sessionWorkspaces, setSessionWorkspaces] = useState<ProjectInfo[]>([])
  const [sshDialogOpen, setSshDialogOpen] = useState(false)
  // Connected SSH hosts ("user@host"). Their projects/sessions surface in the
  // sidebar without opening a folder; each gets its own host section.
  const [remoteHosts, setRemoteHosts] = useState<string[]>([])
  // Host whose remote folder picker is open (optional "open folder" action);
  // null when not picking.
  const [folderPickerHost, setFolderPickerHost] = useState<string | null>(null)
  const [quickOpen, setQuickOpen] = useState(false)
  const [paletteOpen, setPaletteOpen] = useState(false)
  // Which step the command palette opens on: the sidebar + button jumps straight
  // to the New Session picker; the keyboard shortcut opens the command list.
  const [paletteStep, setPaletteStep] = useState<'commands' | 'targets'>('commands')
  // Set when the palette is opened for a host already chosen on the sessions
  // board, so its target list only offers folders on that host.
  const [paletteHost, setPaletteHost] = useState<{ host: string | null } | undefined>(undefined)
  const [sessionSwitcherOpen, setSessionSwitcherOpen] = useState(false)
  // The full-window sessions board. Drawn over the panels rather than in place
  // of them, so editors and terminals underneath keep their state.
  const [boardOpen, setBoardOpen] = useState(false)
  // The untitled tab awaiting a save location (Ctrl/Cmd+S on a scratch buffer).
  const [saveAs, setSaveAs] = useState<Extract<EditorTab, { kind: 'file' }> | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [leftWidth, setLeftWidth] = useState(300)
  const [rightWidth, setRightWidth] = useState(340)
  const [leftVisible, setLeftVisible] = useState(true)
  const [rightVisible, setRightVisible] = useState(true)
  // The side panel's view, picked from the activity bar.
  const [panelTab, setPanelTab] = useState<PanelTab>('files')
  const dragBase = useRef(0)
  // Gate pruning of persisted view-prefs/tabs until the engine has actually
  // reported its sessions. Without this, the initial empty list (before
  // listSessions resolves) would wipe every persisted pin/hide on each launch.
  const sessionsLoaded = useRef(false)
  // False until reconnectSavedHosts() has settled. Until then remoteHosts may
  // still be empty, so the prune gate below has no host to skip on and would
  // wipe remote pins against a local-only session list. State (not a ref) so
  // flipping it re-runs the prune effect.
  const [savedHostsResolved, setSavedHostsResolved] = useState(false)
  // Per-host background auto-reconnect state (timer handle + attempt count), for
  // hosts that ended up 'lost' — a saved host that didn't come back on startup,
  // or one whose in-process backoff (acp-ipc) gave up. Kept in a ref so the
  // retry schedule survives re-renders.
  const retryHosts = useRef<Map<string, { timer?: number; attempts: number; inFlight?: boolean }>>(
    new Map()
  )

  const sessions = useSessionsStore((s) => s.sessions)
  const boardNeedsCount = useBoardNeedsCount(sessions)
  // Mirror the count onto the dock icon so it's visible while the app is in
  // the background.
  useEffect(() => { window.studio.setBadgeCount(boardNeedsCount).catch(() => {}) }, [boardNeedsCount])
  const setSessions = useSessionsStore((s) => s.setSessions)
  const projects = useSessionsStore((s) => s.projects)
  const setProjects = useSessionsStore((s) => s.setProjects)
  const engineStatus = useSessionsStore((s) => s.engineStatus)
  const setHostStatus = useSessionsStore((s) => s.setHostStatus)
  const pinnedSessions = useViewPrefsStore((s) => s.pinnedSessions)

  const tabs = useTabsStore((s) => s.tabs)
  const activeId = useTabsStore((s) => s.activeId)
  const maximized = useTabsStore((s) => s.maximized)
  const toggleMaximize = useTabsStore((s) => s.toggleMaximize)
  const openTab = useTabsStore((s) => s.open)
  const pruneChats = useTabsStore((s) => s.pruneChats)
  const pruneWorkspace = useTabsStore((s) => s.pruneWorkspace)

  const active = tabs.find((t) => t.id === activeId) ?? null
  // The active session is tracked by the tabs store and only changes when a chat
  // tab is opened — opening a file, browser, or terminal keeps it. Deriving it
  // from the active tab's kind here would wrongly clear the highlight whenever a
  // non-chat tab is focused.
  const activeSid = useTabsStore((s) => s.activeSid)

  // Opening any tab (a session picked in the switcher, one just created from the
  // board's New session) means working in it — get the board out of the way.
  useEffect(() => setBoardOpen(false), [activeId])

  // The session whose chat is actually on screen: its tab is in front and the
  // board isn't covering it. activeSid alone isn't enough — it stays set while a
  // file/terminal tab or the board is showing, and a turn finishing then goes
  // unseen.
  const viewedSid = !boardOpen && active?.kind === 'chat' ? active.sid : null
  const viewedSidRef = useRef(viewedSid)
  viewedSidRef.current = viewedSid

  // Whether the window has focus. Together with viewedSid it says which session
  // the user is actually looking at.
  const [windowFocused, setWindowFocused] = useState(() => document.hasFocus())
  useEffect(() => {
    const on = () => setWindowFocused(true)
    const off = () => setWindowFocused(false)
    window.addEventListener('focus', on)
    window.addEventListener('blur', off)
    return () => {
      window.removeEventListener('focus', on)
      window.removeEventListener('blur', off)
    }
  }, [])

  // Looking at a session's chat (by any route: roster, switcher, banner, board,
  // tab, the session restored at startup) marks it seen: its "done" marker goes,
  // and an exited session leaves "Needs you". Coming back to the window counts
  // too — a session that finished on screen while you were in another app is
  // seen once you return to it. Re-run when its marker appears, in case it
  // lands while you're already looking.
  const viewedNeedsMark = useSessionsStore((s) =>
    viewedSid ? !!s.doneSessions[viewedSid] || (s.sessions.find((x) => x.id === viewedSid)?.status === 'exited' && !s.seenExited[viewedSid]) : false
  )
  useEffect(() => {
    if (viewedSid && windowFocused) useSessionsStore.getState().markViewed(viewedSid)
  }, [viewedSid, windowFocused, viewedNeedsMark])

  // "Last viewed" for the strip's Recent cards: stamped when a chat comes on
  // screen and again when it leaves, so the one you just switched away from is
  // the newest recent.
  useEffect(() => {
    if (!viewedSid) return
    const { stampViewed } = useViewPrefsStore.getState()
    stampViewed(viewedSid)
    return () => stampViewed(viewedSid)
  }, [viewedSid])

  // Watch the session list for a working → idle transition (a finished turn).
  // The engine mirrors claudeStatus onto every session's meta and broadcasts it
  // regardless of which session the UI is attached to, so this catches
  // background sessions — the per-session event stream does not (it only flows
  // while a session is attached/viewed). A turn that finishes while the session
  // isn't being watched flips it to "done"; starting a new turn clears it (see
  // applySessions in needs-you.ts).
  const prevClaudeStatus = useRef<Map<string, ClaudeStatus | undefined>>(new Map())
  useEffect(() => {
    const prev = prevClaudeStatus.current
    // OS notifications are only useful when the app isn't in front of the user;
    // if the window is focused we never send one (regardless of which session's
    // tab is active). The "done" marker is separate — it's per-session, so it
    // uses this session's chat on screen *and* the window focused.
    const focused = document.hasFocus()
    useSessionsStore.getState().applyAttention(prev, { sid: viewedSidRef.current, focused })
    for (const s of sessions) {
      const before = prev.get(s.id)
      const now = s.claudeStatus
      if (before === 'working' && now === 'idle' && !focused) notifySession(s.id, s.name, 'done')
      // A turn that pauses for input (permission prompt) flips to "waiting".
      // Guard on a known prior status so sessions already waiting when the app
      // starts don't fire a notification on first observation.
      if (before !== undefined && before !== 'waiting' && now === 'waiting' && !focused) {
        notifySession(s.id, s.name, 'waiting')
      }
      prev.set(s.id, now)
    }
    const live = new Set(sessions.map((s) => s.id))
    for (const id of [...prev.keys()]) if (!live.has(id)) prev.delete(id)
  }, [sessions])
  const activeChatMeta =
    active?.kind === 'chat' ? (sessions.find((s) => s.id === active.sid) ?? null) : null
  // A chat session's workspace: an open folder that contains it, else a provider
  // rooted at the session's own cwd (ensured by the effect below).
  const sessionWorkspace = (meta: SessionMeta | null): ProjectInfo | null =>
    meta
      ? (workspaceForSession(meta, workspaces) ??
         sessionWorkspaces.find((w) => matchesSessionDir(w, meta)) ??
         null)
      : null
  // The right panel follows the active tab's workspace. For a chat that's the
  // session's workspace. File/diff tabs carry an explicit workspace id. Browser
  // and terminal tabs may have no resolvable workspace of their own (the in-app
  // browser needs none), so fall back to the workspace of the session that owns
  // them — the active session — keeping the panel and status bar populated while
  // you're still in that session. With no active tab, fall back to the first open.
  const activeWorkspace: ProjectInfo | null = !active
    ? (workspaces[0] ?? null)
    : active.kind === 'chat'
      ? sessionWorkspace(activeChatMeta)
      : ([...workspaces, ...sessionWorkspaces].find((w) => w.id === active.wsId) ??
         sessionWorkspace(sessions.find((s) => s.id === activeSid) ?? null))
  const selection: Selection | null =
    active?.kind === 'file'
      ? { kind: 'file', wsId: active.wsId, path: active.path, name: active.name }
      : active?.kind === 'diff'
        ? { kind: 'diff', wsId: active.wsId, change: active.change }
        : null

  const addWorkspace = useCallback((info: ProjectInfo) => {
    setWorkspaces((ws) => (ws.some((w) => w.id === info.id) ? ws : [...ws, info]))
  }, [])

  // (Re)scan every connected host's ~/.claude/projects for the grouped history.
  const refreshProjects = useCallback(() => {
    window.studio.acp.listProjects().then(setProjects).catch(() => {})
  }, [setProjects])

  useEffect(() => {
    const initial = window.studio.initialProjectPath
    if (!initial) return
    window.studio.openLocalPath(initial).then((result) => {
      if (result.ok) addWorkspace(result.data)
      else setError(result.error)
    })
  }, [addWorkspace])

  // Reconnect remembered SSH hosts on startup so their projects/sessions
  // resurface without re-entering credentials. Every remembered host is added to
  // the sidebar — including ones that failed to come back up, which are marked
  // 'lost' so they show as disconnected (with a Reconnect action) rather than
  // silently vanishing. Connected hosts get their 'connected' status from the
  // engine-status event fired during the reconnect.
  useEffect(() => {
    window.studio
      .reconnectSavedHosts()
      .then((res) => {
        if (res.ok && res.data.length) {
          setRemoteHosts((hs) => Array.from(new Set([...hs, ...res.data.map((h) => h.host)])))
          for (const h of res.data) if (!h.connected) setHostStatus(`ssh:${h.host}`, 'lost')
        }
      })
      .catch(() => {})
      .finally(() => setSavedHostsResolved(true))
  }, [setHostStatus])

  // Background auto-reconnect for 'lost' hosts, with bounded backoff. This is the
  // slow outer layer beneath acp-ipc's fast in-process recovery: once that gives
  // up (or a saved host never came back on startup), keep retrying quietly so a
  // machine that later regains the network re-establishes its remote sessions
  // without a manual click. Retries cap at ~2 min and stop on connect/forget.
  // The Reconnect button calls the same path for an immediate attempt.
  useEffect(() => {
    const retry = retryHosts.current
    const BACKOFF = [15000, 30000, 60000, 120000]
    const known = new Set(remoteHosts)
    // Drop hosts that recovered or were forgotten; cancel a pending timer when a
    // reconnect (manual or ours) is already under way to avoid a double attempt.
    for (const [host, st] of [...retry]) {
      const status = engineStatus[`ssh:${host}`]
      if (!known.has(host) || status === 'connected') {
        if (st.timer) window.clearTimeout(st.timer)
        retry.delete(host)
      } else if (status === 'reconnecting' && st.timer && !st.inFlight) {
        window.clearTimeout(st.timer)
        st.timer = undefined
      }
    }
    // Arm a backoff timer for each lost host that isn't already pending/in-flight.
    for (const host of remoteHosts) {
      if (engineStatus[`ssh:${host}`] !== 'lost') continue
      const st = retry.get(host) ?? { attempts: 0 }
      retry.set(host, st)
      if (st.timer || st.inFlight) continue
      const delay = BACKOFF[Math.min(st.attempts, BACKOFF.length - 1)]
      st.timer = window.setTimeout(async () => {
        st.timer = undefined
        st.inFlight = true
        st.attempts++
        setHostStatus(`ssh:${host}`, 'reconnecting')
        try {
          const res = await window.studio.reconnectSsh(host)
          // Success flips to 'connected' via the engine-status event; only a
          // failure needs to drop back to 'lost', which re-arms the next retry.
          if (!res.ok) setHostStatus(`ssh:${host}`, 'lost')
        } catch {
          setHostStatus(`ssh:${host}`, 'lost')
        } finally {
          st.inFlight = false
        }
      }, delay)
    }
  }, [remoteHosts, engineStatus, setHostStatus])

  // Clear any pending auto-reconnect timers on unmount.
  useEffect(() => () => {
    for (const st of retryHosts.current.values()) if (st.timer) window.clearTimeout(st.timer)
  }, [])

  // Poll subscription usage for the status bar and the 50%/75% warnings: once
  // now, then every 5 minutes. Each connected host's own login (local always,
  // SSH hosts as they connect), plus every Claude account an agent's session
  // runs on. Joined into a string so session status churn doesn't restart it.
  const usageTargets = useMemo(() => {
    const keys = new Set<string>()
    const out: { host: string | null; accountId: string | null }[] = []
    const add = (host: string | null, accountId: string | null) => {
      const k = usageKey(host, accountId)
      if (!keys.has(k)) { keys.add(k); out.push({ host, accountId }) }
    }
    add(null, null)
    remoteHosts.forEach((h) => add(h, null))
    for (const s of sessions) if (s.accountId) add(s.host ?? null, s.accountId)
    return JSON.stringify(out)
  }, [remoteHosts, sessions])
  useEffect(() => {
    const refresh = useUsageStore.getState().refresh
    const targets: { host: string | null; accountId: string | null }[] = JSON.parse(usageTargets)
    const tick = () => targets.forEach((t) => refresh(t.host, t.accountId))
    tick()
    const id = window.setInterval(tick, 5 * 60 * 1000)
    return () => window.clearInterval(id)
  }, [usageTargets])

  // Pop a toast when any host's usage crosses 50% / 75%.
  useUsageWarnings()

  // Derive PR/ticket badges from loaded conversations into the persisted cache.
  useCaptureSync()

  // Route engine push events into the stores, and seed the session list.
  useEffect(() => {
    // Coalesce incoming events per animation frame: a resumed conversation
    // replays its whole history as individual frames, and applying each one
    // separately re-renders the thread (and rebuilds it) once per event — O(n²)
    // and a scroll jump per event. Buffering a frame's worth into one store
    // update collapses that to a single render per frame.
    const buffer = new Map<string, unknown[]>()
    let raf = 0
    const flush = () => {
      raf = 0
      const store = useAcpStore.getState()
      for (const [sid, evs] of buffer) store.appendEvents(sid, evs as never)
      buffer.clear()
    }
    const offEvent = window.studio.acp.onEvent(({ sid, event }) => {
      // Stamp arrival time now, before batching, so folding a frame's events in
      // one update doesn't collapse their individual timings. The wire type is
      // intentionally loose; the store uses the rich union.
      const e = event && (event as { rxAt?: number }).rxAt != null ? event : { ...(event as object), rxAt: Date.now() }
      const arr = buffer.get(sid)
      if (arr) arr.push(e)
      else buffer.set(sid, [e])
      if (!raf) raf = requestAnimationFrame(flush)
    })
    const markLoaded = (list: SessionMeta[]) => {
      sessionsLoaded.current = true
      setSessions(list)
    }
    const offSessions = window.studio.acp.onSessions(markLoaded)
    // A reconnect pushes a fresh snapshot per attached session; re-seat the thread.
    const offResync = window.studio.acp.onResync(({ sid, snapshot }) => {
      useAcpStore.getState().setHistory(sid, snapshot)
    })
    const offStatus = window.studio.acp.onEngineStatus(({ hostKey, connected, permanent }) => {
      setHostStatus(hostKey, connected ? 'connected' : permanent ? 'lost' : 'reconnecting')
      // A host coming (back) online may expose new projects — re-scan.
      if (connected) refreshProjects()
    })
    window.studio.acp.listSessions().then(markLoaded).catch(() => {})
    refreshProjects()
    return () => { offEvent(); offSessions(); offResync(); offStatus(); if (raf) cancelAnimationFrame(raf) }
  }, [setSessions, setHostStatus, refreshProjects])

  // Re-scan when the set of open workspaces or connected hosts changes
  // (connecting a host wires it, so its projects should now appear).
  useEffect(() => {
    refreshProjects()
  }, [workspaces, remoteHosts, refreshProjects])

  // Close chat tabs whose session was killed on the engine, and drop any
  // pin/hide prefs left behind by sessions that no longer exist. This is gated
  // so a startup snapshot that doesn't yet include a host's sessions can't wipe
  // that host's persisted pins:
  //  - sessionsLoaded: the engine has reported at least once (a pre-load empty
  //    list would otherwise wipe everything).
  //  - savedHostsResolved: reconnectSavedHosts() has settled, so remoteHosts is
  //    populated and the per-host check below actually has hosts to guard.
  //  - every remembered host is 'connected': a host still connecting (status
  //    undefined) or reconnecting hasn't delivered its sessions yet, so pruning
  //    against a list missing them would drop that host's live pins — the bug
  //    where remote pins went missing after an app restart.
  useEffect(() => {
    if (!sessionsLoaded.current || !savedHostsResolved) return
    if (remoteHosts.some((h) => engineStatus[`ssh:${h}`] !== 'connected')) return
    const live = new Set(sessions.map((s) => s.id))
    pruneChats(live)
    useViewPrefsStore.getState().pruneSessions(live)
    useDrafts.getState().prune(live)
    useCaptureStore.getState().pruneCaptures(live)
    useCharactersStore.getState().pruneAssignments(live)
    useBookmarksStore.getState().prune(live)
    useSessionsStore.getState().pruneAttention(live)
  }, [sessions, pruneChats, remoteHosts, engineStatus, savedHostsResolved])

  // An agent's task sessions appear on their own (it starts them): give them the agent's face.
  useEffect(() => {
    useCharactersStore.getState().adoptAgentSessions(sessions)
  }, [sessions])

  // Keep a cached snapshot of each pinned session's metadata (name/cwd/host)
  // fresh from the live list. When the session's host later goes offline (a lost
  // connection, or a saved host that didn't reconnect after restart) it stops
  // pushing that session, so this cache is what lets the sidebar still render the
  // pinned row — dimmed and reconnectable — instead of dropping it.
  useEffect(() => {
    const metas = sessions
      .filter((s) => pinnedSessions[s.id])
      .map((s) => ({ id: s.id, name: s.name, cwd: s.cwd, host: s.host ?? null }))
    if (metas.length) useViewPrefsStore.getState().rememberPinned(metas)
  }, [sessions, pinnedSessions])

  // When a chat is active and no open folder contains its session, root a
  // provider at the session's own cwd so the right panel reflects its directory.
  useEffect(() => {
    if (!activeChatMeta) return
    const meta = activeChatMeta
    if (workspaceForSession(meta, workspaces)) return
    if (sessionWorkspaces.some((w) => matchesSessionDir(w, meta))) return
    window.studio
      .ensureProjectForSession(meta.cwd, meta.host ?? null)
      .then((res) => {
        if (res.ok) {
          setSessionWorkspaces((prev) =>
            prev.some((w) => w.id === res.data.id) ? prev : [...prev, res.data]
          )
        }
      })
      .catch(() => {})
  }, [activeChatMeta, workspaces, sessionWorkspaces])

  const openChat = useCallback(
    (sid: string) => {
      const meta = sessions.find((s) => s.id === sid)
      const ws = meta ? workspaceForSession(meta, workspaces) : null
      // wsId '' = an "Other sessions" chat with no open folder; the right panel
      // (which keys off the active tab's workspace) just shows its placeholder.
      openTab({ id: chatTabId(sid), kind: 'chat', title: 'Claude Code', sid, wsId: ws?.id ?? '' })
    },
    [sessions, workspaces, openTab]
  )

  // "Open task" on a task-update card in a chat.
  useEffect(() => {
    const on = (e: Event) => {
      const sid = (e as CustomEvent<{ sid?: string }>).detail?.sid
      if (sid) openChat(sid)
    }
    window.addEventListener(OPEN_SESSION_EVENT, on)
    return () => window.removeEventListener(OPEN_SESSION_EVENT, on)
  }, [openChat])

  const [newAgentOpen, setNewAgentOpen] = useState(false)

  // Open an agent's front chat, starting a new one when it has none (it was
  // closed, or the agent was set up from another machine), and keep the
  // character on it.
  const openAgentChat = useCallback(
    async (c: Character) => {
      if (!c.agent) return
      try {
        const meta = await window.studio.agents.open(c.agent.host, c.agent.id)
        useCharactersStore.getState().assign(meta.id, c.id)
        openTab({ id: chatTabId(meta.id), kind: 'chat', title: 'Claude Code', sid: meta.id, wsId: '' })
      } catch (err: any) {
        setError(err?.message || String(err))
      }
    },
    [openTab]
  )

  // Clicking an OS notification focuses the window (done in main) and asks us to
  // surface the session it was about.
  useEffect(() => {
    return window.studio.onNotificationActivate((sid) => openChat(sid))
  }, [openChat])

  // Mirror file upload/download progress into the transfer store, which the
  // status bar renders. Subscribed once for the app's lifetime.
  useEffect(() => {
    return window.studio.onTransferProgress((p) => useTransferStore.getState().apply(p))
  }, [])

  const newSession = useCallback(
    async (ws: ProjectInfo) => {
      try {
        // Open workspaces already resolve in the panels. For a discovered project
        // with no open folder, root a provider at its directory (and register it)
        // so the file/git panels can follow the new session.
        if (!workspaces.some((w) => w.id === ws.id)) {
          const res = await window.studio.ensureProjectForSession(ws.rootPath, ws.host ?? null)
          if (!res.ok) return setError(res.error)
          ws = res.data
          setSessionWorkspaces((prev) => (prev.some((w) => w.id === ws.id) ? prev : [...prev, ws]))
        }
        // Spin up the live session and open its chat tab straight away.
        const meta = await window.studio.acp.createSession(ws.rootPath, ws.host ?? null)
        openTab({ id: chatTabId(meta.id), kind: 'chat', title: 'Claude Code', sid: meta.id, wsId: ws.id })
      } catch (err: any) {
        setError(err?.message || String(err))
      }
    },
    [workspaces, openTab]
  )

  // Start a session at an arbitrary folder/host chosen from the command palette.
  // Reuse an already-open workspace when the folder matches one; otherwise build
  // a provider descriptor for it and let newSession root it.
  const newSessionAt = useCallback(
    (rootPath: string, host: string | null) => {
      const kind: ProjectKind = host ? 'ssh' : 'local'
      const id = workspaceId({ kind, host: host ?? undefined, rootPath })
      const ws =
        [...workspaces, ...sessionWorkspaces].find((w) => w.id === id) ??
        ({ id, kind, name: baseName(rootPath), rootPath, host: host ?? undefined } as ProjectInfo)
      void newSession(ws)
    },
    [workspaces, sessionWorkspaces, newSession]
  )

  // Command-palette "Browse folder… (Local)": native folder picker, then a session.
  const browseLocalForSession = useCallback(async () => {
    const result = await window.studio.openLocalProject()
    if (!result.ok) return setError(result.error)
    if (result.data) {
      addWorkspace(result.data)
      void newSession(result.data)
    }
  }, [addWorkspace, newSession])

  // Open a past conversation from the history: spin up a live session in the
  // project's folder and resume that conversation into it. If the project is an
  // open workspace the chat tab is tagged with it (so the right panel follows).
  const openConversation = useCallback(
    async (project: ProjectConversations, conv: AcpConversation) => {
      try {
        const meta = await window.studio.acp.createSession(
          project.cwd,
          project.host ?? null,
          conv.title ?? undefined
        )
        await window.studio.acp.resumeConversation(meta.id, conv.sessionId)
        const ws = workspaceForSession(meta, workspaces)
        openTab({ id: chatTabId(meta.id), kind: 'chat', title: 'Claude Code', sid: meta.id, wsId: ws?.id ?? '' })
      } catch (err: any) {
        setError(err?.message || String(err))
      }
    },
    [workspaces, openTab]
  )

  const onSelect = useCallback(
    (sel: Selection, opts?: { preview?: boolean }) => {
      // Single click previews (reuses one transient tab); double click keeps.
      const previewOpts = { preview: opts?.preview !== false }
      // Tag the tab with the active session so it lives in that session's group.
      const ownerSid = useTabsStore.getState().activeSid
      if (sel.kind === 'file') {
        openTab(
          { id: fileTabId(ownerSid, sel.wsId, sel.path), kind: 'file', title: sel.name, path: sel.path, name: sel.name, wsId: sel.wsId, ownerSid },
          previewOpts
        )
      } else {
        openTab(
          {
            id: diffTabId(ownerSid, sel.wsId, sel.change),
            kind: 'diff',
            // Just the file name; the git-compare icon already marks it a diff.
            title: baseName(sel.change.path),
            change: sel.change,
            wsId: sel.wsId,
            ownerSid
          },
          previewOpts
        )
      }
    },
    [openTab]
  )

  // A link in the HTML preview to another project file opens it in its own tab.
  useEffect(() => {
    return window.studio.onPreviewOpenFile(({ wsId, path }) =>
      onSelect({ kind: 'file', wsId, path, name: baseName(path) }, { preview: false })
    )
  }, [onSelect])

  // Ctrl/Cmd+P toggles quick-open; adding Shift toggles the command palette.
  // Capture-phase so it wins over Monaco and any focused input; guarded against
  // the Alt combo.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.altKey && (e.key === 'p' || e.key === 'P')) {
        e.preventDefault()
        if (e.shiftKey) {
          setPaletteStep('commands')
          setPaletteHost(undefined)
          setPaletteOpen((v) => !v)
        } else setQuickOpen((v) => !v)
      } else if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && (e.key === 'e' || e.key === 'E')) {
        // Ctrl/Cmd+E: jump to a session (VS Code-style quick-open).
        e.preventDefault()
        setSessionSwitcherOpen((v) => !v)
      } else if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.code === 'Space') {
        // Ctrl/Cmd+Space: toggle the sessions board. Stopped here so the editor
        // doesn't also take it as "trigger suggest".
        e.preventDefault()
        e.stopPropagation()
        setBoardOpen((v) => !v)
      }
    }
    window.addEventListener('keydown', onKey, { capture: true })
    return () => window.removeEventListener('keydown', onKey, { capture: true })
  }, [])

  // Ctrl/Cmd+N opens an empty scratch buffer in the active workspace; it has no
  // file until its first save. Numbered after any untitled tabs already open.
  const newFile = useCallback(() => {
    const ws = activeWorkspace
    if (!ws) {
      setError('Open a folder before creating a new file.')
      return
    }
    const { tabs, activeSid: ownerSid } = useTabsStore.getState()
    const used = tabs
      .filter((t) => t.kind === 'file' && t.untitled)
      .map((t) => Number((t as Extract<EditorTab, { kind: 'file' }>).name.replace('Untitled-', '')))
      .filter((n) => Number.isFinite(n))
    const name = `Untitled-${(used.length ? Math.max(...used) : 0) + 1}`
    openTab(
      { id: `untitled:${ws.id}:${ownerSid ?? ''}:${name}`, kind: 'file', title: name, name, path: '', wsId: ws.id, ownerSid, untitled: true },
      { preview: false }
    )
  }, [activeWorkspace, openTab])

  // Save the active file tab. Untitled buffers first need a location (save-as).
  const saveActiveFile = useCallback(async () => {
    const { tabs, activeId } = useTabsStore.getState()
    const tab = tabs.find((t) => t.id === activeId)
    if (!tab || tab.kind !== 'file') return
    if (tab.untitled) {
      setSaveAs(tab)
      return
    }
    // No buffer means the file was only viewed, never edited — nothing to write
    // (and writing here would truncate it, e.g. a markdown file left in preview).
    const content = bufferContent(tab.id)
    if (content === undefined) return
    const res = await window.studio.writeFile(tab.wsId, tab.path, content)
    if (res.ok) useEditorBufferStore.getState().markSaved(tab.id)
    else setError(res.error)
  }, [])

  // Write an untitled buffer to `rel` (relative to its workspace root), promote
  // it to a normal file tab, and drop the scratch buffer.
  const commitSaveAs = useCallback(
    async (tab: Extract<EditorTab, { kind: 'file' }>, rel: string) => {
      const ws = [...workspaces, ...sessionWorkspaces].find((w) => w.id === tab.wsId)
      if (!ws) {
        setError('That workspace is no longer open.')
        setSaveAs(null)
        return
      }
      const path = `${ws.rootPath.replace(/\/+$/, '')}/${rel.replace(/^\/+/, '')}`
      const content = bufferContent(tab.id) ?? ''
      const res = await window.studio.writeFile(ws.id, path, content)
      if (!res.ok) {
        setError(res.error)
        return
      }
      const newId = fileTabId(tab.ownerSid, ws.id, path)
      const buffers = useEditorBufferStore.getState()
      buffers.ensure(newId, content, false)
      buffers.markSaved(newId, content)
      openTab(
        { id: newId, kind: 'file', title: baseName(path), name: baseName(path), path, wsId: ws.id, ownerSid: tab.ownerSid },
        { preview: false }
      )
      useTabsStore.getState().close(tab.id)
      buffers.discard(tab.id)
      // Surface the new file in the tree without a manual refresh.
      useFilesRefreshStore.getState().bump(ws.id)
      setSaveAs(null)
    },
    [workspaces, sessionWorkspaces, openTab]
  )

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey) return
      if (e.key === 'n' || e.key === 'N') {
        e.preventDefault()
        newFile()
      } else if (e.key === 's' || e.key === 'S') {
        const st = useTabsStore.getState()
        if (st.tabs.find((t) => t.id === st.activeId)?.kind === 'file') {
          e.preventDefault()
          saveActiveFile()
        }
      }
    }
    window.addEventListener('keydown', onKey, { capture: true })
    return () => window.removeEventListener('keydown', onKey, { capture: true })
  }, [newFile, saveActiveFile])

  const createSession = useCallback(async (ws: ProjectInfo, text: string) => {
    try {
      const meta = await window.studio.acp.createSession(ws.rootPath, ws.host ?? null)
      openTab({ id: chatTabId(meta.id), kind: 'chat', title: 'Claude Code', sid: meta.id, wsId: ws.id })
      useTabsStore.getState().close(newChatTabId(ws.id))
      await window.studio.acp.prompt(meta.id, [{ type: 'text', text }])
    } catch (err: any) {
      setError(err?.message || String(err))
    }
  }, [openTab])

  const openLocal = useCallback(async () => {
    setError(null)
    const result = await window.studio.openLocalProject()
    if (!result.ok) return setError(result.error)
    if (result.data) addWorkspace(result.data)
  }, [addWorkspace])

  // Permanently end a session on the engine. Its removal from the pushed session
  // list prunes the chat tab and its stale prefs via the effect above.
  const deleteSession = useCallback(async (sid: string) => {
    try {
      await window.studio.acp.kill(sid)
    } catch (err: any) {
      setError(err?.message || String(err))
    }
  }, [])

  const closeWorkspace = useCallback(
    async (wsId: string) => {
      await window.studio.closeProject(wsId)
      setWorkspaces((ws) => ws.filter((w) => w.id !== wsId))
      pruneWorkspace(wsId)
    },
    [pruneWorkspace]
  )

  // Disconnect an SSH host: tear down its engine/connection and drop everything
  // scoped to it. Its live sessions disappear from the pushed list (which prunes
  // their chat tabs); its discovered projects vanish on the next scan.
  const disconnectRemote = useCallback(async (host: string) => {
    await window.studio.sshDisconnect(host)
    setRemoteHosts((hs) => hs.filter((h) => h !== host))
    setWorkspaces((ws) => ws.filter((w) => (w.host ?? null) !== host))
    setSessionWorkspaces((ws) => ws.filter((w) => (w.host ?? null) !== host))
    refreshProjects()
  }, [refreshProjects])

  // Re-establish a disconnected host from its saved credentials (the sidebar's
  // Reconnect action). Mark it reconnecting for immediate feedback; a success
  // flips it to 'connected' via the engine-status event (and re-scans projects),
  // a failure drops it back to 'lost'.
  const reconnectRemote = useCallback(async (host: string) => {
    setHostStatus(`ssh:${host}`, 'reconnecting')
    setRemoteHosts((hs) => (hs.includes(host) ? hs : [...hs, host]))
    const res = await window.studio.reconnectSsh(host)
    if (!res.ok) {
      setHostStatus(`ssh:${host}`, 'lost')
      setError(res.error)
    }
  }, [setHostStatus])

  const activeBarVisible = useViewPrefsStore((s) => s.activeBarVisible)
  const rosterWidth = useViewPrefsStore((s) => s.rosterWidth)
  const setRosterWidth = useViewPrefsStore((s) => s.setRosterWidth)

  // The session named in the title bar: the one whose tabs are on screen.
  const titleSession = activeSid ? (sessions.find((s) => s.id === activeSid) ?? null) : null
  const titleSessionWsId =
    tabs.find((t) => t.kind === 'chat' && t.sid === activeSid)?.wsId ?? null

  // Without the sessions sidebar, the right panel (files/git) docks on the left
  // in its place and the left toggle drives it.
  const sideVisible = SESSIONS_SIDEBAR ? leftVisible : rightVisible
  const rightPanel = (
    <aside
      className={`panel panel-right ${SESSIONS_SIDEBAR ? '' : 'docked-left'}`}
      style={{ width: rightWidth }}
    >
      <RightPanel
        project={activeWorkspace}
        selection={selection}
        onSelect={onSelect}
        tab={SESSIONS_SIDEBAR ? undefined : panelTab}
        activeSid={activeSid}
      />
    </aside>
  )

  return (
    <div className="app">
      <TitleBar
        activeWorkspace={activeWorkspace}
        leftVisible={sideVisible}
        rightVisible={SESSIONS_SIDEBAR ? rightVisible : null}
        onToggleLeft={() => (SESSIONS_SIDEBAR ? setLeftVisible(!leftVisible) : setRightVisible(!rightVisible))}
        onToggleRight={() => setRightVisible(!rightVisible)}
        showBoard={SESSIONS_SIDEBAR}
        boardOpen={boardOpen}
        boardBadge={boardNeedsCount}
        onToggleBoard={() => setBoardOpen((v) => !v)}
        sessions={sessions}
        session={titleSession}
        sessionWsId={activeWorkspace?.id ?? titleSessionWsId}
        onOpenSessionSwitcher={() => setSessionSwitcherOpen(true)}
        onNewSession={() => {
          setPaletteStep('targets')
          setPaletteHost(undefined)
          setPaletteOpen(true)
        }}
        onDeleteSession={deleteSession}
        maximized={maximized}
        onToggleMaximize={toggleMaximize}
      />
      {/* Who needs you, then who's running, by face, under the title bar. On
          the board (which shows everyone) it only appears while something
          needs you. */}
      <RunningBar
        sessions={sessions}
        currentSid={titleSession?.id ?? null}
        onBoard={boardOpen}
        onSelectSession={(sid) => {
          setBoardOpen(false)
          openChat(sid)
        }}
        onDeleteSession={deleteSession}
      />
      {newAgentOpen && (
        <NewAgentDialog
          remoteHosts={remoteHosts}
          onCancel={() => setNewAgentOpen(false)}
          onCreated={(meta) => {
            setNewAgentOpen(false)
            setBoardOpen(false)
            openTab({ id: chatTabId(meta.id), kind: 'chat', title: 'Claude Code', sid: meta.id, wsId: '' })
          }}
        />
      )}
      <AgentSettingsDialog />
      <AgentTransferDialogs remoteHosts={remoteHosts} onOpenAgent={(c) => void openAgentChat(c)} />
      <DeleteAgentDialog />
      {error && (
        <Banner tone="error" onDismiss={() => setError(null)}>
          {error}
        </Banner>
      )}
      <div className="panels">
        {!SESSIONS_SIDEBAR && !maximized && (
          <ActivityBar
            boardOpen={boardOpen}
            boardBadge={boardNeedsCount}
            onToggleBoard={() => setBoardOpen((v) => !v)}
            tab={panelTab}
            panelVisible={rightVisible}
            onSelect={(t) => {
              // VS Code: the active view's icon toggles the panel; another shows
              // it. Either way, picking a view leaves the board.
              if (boardOpen) {
                setBoardOpen(false)
                setPanelTab(t)
                setRightVisible(true)
              } else if (t === panelTab && rightVisible) setRightVisible(false)
              else {
                setPanelTab(t)
                setRightVisible(true)
              }
            }}
            remoteHosts={remoteHosts}
            engineStatus={engineStatus}
            onOpenSsh={() => setSshDialogOpen(true)}
            onDisconnectRemote={disconnectRemote}
            onReconnectRemote={reconnectRemote}
            onNewAgent={() => setNewAgentOpen(true)}
          />
        )}
        {!SESSIONS_SIDEBAR && rightVisible && !maximized && (
          <>
            {rightPanel}
            <Sash
              onResizeStart={() => (dragBase.current = rightWidth)}
              onResize={(d) => setRightWidth(clampWidth(dragBase.current + d))}
            />
          </>
        )}
        {SESSIONS_SIDEBAR && leftVisible && !maximized && (
          <>
            <aside className="panel panel-left" style={{ width: leftWidth }}>
              <SessionsPanel
                sessions={sessions}
                projects={projects}
                remoteHosts={remoteHosts}
                engineStatus={engineStatus}
                activeSid={activeSid}
                onSelectSession={openChat}
                onOpenConversation={openConversation}
                onNewSessionFlow={() => {
                  setPaletteStep('targets')
                  setPaletteHost(undefined)
                  setPaletteOpen(true)
                }}
                onDeleteSession={deleteSession}
                onOpenLocal={openLocal}
                onOpenSsh={() => setSshDialogOpen(true)}
                onDisconnectRemote={disconnectRemote}
                onReconnectRemote={reconnectRemote}
              />
            </aside>
            <Sash
              onResizeStart={() => (dragBase.current = leftWidth)}
              onResize={(d) => setLeftWidth(clampWidth(dragBase.current + d))}
            />
          </>
        )}
        <main className="panel panel-center">
          <EditorArea
            workspaces={workspaces}
            sessionWorkspaces={sessionWorkspaces}
            onCreateSession={createSession}
            onPickFolder={openLocal}
          />
        </main>
        {/* Who's running or waiting on you, by face. The board shows everyone,
            so the roster only appears outside it. */}
        {!SESSIONS_SIDEBAR && !boardOpen && activeBarVisible && !maximized && (
          <>
            <Sash
              onResizeStart={() => (dragBase.current = clampRosterWidth(rosterWidth))}
              onResize={(d) => setRosterWidth(clampRosterWidth(dragBase.current - d))}
            />
            <SessionRoster
              width={clampRosterWidth(rosterWidth)}
              sessions={sessions}
              currentSid={titleSession?.id ?? null}
              onSelectSession={openChat}
              onDeleteSession={deleteSession}
              onOpenBoard={() => setBoardOpen(true)}
              onNewAgent={() => setNewAgentOpen(true)}
              onOpenAgent={(c) => void openAgentChat(c)}
            />
          </>
        )}
        {SESSIONS_SIDEBAR && rightVisible && !maximized && (
          <>
            <Sash
              onResizeStart={() => (dragBase.current = rightWidth)}
              onResize={(d) => setRightWidth(clampWidth(dragBase.current - d))}
            />
            {rightPanel}
          </>
        )}
        {boardOpen && (
          <SessionsBoard
            sessions={sessions}
            remoteHosts={remoteHosts}
            engineStatus={engineStatus}
            activeSid={activeSid}
            onSelectSession={(sid) => {
              setBoardOpen(false)
              openChat(sid)
            }}
            onNewSessionOnHost={(host) => {
              setPaletteStep('targets')
              setPaletteHost({ host })
              setPaletteOpen(true)
            }}
            onOpenSsh={() => setSshDialogOpen(true)}
            onDisconnectRemote={disconnectRemote}
            onReconnectRemote={reconnectRemote}
            onDeleteSession={deleteSession}
            onClose={() => setBoardOpen(false)}
          />
        )}
      </div>
      <StatusBar
        usageTarget={usageTargetOf(
          activeChatMeta ?? sessions.find((s) => s.id === activeSid),
          activeWorkspace?.host ?? null
        )}
        activeWorkspace={activeWorkspace}
        leftWidth={SESSIONS_SIDEBAR ? leftWidth : ACTIVITY_BAR_WIDTH + (rightVisible ? rightWidth : 0)}
        rightWidth={rightWidth}
        leftVisible={SESSIONS_SIDEBAR ? leftVisible : true}
        rightVisible={SESSIONS_SIDEBAR && rightVisible}
        maximized={maximized}
      />
      {sshDialogOpen && (
        <SshDialog
          onConnected={(host) => {
            setSshDialogOpen(false)
            setRemoteHosts((hs) => (hs.includes(host) ? hs : [...hs, host]))
            setError(null)
          }}
          onCancel={() => setSshDialogOpen(false)}
        />
      )}
      {quickOpen && (
        <QuickOpen
          workspaces={activeWorkspace ? [activeWorkspace] : []}
          onSelect={onSelect}
          onClose={() => setQuickOpen(false)}
        />
      )}
      {paletteOpen && (
        <CommandPalette
          workspaces={workspaces}
          projects={projects}
          sessions={sessions}
          remoteHosts={remoteHosts}
          onCreateSession={newSessionAt}
          onBrowseLocal={browseLocalForSession}
          onGoToSession={() => {
            setPaletteOpen(false)
            setSessionSwitcherOpen(true)
          }}
          onOpenBoard={() => {
            setPaletteOpen(false)
            setBoardOpen(true)
          }}
          initialStep={paletteStep}
          hostFilter={paletteHost}
          onClose={() => setPaletteOpen(false)}
        />
      )}
      {sessionSwitcherOpen && (
        <SessionSwitcher
          sessions={sessions}
          onSelect={openChat}
          onClose={() => setSessionSwitcherOpen(false)}
        />
      )}
      {folderPickerHost !== null && (
        <RemoteFolderPicker
          host={folderPickerHost}
          onOpen={(info) => {
            addWorkspace(info)
            setFolderPickerHost(null)
            setError(null)
          }}
          onCancel={() => setFolderPickerHost(null)}
        />
      )}
      {saveAs && (
        <PromptDialog
          title="Save As"
          placeholder="e.g. notes/todo.md — relative to the workspace"
          submitLabel="Save"
          onSubmit={(rel) => commitSaveAs(saveAs, rel)}
          onCancel={() => setSaveAs(null)}
        />
      )}
      <Toasts />
    </div>
  )
}
