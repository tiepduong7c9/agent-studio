// Exposes the ACP SessionManager as a VS Code IPC channel. The server half
// (SessionManagerChannel) routes call/listen onto the manager; the client half
// (createSessionManagerClient) gives the Electron main process a typed proxy
// over an IChannel — regardless of whether that channel is local or SSH-tunneled.

import type { IChannel, IServerChannel } from '../net.js';
import type { Event } from '../net.js';
import type { SessionManager } from '../acp/session-manager.js';
import type { AgentInfo, AgentSettings, AgentTask, CreateAgentOptions } from '../acp/agents.js';
import type { ClaudeAccount } from '../acp/accounts.js';
import type { ExportOptions, ExportResult, ImportOptions, ImportPreview } from '../acp/agent-transfer.js';
import type { AcpConversation, AcpEvent, AcpSnapshot, AcpUsageDetail, CreateSessionOptions, ProjectConversations, SessionMeta, SkillFiles, SkillRef, StudioRequest, StudioResult } from '../acp/types.js';

export const SESSION_MANAGER_CHANNEL = 'sessionManager';

export class SessionManagerChannel implements IServerChannel {
  constructor(private readonly manager: SessionManager) {}

  async call(_ctx: string, command: string, arg?: any): Promise<any> {
    switch (command) {
      case 'list': return this.manager.list();
      case 'listProjects': return this.manager.listProjects();
      case 'listSkills': return this.manager.listSkills(typeof arg === 'string' ? arg : undefined);
      case 'readSkill': return this.manager.readSkill(arg as string);
      case 'getUsage': return this.manager.getUsage(typeof arg === 'string' ? arg : null);
      case 'create': return this.manager.create(arg as CreateSessionOptions);
      case 'snapshot': return this.manager.snapshot(arg as string);
      case 'prompt': this.manager.prompt(arg.sid, arg.blocks); return;
      case 'cancel': this.manager.cancel(arg as string); return;
      case 'permissionResponse': this.manager.resolvePermission(arg.sid, arg.requestId, arg.optionId); return;
      case 'elicitationResponse': this.manager.resolveElicitation(arg.sid, arg.requestId, arg.response); return;
      case 'setMode': this.manager.setMode(arg.sid, arg.modeId); return;
      case 'setModel': this.manager.setModel(arg.sid, arg.modelId); return;
      case 'setEffort': this.manager.setEffort(arg.sid, arg.effortId); return;
      case 'listConversations': return this.manager.listConversations(arg as string);
      case 'newConversation': this.manager.newConversation(arg as string); return;
      case 'resumeConversation': this.manager.resumeConversation(arg.sid, arg.sessionId); return;
      case 'rename': return this.manager.rename(arg.sid, arg.name);
      case 'regenerateTitle': return this.manager.regenerateTitle(arg as string);
      case 'kill': return this.manager.kill(arg as string);
      case 'restart': return this.manager.restart(arg as string);
      case 'setController': return this.manager.setController(arg as string | null);
      case 'listAgents': return this.manager.listAgents();
      case 'createAgent': return this.manager.createAgent(arg as CreateAgentOptions);
      case 'openAgent': return this.manager.openAgent(arg as string);
      case 'deleteAgent': return this.manager.deleteAgent(arg as string);
      case 'agentRequest': return this.manager.agentRequest(arg.callerSid, arg.tool, arg.args);
      case 'listAccounts': return this.manager.listAccounts();
      case 'createAccount': return this.manager.createAccount(arg as string);
      case 'removeAccount': return this.manager.removeAccount(arg as string);
      case 'accountLoginCommand': return this.manager.accountLoginCommand(arg as string);
      case 'updateAgent': return this.manager.updateAgent(arg.id, arg.settings);
      case 'rotateAgent': return this.manager.rotateAgent(arg as string);
      case 'listAgentTasks': return this.manager.agents.tasks(arg as string);
      case 'exportAgent': return this.manager.exportAgent(arg.id, arg.options);
      case 'readTransfer': return this.manager.readTransfer(arg.token, arg.offset, arg.length);
      case 'closeTransfer': return this.manager.closeTransfer(arg as string);
      case 'beginImport': return this.manager.beginImport();
      case 'writeImport': return this.manager.writeImport(arg.token, arg.data);
      case 'inspectImport': return this.manager.inspectImport(arg as string);
      case 'importAgent': return this.manager.importAgent(arg.token, arg.options);
      case 'studioRequest': return this.manager.studioRequest(arg.callerSid, arg.tool, arg.args);
      case 'studioClaim': return this.manager.studioClaim(arg as string);
      case 'studioRespond': this.manager.studioRespond(arg.id, arg.result); return;
      default: throw new Error(`sessionManager channel: unknown command '${command}'`);
    }
  }

