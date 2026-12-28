// Wire contract between the Electron processes and the engine. These mirror
// engine/src/acp/types.ts (the server-side copy) — duplicated deliberately, as a
// process-boundary contract, so the app never imports engine source for types.

export type ClaudeStatus = 'idle' | 'working' | 'waiting'

export interface SessionMeta {
  id: string
  name: string
  /** True once the name is user-owned (explicit at create, or a manual rename),
   *  so Claude's generated title no longer overrides it. */
  titleLocked?: boolean
  cwd: string
  /** Host the session runs on: "user@host" for ssh, null/absent for local.
   *  Decorated in the main process when merging engines; not set by the engine. */
  host?: string | null
  mode: 'acp'
  status: 'running' | 'suspended' | 'exited'
  claudeStatus?: ClaudeStatus
  schedule?: SessionSchedule
  acpSessionId?: string | null
  createdAt: string
  lastAttachedAt?: string | null
  resumedAt?: string
  exitCode?: number
  /** The controller session: the one local session that gets the agent-studio
   *  MCP tools to see and drive the others. */
  controller?: boolean
  /** Set on an agent's sessions: the agent whose home it runs in. */
  agentId?: string
  /** Set on an agent's task sessions: the task id. */
  agentTask?: string
  /** An agent's session whose permission mode the user picked (it then
   *  doesn't start in auto). */
  modeChosen?: boolean
  /** An agent's sessions: the Claude account they run on (ClaudeAccount.id);
   *  null/absent = the host user's own login. */
  accountId?: string | null
}

/** A persistent agent on one host (see engine/src/acp/agents.ts): a home
 *  folder with its role and memory, talked to through a front-chat session. */
export interface AgentInfo {
  id: string
  name: string
  /** One-line description given at creation ('' when none). */
  role: string
  /** Absolute home folder on its host. */
  home: string
  createdAt: string
  /** The session the user talks to it in, when one exists. */
  frontSid?: string | null
  /** False until the setup interview has written ROLE.md. */
  setupDone: boolean
  /** Host it lives on: "user@host", or null for local. Decorated in main. */
  host?: string | null
  /** Folders on its host its sessions may use besides its home (older engines omit it). */
  allowedFolders?: string[]
  /** Its sessions may use the GitHub CLI with the host user's gh login. */
  allowGh?: boolean
  /** The Claude account its sessions run on; null/absent = the host user's own login. */
  accountId?: string | null
  /** Its tasks not finished yet (older engines omit it). */
  openTasks?: number
}

/** Agent settings the user can change after creation. */
export interface AgentSettings {
  allowedFolders?: string[]
  allowGh?: boolean
  accountId?: string | null
}

/** manifest.json of an agent archive (engine/src/acp/agent-archive.ts). */
export interface AgentArchiveManifest {
  format: 'agent-studio-agent'
  version: number
  exportedAt: string
  engineVersion: string
  source: { hostname: string; label: string | null; home: string }
  includesHistory: boolean
  agent: {
    id: string
    name: string
    role: string
    createdAt: string
    allowedFolders: string[]
    allowGh: boolean
    accountId: string | null
    accountName: string | null
    setupDone: boolean
  }
  permissions: { ask: string[]; deny: string[] }
  /** The app's data: { character?: { name, role, look } }. */
  app: Record<string, unknown> | null
}

/** An engine's preview of importing an archive on its host. */
export interface AgentImportPreview {
  manifest: AgentArchiveManifest
  suggestedName: string
  nameTaken: boolean
  folders: { path: string; exists: boolean }[]
  accountMatch: string | null
  files: number
  bytes: number
}

/** What the import / copy dialog works on: an archive staged on a target host. */
export interface AgentImportStage extends AgentImportPreview {
  /** The target host's agent names (for the name check). */
  takenNames: string[]
}

export interface AgentImportOptions {
  name?: string
  accountId?: string | null
  allowedFolders?: string[]
  allowGh?: boolean
}

