// The agent-studio MCP server, attached to the controller session only (see
// SessionManager._mcpServers). It lets that session's agent see and drive the
// other sessions in Agent Studio — on every host, not just this one — so you
// can ask it to check on, prompt, or start others.
//
// Claude Code spawns this as a stdio MCP server on the session's own host. It
// only defines the tools: each call is relayed over the daemon socket to the
// desktop app (SessionManager.studioRequest), which is connected to every host
// and does the actual work. MCP's stdio transport is newline-delimited JSON-RPC,
// small enough to speak directly rather than pull in the SDK.
//
// With AGENT_STUDIO_AGENT_ID set it is instead an agent's `agent` server, given
// to that agent's front chat: task tools, answered by the engine on this host
// itself (SessionManager.agentRequest → agent-tasks.ts), so they work on SSH
// hosts and while the app is closed.

import * as net from 'net';
import * as readline from 'readline';
import { connectOverStream } from './connect-socket.js';
import { SESSION_MANAGER_CHANNEL, createSessionManagerClient, type ISessionManagerClient } from './channels/session-manager.js';
import { SOCKET_PATH, VERSION } from './constants.js';

const CALLER_SID = process.env.AGENT_STUDIO_SID || '';
const SOCKET = process.env.AGENT_STUDIO_SOCKET || SOCKET_PATH;
const AGENT_ID = process.env.AGENT_STUDIO_AGENT_ID || '';
// An isolated agent's front chat: its task tools go over this narrow socket
// (acp/agent-socket.ts), as the daemon socket isn't in its box.
const AGENT_SOCKET = process.env.AGENT_STUDIO_AGENT_SOCKET || '';

const sessionId = { type: 'string', description: 'The session id, from list_sessions.' };
const timeout = {
  type: 'integer',
  minimum: 1,
  maximum: 1800,
  description: 'How long to wait, in seconds (default 300, max 1800).',
};

const TOOLS = [
  {
    name: 'list_sessions',
    description:
      'List Agent Studio sessions across all connected hosts (this machine and SSH hosts): id, name, host, project folder, and status ' +
      '(needs_you = waiting for an answer or stopped, running = working on a turn, scheduled = will wake itself later, idle). ' +
      'Your own session is marked "(this session)".',
    inputSchema: {
      type: 'object',
      properties: {
        status: {
          type: 'array',
          items: { type: 'string', enum: ['needs_you', 'running', 'scheduled', 'idle'] },
          description: 'Only include sessions in these states.',
        },
        host: { type: 'string', description: 'Only include sessions on this host: "local" or "user@host".' },
      },
    },
  },
  {
    name: 'read_session',
    description:
      "Read another session's recent conversation: the user prompts, the agent's replies, the tools it ran, and anything it is waiting on " +
      '(a permission prompt or question).',
    inputSchema: {
      type: 'object',
      properties: {
        session_id: sessionId,
        turns: { type: 'integer', minimum: 1, maximum: 20, description: 'How many recent turns to include (default 3).' },
      },
      required: ['session_id'],
    },
  },
  {
    name: 'send_prompt',
    description:
      'Send a message to another session, as if the user typed it there (it is labelled as coming from your session). ' +
      'Fails if that session is in the middle of a turn — use wait_for_session first. Set wait=true to block until it ' +
      'finishes the turn and get its reply.',
    inputSchema: {
      type: 'object',
      properties: {
        session_id: sessionId,
        message: { type: 'string', description: 'What to send.' },
        wait: { type: 'boolean', description: 'Wait for the turn to finish and return the reply (default false).' },
        timeout_seconds: timeout,
      },
      required: ['session_id', 'message'],
    },
  },
  {
    name: 'wait_for_session',
    description:
      'Wait until a session stops working — it finished its turn, or needs an answer from the user — then return its latest reply.',
    inputSchema: {
      type: 'object',
      properties: { session_id: sessionId, timeout_seconds: timeout },
      required: ['session_id'],
    },
  },
  {
    name: 'create_session',
    description:
      'Start a new Agent Studio session in a folder on a connected host, optionally with a first message. ' +
      'It appears on the user\'s board like any other session.',
    inputSchema: {
      type: 'object',
      properties: {
        cwd: { type: 'string', description: 'Absolute folder on that host to run the session in.' },
        host: { type: 'string', description: 'Host to run on: "local" (default) or "user@host" from list_sessions.' },
        name: { type: 'string', description: 'Session name (default: generated from the conversation).' },
        message: { type: 'string', description: 'First message to send.' },
        wait: { type: 'boolean', description: 'With a message: wait for the first turn to finish and return the reply.' },
        timeout_seconds: timeout,
      },
      required: ['cwd'],
    },
  },
  {
    name: 'cancel_turn',
    description: "Stop another session's current turn (like the user pressing Stop).",
    inputSchema: { type: 'object', properties: { session_id: sessionId }, required: ['session_id'] },
  },
];