  listen(_ctx: string, event: string, arg?: any): Event<any> {
    switch (event) {
      case 'onDidChangeSessions': return this.manager.onDidChangeSessions;
      case 'onSessionEvent': return this.manager.onSessionEvent(arg as string);
      case 'onStudioRequest': return this.manager.onStudioRequest;
      default: throw new Error(`sessionManager channel: no event '${event}'`);
    }
  }
}

// ── client-side proxy ─────────────────────────────────────────────────────────

export interface ISessionManagerClient {
  list(): Promise<SessionMeta[]>;
  listProjects(): Promise<ProjectConversations[]>;
  /** `extraCwd` also scans that folder's .claude/skills even when it has no
   *  conversations yet. Engines predating the argument ignore it. */
  listSkills(extraCwd?: string): Promise<SkillRef[]>;
  readSkill(dir: string): Promise<SkillFiles>;
  /** `accountId`: one of the host's Claude accounts; omitted = the host user's
   *  own login. Engines predating the argument ignore it. */
  getUsage(accountId?: string | null): Promise<AcpUsageDetail>;
  create(opts: CreateSessionOptions): Promise<SessionMeta>;
  snapshot(sid: string): Promise<AcpSnapshot | null>;
  prompt(sid: string, blocks: any[]): Promise<void>;
  cancel(sid: string): Promise<void>;
  permissionResponse(sid: string, requestId: string, optionId: string | null): Promise<void>;
  elicitationResponse(sid: string, requestId: string, response: unknown): Promise<void>;
  setMode(sid: string, modeId: string): Promise<void>;
  setModel(sid: string, modelId: string): Promise<void>;
  setEffort(sid: string, effortId: string): Promise<void>;
  listConversations(sid: string): Promise<AcpConversation[]>;
  newConversation(sid: string): Promise<void>;
  resumeConversation(sid: string, sessionId: string): Promise<void>;
  rename(sid: string, name: string): Promise<SessionMeta | null>;
  regenerateTitle(sid: string): Promise<SessionMeta | null>;
  kill(sid: string): Promise<boolean>;
  restart(sid: string): Promise<boolean>;
  /** Make a session the controller (null = none); returns the ids whose role changed. */
  setController(sid: string | null): Promise<string[]>;
  /** This host's agents. Engines that predate agents reject these calls. */
  listAgents(): Promise<AgentInfo[]>;
  /** Creates an agent and its front chat, which opens with the setup interview. */
  createAgent(opts: CreateAgentOptions): Promise<{ agent: AgentInfo; session: SessionMeta }>;
  /** The agent's front chat, starting a new one if it has none. */
  openAgent(id: string): Promise<SessionMeta>;
  /** Ends its sessions, moves its home to agents/.trash, prunes stale worktrees in outside repos. */
  deleteAgent(id: string): Promise<boolean>;
  /** An agent's task tool call, handled on this host (used by studio-mcp.js). */
  agentRequest(callerSid: string, tool: string, args: Record<string, unknown>): Promise<StudioResult>;
  /** Claude accounts on this host an agent can run on (besides the user's own login). */
  listAccounts(): Promise<ClaudeAccount[]>;
  createAccount(name: string): Promise<ClaudeAccount>;
  removeAccount(id: string): Promise<boolean>;
  /** The shell command that signs an account in (run in a terminal on this host). */
  accountLoginCommand(id: string): Promise<string>;
  /** Updates an agent's settings; returns its live idle sessions to restart. */
  updateAgent(id: string, settings: AgentSettings): Promise<{ agent: AgentInfo; restart: string[] }>;
  /** Restart an agent's front chat now, after a memory flush. False if it is busy or closed. */
  rotateAgent(id: string): Promise<boolean>;
  listAgentTasks(id: string): Promise<AgentTask[]>;
  /** Writes an agent's archive on this host (refused while it is busy); read
   *  it with readTransfer, then closeTransfer. */
  exportAgent(id: string, options?: ExportOptions): Promise<ExportResult>;
  /** Up to `length` bytes (max 4 MB) of a transfer from `offset`, base64; '' at the end. */
  readTransfer(token: string, offset: number, length: number): Promise<string>;
  closeTransfer(token: string): Promise<boolean>;
  /** Starts receiving an archive; then writeImport chunks, inspectImport, importAgent, closeTransfer. */
  beginImport(): Promise<string>;
  /** Appends a base64 chunk; returns the size so far. */
  writeImport(token: string, data: string): Promise<number>;
  /** Checks the received archive and previews the import on this host. */
  inspectImport(token: string): Promise<ImportPreview>;
  /** Imports it as a new agent (never overwrites); no front chat yet. */
  importAgent(token: string, options?: ImportOptions): Promise<AgentInfo>;
  /** Relay an agent-studio MCP tool call to the app (used by studio-mcp.js). */
  studioRequest(callerSid: string, tool: string, args: Record<string, unknown>): Promise<StudioResult>;
  /** Claim a relayed request before acting on it; false = another app has it. */
  studioClaim(id: string): Promise<boolean>;
  studioRespond(id: string, result: StudioResult): Promise<void>;
  onDidChangeSessions: Event<SessionMeta[]>;
  onSessionEvent(sid: string): Event<AcpEvent>;
  onStudioRequest: Event<StudioRequest>;
}