/** A Claude login on one host an agent can run on (engine/src/acp/accounts.ts). */
export interface ClaudeAccount {
  id: string
  name: string
  /** Its Claude config folder on the host. */
  configDir: string
  createdAt: string
  loggedIn: boolean
  email?: string | null
}

export interface SessionCron {
  /** Job id as reported by CronCreate (the tool-call id when unparseable). */
  id: string
  /** 5-field cron expression, in local time. */
  schedule: string
  /** false = fires once then auto-deletes. */
  recurring: boolean
  /** The prompt the job will submit (truncated). */
  prompt?: string
  /** Fire time (ms epoch) when a one-shot's expression pins one. */
  at?: number
}

/** Future work a session has armed for itself: a self-paced `/loop`
 *  (ScheduleWakeup) or session-scoped cron jobs (`/loop <interval>`, one-shot
 *  reminders — CronCreate). Derived from the tool stream, since neither ACP nor
 *  the SDK reports it; in-memory only, because the CLI keeps these jobs in the
 *  adapter process and loses them when it restarts. Absent = nothing armed. */
export interface SessionSchedule {
  /** A self-paced `/loop` waiting on its next wake-up. */
  loop?: { delaySeconds?: number; reason?: string; at?: number }
  /** Live cron jobs, in creation order. */
  crons: SessionCron[]
}

/** One thread event or transient state update for a session. */
export type AcpEvent = { type: string; seq?: number; [k: string]: any }

/** Context-window occupancy for a session, from the adapter's usage_update. */
export interface AcpUsage {
  /** Tokens occupying the context window after the latest turn. */
  used: number
  /** Total context window size in tokens. */
  size: number
  /** Cumulative session cost, when the adapter reports it. */
  cost?: { amount: number; currency: string } | null
}

/** One rate-limit window from the Anthropic OAuth usage endpoint. */
/** One MCP server a session loaded, as the SDK reports it at the start of a
 *  turn. status is 'connected' | 'failed' | 'needs-auth' | 'pending' |
 *  'disabled' (kept a string so newer values pass through); source is where it
 *  is configured ('user', 'project', 'local', 'plugin', 'sdk', …) when known. */
export interface AcpMcpServer {
  name: string
  status: string
  source?: string
}

export interface AcpUsageWindow { utilization: number; resets_at: string }
/** Subscription usage across the account's rate-limit windows. */
export interface AcpUsageData {
  five_hour?: AcpUsageWindow | null
  seven_day?: AcpUsageWindow | null
  seven_day_opus?: AcpUsageWindow | null
  seven_day_sonnet?: AcpUsageWindow | null
  extra_usage?: {
    is_enabled: boolean
    monthly_limit: number
    used_credits: number
    utilization: number | null
    currency: string
    disabled_reason: string | null
  } | null
}
/** Claude account details from `claude auth status --json`. */
export interface AcpAccount {
  authMethod?: string
  email?: string
  orgName?: string
  subscriptionType?: string
  [k: string]: any
}
/** Account + subscription usage for one engine host. */
export interface AcpUsageDetail { account: AcpAccount | null; usage: AcpUsageData | null }

export interface AcpSnapshot {
  events: AcpEvent[]
  claudeStatus?: ClaudeStatus
  acpSessionId: string | null
  modeState?: any
  availableCommands?: any[]
  model?: string | null
  modelState?: any
  effortState?: any
  usage?: AcpUsage | null
  /** null until the session's first turn reports its MCP servers. */
  mcpServers?: AcpMcpServer[] | null
  schedule?: SessionSchedule | null
  loading?: boolean
  /** First seq of the adapter that produced this snapshot. Held events below it
   *  are from before a restart and are discarded. */
  seqBase?: number
}

export interface AcpConversation {
  sessionId: string
  title: string | null
  mtime: number
  /** Log size in bytes. From a session's listConversations; older engines omit it. */
  size?: number
  /** Prompts the user typed in it. From a session's listConversations; older engines omit it. */
  prompts?: number
}