const taskId = { type: 'string', description: 'The task id, from start_task or list_tasks.' };

const AGENT_TOOLS = [
  {
    name: 'start_task',
    description:
      'Start a task: a separate Claude session that works on one piece of work while you carry on here. With repo, it runs in a ' +
      'new git worktree on its own branch (a URL is cloned into your home first, or fetched if already cloned), so it never touches ' +
      "the user's checkout or other tasks. With folder, it runs directly in that folder. With neither, it gets an empty scratch folder. " +
      'You get a message in this chat when it finishes its turn or needs the user.',
    inputSchema: {
      type: 'object',
      properties: {
        title: { type: 'string', description: 'Short name for the task, e.g. "Fix login redirect".' },
        instructions: {
          type: 'string',
          description: 'A full brief: the task starts with your role and memory, but none of this conversation. Say what to do, what done looks like, and what to report.',
        },
        repo: { type: 'string', description: 'A git URL, or an absolute path to a repository on this host.' },
        base: { type: 'string', description: "Branch or commit to start from (default: origin's default branch, else the repository's current branch)." },
        branch: { type: 'string', description: 'Branch name for the worktree (default: generated). An existing branch is checked out to continue work on it.' },
        folder: { type: 'string', description: 'Absolute folder to work in directly, instead of a repo worktree.' },
        wait: { type: 'boolean', description: 'Wait for its first turn to finish and return the reply (default false).' },
        timeout_seconds: timeout,
      },
      required: ['title', 'instructions'],
    },
  },
  {
    name: 'list_tasks',
    description: 'Your tasks with their status (working, waiting for the user, idle, session closed), folder and branch.',
    inputSchema: {
      type: 'object',
      properties: { include_finished: { type: 'boolean', description: 'Also list finished tasks.' } },
    },
  },
  {
    name: 'read_task',
    description: "Read a task's recent conversation: the messages it got, its replies, the tools it ran, and anything it is waiting on.",
    inputSchema: {
      type: 'object',
      properties: {
        task_id: taskId,
        turns: { type: 'integer', minimum: 1, maximum: 20, description: 'How many recent turns to include (default 3).' },
      },
      required: ['task_id'],
    },
  },
  {
    name: 'message_task',
    description: 'Send a follow-up message to a task that is idle. Set wait=true to wait for its reply.',
    inputSchema: {
      type: 'object',
      properties: {
        task_id: taskId,
        message: { type: 'string' },
        wait: { type: 'boolean', description: 'Wait for the turn to finish and return the reply (default false).' },
        timeout_seconds: timeout,
      },
      required: ['task_id', 'message'],
    },
  },
  {
    name: 'wait_for_task',
    description: 'Wait until a task stops working, then return its latest reply. Usually unnecessary: you are messaged when it stops.',
    inputSchema: { type: 'object', properties: { task_id: taskId, timeout_seconds: timeout }, required: ['task_id'] },
  },
  {
    name: 'finish_task',
    description:
      "Close a task once its work is pushed, merged or abandoned: ends its session and removes its worktree. The branch is kept. " +
      'Refuses if the worktree has uncommitted changes, unless discard_changes is true.',
    inputSchema: {
      type: 'object',
      properties: {
        task_id: taskId,
        keep_worktree: { type: 'boolean', description: 'Keep the worktree folder (default false).' },
        discard_changes: { type: 'boolean', description: 'Remove the worktree even with uncommitted changes.' },
      },
      required: ['task_id'],
    },
  },
];

const AGENT_INSTRUCTIONS =
  'Your task tools. Do real work in tasks, each a separate session (in its own git worktree for a repository), and keep this ' +
  'chat for talking with the user. Permission prompts in tasks go to the user.';

const INSTRUCTIONS =
  'Agent Studio runs many Claude sessions side by side, on this machine and on SSH hosts. You are the controller session: ' +
  'these tools let you see and drive the others — list them, read what they have been doing, send them messages, wait ' +
  'for them, or start new ones. The other sessions cannot message you back. Permission prompts in other sessions still ' +
  'go to the user — you cannot approve them.';

// ── daemon connection (lazy, reused across calls) ──────────────────────────────

