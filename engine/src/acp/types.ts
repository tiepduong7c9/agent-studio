// Shared shapes for the ACP session engine. The event/update payloads are kept
// loose here (typed richly on the renderer side); the engine only routes them.

export type ClaudeStatus = 'idle' | 'working' | 'waiting';

export interface SessionMeta {
  id: string;
  name: string;
  /** True once the name is user-owned (explicit at create, or a manual rename),
   *  so Claude's generated title no longer overrides it. */
  titleLocked?: boolean;
  cwd: string;
  mode: 'acp';
  status: 'running' | 'suspended' | 'exited';
  claudeStatus?: ClaudeStatus;
  schedule?: SessionSchedule;
  acpSessionId?: string | null;
  createdAt: string;
  lastAttachedAt?: string | null;
  resumedAt?: string;
  exitCode?: number;
  /** The controller session: the one session (on the desktop app's machine)
   *  that gets the agent-studio MCP tools to see and drive the others. */
  controller?: boolean;
  /** Set on an agent's sessions: the agent (see agents.ts) whose home this
   *  session runs in and whose role and memory its system prompt carries. */
  agentId?: string;
  /** Set on an agent's task sessions: the task id (in the agent's tasks.json). */
  agentTask?: string;
  /** Set on an agent's session once the user picks a permission mode for it:
   *  it then keeps that mode instead of starting in auto. */
  modeChosen?: boolean;
  /** The Claude account (accounts.ts) an agent's session runs on; null/absent =
   *  the host user's own login. Not stored: list() fills it in from the agent. */
  accountId?: string | null;
}

export interface SessionCron {
  /** Job id as reported by CronCreate (the tool-call id when unparseable). */
  id: string;
  /** 5-field cron expression, in local time. */
  schedule: string;
  /** false = fires once then auto-deletes. */
  recurring: boolean;
  /** The prompt the job will submit (truncated). */
  prompt?: string;
  /** Fire time (ms epoch) when a one-shot's expression pins one. */
  at?: number;
}

/** Future work a session has armed for itself: a self-paced `/loop`
 *  (ScheduleWakeup) or session-scoped cron jobs (`/loop <interval>`, one-shot
 *  reminders — CronCreate). Derived from the tool stream, since neither ACP nor
 *  the SDK reports it; in-memory only, because the CLI keeps these jobs in the
 *  adapter process and loses them when it restarts. Absent = nothing armed. */
export interface SessionSchedule {
  /** A self-paced `/loop` waiting on its next wake-up. */
  loop?: { delaySeconds?: number; reason?: string; at?: number };
  /** Live cron jobs, in creation order. */
  crons: SessionCron[];
}

// One thread event or transient state update fanned out to attached clients.
export type AcpEvent = { type: string; seq?: number; [k: string]: any };

/** Context-window occupancy for a session, from the adapter's usage_update. */
export interface AcpUsage {
  /** Tokens occupying the context window after the latest turn. */
  used: number;
  /** Total context window size in tokens. */
  size: number;
  /** Cumulative session cost, when the adapter reports it. */
  cost?: { amount: number; currency: string } | null;
}

/** One rate-limit window from the Anthropic OAuth usage endpoint. */
export interface AcpUsageWindow { utilization: number; resets_at: string }
/** Subscription usage across the account's rate-limit windows. */
export interface AcpUsageData {
  five_hour?: AcpUsageWindow | null;
  seven_day?: AcpUsageWindow | null;
  seven_day_opus?: AcpUsageWindow | null;
  seven_day_sonnet?: AcpUsageWindow | null;
  extra_usage?: {
    is_enabled: boolean;
    monthly_limit: number;
    used_credits: number;
    utilization: number | null;
    currency: string;
    disabled_reason: string | null;
  } | null;
}
/** Claude account details from `claude auth status --json`. */
export interface AcpAccount {
  authMethod?: string;
  email?: string;
  orgName?: string;
  subscriptionType?: string;
  [k: string]: any;
}
/** Account + subscription usage for one engine host. */
export interface AcpUsageDetail { account: AcpAccount | null; usage: AcpUsageData | null }

export interface AcpSnapshot {
  events: AcpEvent[];
  claudeStatus?: ClaudeStatus;
  acpSessionId: string | null;
  modeState?: any;
  availableCommands?: any[];
  model?: string | null;
  modelState?: any;
  effortState?: any;
  usage?: AcpUsage | null;
  schedule?: SessionSchedule | null;
  loading?: boolean;
}

export interface AcpConversation {
  sessionId: string;
  title: string | null;
  mtime: number;
  /** Log size in bytes (listConversations only). */
  size?: number;
  /** Prompts the user typed in it (listConversations only). */
  prompts?: number;
}

/** A project folder discovered on disk with its resumable conversations. */
export interface ProjectConversations {
  /** Absolute project root (read from the logs, not the lossy dir encoding). */
  cwd: string;
  /** Display name — the folder basename of cwd. */
  name: string;
  /** Host the project lives on; decorated in the main process (null = local). */
  host?: string | null;
  conversations: AcpConversation[];
}

/** A tool call from a session's agent-studio MCP server, relayed to the
 *  connected desktop app (which can see every host) to carry out. */
export interface StudioRequest {
  id: string;
  /** The session whose agent made the call. */
  callerSid: string;
  tool: string;
  args: Record<string, unknown>;
}

/** The app's answer to a StudioRequest: text for the agent, or an error. */
export interface StudioResult {
  text: string;
  isError?: boolean;
}

export interface CreateSessionOptions {
  name?: string;
  cwd: string;
  /** Run as this agent's session (internal: set by createAgent/openAgent). */
  agentId?: string;
  /** With agentId: run as that agent's task (internal: set by start_task). */
  agentTask?: string;
}

/** Where a skill lives. `library` is the app-owned store (main process only);
 *  the engine only ever reports `host` and `project` skills. */
export type SkillScope = 'library' | 'host' | 'project';

/** A skill directory (SKILL.md + resources) discovered on a host. */
export interface SkillRef {
  /** Stable id `${scope}:${dir}`; the main process prepends the host. */
  id: string;
  /** Skill name (frontmatter `name`, falling back to the folder name). */
  name: string;
  /** Frontmatter `description` ('' when absent). */
  description: string;
  scope: SkillScope;
  /** Host the skill lives on; decorated in the main process (null = local). */
  host?: string | null;
  /** Project root, when scope === 'project'. */
  projectPath?: string;
  /** Absolute skill directory on its host. */
  dir: string;
  /** Resource files under the skill dir (excludes SKILL.md), posix-relative. */
  resources: { rel: string; size: number }[];
  mtime: number;
  /** SKILL.md is missing usable frontmatter — still listed, flagged for repair. */
  invalid?: boolean;
}

/** One file within a skill: `text` for text files, `base64` for binary ones. */
export interface SkillFile {
  rel: string;
  size: number;
  binary: boolean;
  text?: string;
  base64?: string;
  /** True when the file exceeded the read cap and `text`/`base64` is a prefix. */
  truncated?: boolean;
}

/** A skill's files (SKILL.md first, then resources) for the viewer/editor. */
export interface SkillFiles { files: SkillFile[] }