/** A project folder discovered on a host with its resumable conversations. */
export interface ProjectConversations {
  /** Absolute project root on its host. */
  cwd: string
  /** Display name — the folder basename of cwd. */
  name: string
  /** Host the project lives on: "user@host" for ssh, null/absent for local.
   *  Decorated in the main process when merging engines. */
  host?: string | null
  conversations: AcpConversation[]
}

/** Payload pushed on the 'acp:event' channel (main → renderer). */
export interface AcpEventPayload {
  sid: string
  event: AcpEvent
}

// ── skills ────────────────────────────────────────────────────────────────────

/** Where a skill lives. `library` is the app-owned store on the local machine;
 *  `pending` is the local staging area a Scan collects into, awaiting the user's
 *  approval before it joins the library; `host`/`project` skills come from a
 *  host's engine. */
export type SkillScope = 'library' | 'pending' | 'host' | 'project'

/** A skill directory (SKILL.md + resources) discovered somewhere. Mirrors the
 *  engine's SkillRef; the main process decorates `host` (null = local). */
export interface SkillRef {
  /** Stable id: `${host ?? 'local'}:${scope}:${dir}`. */
  id: string
  name: string
  description: string
  scope: SkillScope
  /** "user@host" for ssh, null for the local machine / library. */
  host?: string | null
  /** Project root, when scope === 'project'. */
  projectPath?: string
  /** Absolute skill directory on its host. */
  dir: string
  resources: { rel: string; size: number }[]
  mtime: number
  invalid?: boolean
  /** Library skills only: in the curated "active" set, i.e. the subset offered
   *  for injection in a session's Skills tab. Absent/false for host sources. */
  active?: boolean
  /** Pending skills only: the host/project source a Scan staged it from. */
  origin?: { host: string | null; scope: SkillScope; dir: string; projectPath?: string }
}

/** One file within a skill: `text` for text files, `base64` for binary ones. */
export interface SkillFile {
  rel: string
  size: number
  binary: boolean
  text?: string
  base64?: string
  truncated?: boolean
}

/** A skill's files (SKILL.md first, then resources). */
export interface SkillFiles {
  files: SkillFile[]
}

/** Aggregated skills across the library and every connected host, plus which
 *  hosts couldn't be scanned (disconnected/unreachable), so the UI can show them
 *  greyed with a Reconnect action. */
export interface SkillsListing {
  skills: SkillRef[]
  /** Skills a Scan staged for review; they join `skills` only once approved. */
  pending: SkillRef[]
  /** Host keys ("local" | "ssh:user@host") that failed to scan this pass. */
  unreachable: string[]
  /** Absolute path of the app-owned library on this machine, so the UI can show
   *  (and open) where skill folders actually live. */
  root: string
}

// ── agent-studio MCP relay ────────────────────────────────────────────────────

/** A tool call from a session's agent-studio MCP server, relayed by its engine
 *  to the app to carry out (only the app can see every host). */
export interface StudioRequest {
  id: string
  /** The session whose agent made the call. */
  callerSid: string
  tool: string
  args: Record<string, unknown>
}

/** The app's answer to a StudioRequest: text for the agent, or an error. */
export interface StudioResult {
  text: string
  isError?: boolean
}

// ── engine client module shape (dynamically imported in the main process) ─────

export interface Disposable { dispose(): void }
export type EventFn<T> = (listener: (e: T) => void) => Disposable