export function createSessionManagerClient(channel: IChannel): ISessionManagerClient {
  return {
    list: () => channel.call('list'),
    listProjects: () => channel.call('listProjects'),
    listSkills: (extraCwd) => channel.call('listSkills', extraCwd),
    readSkill: (dir) => channel.call('readSkill', dir),
    getUsage: (accountId) => channel.call('getUsage', accountId ?? undefined),
    create: (opts) => channel.call('create', opts),
    snapshot: (sid) => channel.call('snapshot', sid),
    prompt: (sid, blocks) => channel.call('prompt', { sid, blocks }),
    cancel: (sid) => channel.call('cancel', sid),
    permissionResponse: (sid, requestId, optionId) => channel.call('permissionResponse', { sid, requestId, optionId }),
    elicitationResponse: (sid, requestId, response) => channel.call('elicitationResponse', { sid, requestId, response }),
    setMode: (sid, modeId) => channel.call('setMode', { sid, modeId }),
    setModel: (sid, modelId) => channel.call('setModel', { sid, modelId }),
    setEffort: (sid, effortId) => channel.call('setEffort', { sid, effortId }),
    listConversations: (sid) => channel.call('listConversations', sid),
    newConversation: (sid) => channel.call('newConversation', sid),
    resumeConversation: (sid, sessionId) => channel.call('resumeConversation', { sid, sessionId }),
    rename: (sid, name) => channel.call('rename', { sid, name }),
    regenerateTitle: (sid) => channel.call('regenerateTitle', sid),
    kill: (sid) => channel.call('kill', sid),
    restart: (sid) => channel.call('restart', sid),
    setController: (sid) => channel.call('setController', sid),
    listAgents: () => channel.call('listAgents'),
    createAgent: (opts) => channel.call('createAgent', opts),
    openAgent: (id) => channel.call('openAgent', id),
    deleteAgent: (id) => channel.call('deleteAgent', id),
    agentRequest: (callerSid, tool, args) => channel.call('agentRequest', { callerSid, tool, args }),
    listAccounts: () => channel.call('listAccounts'),
    createAccount: (name) => channel.call('createAccount', name),
    removeAccount: (id) => channel.call('removeAccount', id),
    accountLoginCommand: (id) => channel.call('accountLoginCommand', id),
    updateAgent: (id, settings) => channel.call('updateAgent', { id, settings }),
    rotateAgent: (id) => channel.call('rotateAgent', id),
    listAgentTasks: (id) => channel.call('listAgentTasks', id),
    exportAgent: (id, options) => channel.call('exportAgent', { id, options }),
    readTransfer: (token, offset, length) => channel.call('readTransfer', { token, offset, length }),
    closeTransfer: (token) => channel.call('closeTransfer', token),
    beginImport: () => channel.call('beginImport'),
    writeImport: (token, data) => channel.call('writeImport', { token, data }),
    inspectImport: (token) => channel.call('inspectImport', token),
    importAgent: (token, options) => channel.call('importAgent', { token, options }),
    studioRequest: (callerSid, tool, args) => channel.call('studioRequest', { callerSid, tool, args }),
    studioClaim: (id) => channel.call('studioClaim', id),
    studioRespond: (id, result) => channel.call('studioRespond', { id, result }),
    onDidChangeSessions: channel.listen('onDidChangeSessions'),
    onSessionEvent: (sid) => channel.listen('onSessionEvent', sid),
    onStudioRequest: channel.listen('onStudioRequest'),
  };
}