let client: Promise<ISessionManagerClient> | null = null;
function sessionManager(): Promise<ISessionManagerClient> {
  if (!client) {
    client = new Promise<ISessionManagerClient>((resolve, reject) => {
      const socket = net.createConnection(SOCKET);
      socket.once('connect', () => {
        const conn = connectOverStream(socket, `studio-mcp-${CALLER_SID || process.pid}`);
        resolve(createSessionManagerClient(conn.getChannel(SESSION_MANAGER_CHANNEL)));
      });
      socket.once('error', (err) => { client = null; reject(err); });
      socket.once('close', () => { client = null; });
    });
  }
  return client;
}

// ── isolated front chat: the task-tools socket ────────────────────────────────

let agentConn: Promise<net.Socket> | null = null;
const agentWaiting = new Map<number, (r: { isError?: boolean; text: string }) => void>();
let agentNextId = 1;

function agentSocket(): Promise<net.Socket> {
  if (!agentConn) {
    agentConn = new Promise<net.Socket>((resolve, reject) => {
      const socket = net.createConnection(AGENT_SOCKET);
      let buf = '';
      socket.setEncoding('utf8');
      socket.on('data', (chunk: string) => {
        buf += chunk;
        let nl: number;
        while ((nl = buf.indexOf('\n')) >= 0) {
          const line = buf.slice(0, nl);
          buf = buf.slice(nl + 1);
          let msg: any;
          try { msg = JSON.parse(line); } catch { continue; }
          const done = agentWaiting.get(msg?.id);
          if (done) { agentWaiting.delete(msg.id); done({ isError: !!msg.isError, text: String(msg.text ?? '') }); }
        }
      });
      socket.once('connect', () => resolve(socket));
      socket.once('error', (err) => { agentConn = null; reject(err); });
      socket.once('close', () => {
        agentConn = null;
        for (const [, done] of agentWaiting) done({ isError: true, text: 'Agent Studio engine connection closed.' });
        agentWaiting.clear();
      });
    });
  }
  return agentConn;
}

async function agentSocketRequest(tool: string, args: Record<string, unknown>): Promise<{ isError?: boolean; text: string }> {
  const socket = await agentSocket();
  const id = agentNextId++;
  return new Promise((resolve) => {
    agentWaiting.set(id, resolve);
    socket.write(JSON.stringify({ id, tool, args }) + '\n');
  });
}

// ── JSON-RPC over stdio ───────────────────────────────────────────────────────

const send = (msg: unknown): void => { process.stdout.write(JSON.stringify(msg) + '\n'); };
const reply = (id: unknown, result: unknown): void => send({ jsonrpc: '2.0', id, result });
const fail = (id: unknown, code: number, message: string): void => send({ jsonrpc: '2.0', id, error: { code, message } });

async function handle(msg: any): Promise<void> {
  const { id, method, params } = msg;
  const isRequest = id !== undefined && id !== null;
  switch (method) {
    case 'initialize':
      return reply(id, {
        protocolVersion: params?.protocolVersion || '2025-06-18',
        capabilities: { tools: {} },
        serverInfo: { name: AGENT_ID ? 'agent' : 'agent-studio', version: VERSION },
        instructions: AGENT_ID ? AGENT_INSTRUCTIONS : INSTRUCTIONS,
      });
    case 'ping':
      return reply(id, {});
    case 'tools/list':
      return reply(id, { tools: AGENT_ID ? AGENT_TOOLS : TOOLS });
    case 'tools/call': {
      const name = params?.name;
      if (!(AGENT_ID ? AGENT_TOOLS : TOOLS).some((t) => t.name === name)) return fail(id, -32602, `Unknown tool: ${name}`);
      try {
        const res = AGENT_ID && AGENT_SOCKET
          ? await agentSocketRequest(name, params?.arguments || {})
          : AGENT_ID
            ? await (await sessionManager()).agentRequest(CALLER_SID, name, params?.arguments || {})
            : await (await sessionManager()).studioRequest(CALLER_SID, name, params?.arguments || {});
        return reply(id, { content: [{ type: 'text', text: res.text }], isError: !!res.isError });
      } catch (err: any) {
        return reply(id, {
          content: [{ type: 'text', text: `Agent Studio engine unreachable: ${err?.message || err}` }],
          isError: true,
        });
      }
    }
    default:
      // Notifications (initialized, cancelled, …) need no answer.
      if (isRequest) fail(id, -32601, `Method not found: ${method}`);
  }
}

const rl = readline.createInterface({ input: process.stdin });
rl.on('line', (line) => {
  if (!line.trim()) return;
  let msg: any;
  try { msg = JSON.parse(line); } catch { return fail(null, -32700, 'Parse error'); }
  void handle(msg);
});
rl.on('close', () => process.exit(0));