export interface ISessionManagerClient {
  list(): Promise<SessionMeta[]>
  listProjects(): Promise<ProjectConversations[]>
  /** `extraCwd` also scans that folder's .claude/skills even when it has no
   *  conversations yet (e.g. a new worktree). Older engines ignore it. */
  listSkills(extraCwd?: string): Promise<SkillRef[]>
  readSkill(dir: string): Promise<SkillFiles>
  /** `accountId`: one of the host's Claude accounts; omitted = the host
   *  user's own login. Older engines ignore it. */
  getUsage(accountId?: string | null): Promise<AcpUsageDetail>
  create(opts: { cwd: string; name?: string }): Promise<SessionMeta>
  snapshot(sid: string): Promise<AcpSnapshot | null>
  prompt(sid: string, blocks: any[]): Promise<void>
  cancel(sid: string): Promise<void>
  permissionResponse(sid: string, requestId: string, optionId: string | null): Promise<void>
  elicitationResponse(sid: string, requestId: string, response: unknown): Promise<void>
  setMode(sid: string, modeId: string): Promise<void>
  setModel(sid: string, modelId: string): Promise<void>
  setEffort(sid: string, effortId: string): Promise<void>
  listConversations(sid: string): Promise<AcpConversation[]>
  newConversation(sid: string): Promise<void>
  resumeConversation(sid: string, sessionId: string): Promise<void>
  rename(sid: string, name: string): Promise<SessionMeta | null>
  regenerateTitle(sid: string): Promise<SessionMeta | null>
  kill(sid: string): Promise<boolean>
  restart(sid: string): Promise<boolean>
  /** Make a session the controller (null = none); returns the ids whose role changed. */
  setController(sid: string | null): Promise<string[]>
  listAgents(): Promise<AgentInfo[]>
  createAgent(opts: { name: string; role?: string } & AgentSettings): Promise<{ agent: AgentInfo; session: SessionMeta }>
  openAgent(id: string): Promise<SessionMeta>
  deleteAgent(id: string): Promise<boolean>
  listAccounts(): Promise<ClaudeAccount[]>
  createAccount(name: string): Promise<ClaudeAccount>
  removeAccount(id: string): Promise<boolean>
  accountLoginCommand(id: string): Promise<string>
  /** Updates an agent's settings; returns its live idle sessions to restart. */
  updateAgent(id: string, settings: AgentSettings): Promise<{ agent: AgentInfo; restart: string[] }>
  /** Moving agents between hosts (engine/src/acp/agent-transfer.ts); older engines reject these. */
  exportAgent(
    id: string,
    options?: { includeHistory?: boolean; sourceLabel?: string | null; app?: Record<string, unknown> | null }
  ): Promise<{ token: string; size: number; fileName: string; manifest: AgentArchiveManifest; skipped: string[] }>
  readTransfer(token: string, offset: number, length: number): Promise<string>
  closeTransfer(token: string): Promise<boolean>
  beginImport(): Promise<string>
  writeImport(token: string, data: string): Promise<number>
  inspectImport(token: string): Promise<AgentImportPreview>
  importAgent(token: string, options?: AgentImportOptions): Promise<AgentInfo>
  /** Claim a relayed agent-studio MCP call before acting; false = another app has it. */
  studioClaim(id: string): Promise<boolean>
  studioRespond(id: string, result: StudioResult): Promise<void>
  onDidChangeSessions: EventFn<SessionMeta[]>
  onSessionEvent(sid: string): EventFn<AcpEvent>
  onStudioRequest: EventFn<StudioRequest>
}

export interface EngineConnection { getChannel(name: string): any; dispose(): void }

export interface EngineModule {
  ensureDaemon(opts?: { nodePath?: string; studioMcp?: boolean }): Promise<void>
  connect(path: string, clientId: string): Promise<EngineConnection>
  /** Build a client over any duplex stream — used for the SSH tunnel. */
  connectOverStream(stream: NodeJS.ReadWriteStream, clientId: string): EngineConnection
  createSessionManagerClient(channel: any): ISessionManagerClient
  SOCKET_PATH: string
  SESSION_MANAGER_CHANNEL: string
  /** Display version. */
  VERSION: string
  /** Full identity, VERSION+BUILD_ID (build id = content hash of the engine).
   *  Keys the daemon socket and the remote install dir. */
  ENGINE_ID: string
}
