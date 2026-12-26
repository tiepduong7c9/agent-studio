// A stand-in for @agentclientprotocol/claude-agent-acp: an ACP agent on stdio
// that needs no Claude login or network. The test harness installs it as that
// package inside a sandboxed copy of the engine, so the daemon spawns it exactly
// like the real adapter (`node <pkg>/dist/index.js`).
//
// Behaviour is driven by the prompt text (first text block):
//   "permission"  → a tool call that asks for permission; reports the answer
//   "slow"        → streams nothing until cancelled; stopReason 'cancelled'
//   "title: X"    → writes an ai-title record "X" into the transcript
//   "usage"       → sends a usage_update (context window)
//   "error"       → the prompt request fails with a JSON-RPC error
//   anything else → replies "Echo: <text>" in two chunks
// Every turn ends with SDK state notifications (running → idle) the way the
// real adapter forwards them (`_claude/sdkMessage`), so status is authoritative.
//
// Transcripts are written where Claude Code keeps them:
//   $CLAUDE_CONFIG_DIR/projects/<cwd with non-alphanumerics → '-'>/<sessionId>.jsonl
// so the engine's listConversations / listProjects / model refresh can read them.

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { Readable, Writable } from 'node:stream';
import { randomUUID } from 'node:crypto';
import { AgentSideConnection, ndJsonStream } from '@agentclientprotocol/sdk';

const MODES = {
  currentModeId: 'default',
  availableModes: [
    { id: 'default', name: 'Default', description: 'Ask before edits' },
    { id: 'acceptEdits', name: 'Accept Edits', description: 'Auto-accept edits' },
    { id: 'plan', name: 'Plan', description: 'Plan only' },
    { id: 'auto', name: 'Auto', description: 'Auto mode' },
  ],
};
const MODELS = [
  { value: 'fake-sonnet', name: 'Fake Sonnet', description: 'test model' },
  { value: 'fake-opus', name: 'Fake Opus', description: 'bigger test model' },
];
const EFFORTS = [
  { value: 'low', name: 'Low' },
  { value: 'high', name: 'High' },
];

const configDir = process.env.CLAUDE_CONFIG_DIR || path.join(os.homedir(), '.claude');
const sessions = new Map(); // sessionId -> { cwd, model, effort, mode, pendingCancel }

function configOptions(s) {
  return [
    { id: 'model', type: 'select', category: 'model', name: 'Model', currentValue: s.model, options: MODELS },
    { id: 'effort', type: 'select', category: 'thought_level', name: 'Effort', currentValue: s.effort, options: EFFORTS },
  ];
}

function transcript(s, sessionId) {
  const dir = path.join(configDir, 'projects', s.cwd.replace(/[^a-zA-Z0-9]/g, '-'));
  fs.mkdirSync(dir, { recursive: true });
  return path.join(dir, `${sessionId}.jsonl`);
}
function record(s, sessionId, obj) {
  fs.appendFileSync(transcript(s, sessionId), JSON.stringify({ ...obj, sessionId, cwd: s.cwd }) + '\n');
}

const input = Readable.toWeb(process.stdin);
const output = Writable.toWeb(process.stdout);
let conn;

const sdkState = (state) => conn.extNotification('_claude/sdkMessage', { message: { type: 'system', subtype: 'session_state_changed', state } });
const update = (sessionId, u) => conn.sessionUpdate({ sessionId, update: u });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const agent = {
  async initialize() {
    return { protocolVersion: 1, agentCapabilities: { loadSession: true }, authMethods: [] };
  },
  async authenticate() { return {}; },

  async newSession(params) {
    const sessionId = randomUUID();
    const s = { cwd: params.cwd, model: MODELS[0].value, effort: 'low', mode: MODES.currentModeId };
    sessions.set(sessionId, s);
    setTimeout(() => {
      update(sessionId, { sessionUpdate: 'available_commands_update', availableCommands: [
        { name: 'compact', description: 'Compact the conversation' },
        { name: 'review', description: 'Review a PR', input: { hint: 'PR number' } },
      ] }).catch(() => {});
    }, 10);
    return { sessionId, modes: { ...MODES, currentModeId: s.mode }, configOptions: configOptions(s) };
  },

  async loadSession(params) {
    const s = { cwd: params.cwd, model: MODELS[0].value, effort: 'low', mode: MODES.currentModeId };
    const file = transcript(s, params.sessionId);
    if (!fs.existsSync(file)) {
      const e = new Error('Resource not found');
      e.code = -32002;
      throw e;
    }
    sessions.set(params.sessionId, s);
    // Replay the conversation as session/update notifications, like the real adapter.
    for (const line of fs.readFileSync(file, 'utf8').split('\n')) {
      if (!line.trim()) continue;
      const o = JSON.parse(line);
      if (o.type === 'user') await update(params.sessionId, { sessionUpdate: 'user_message_chunk', content: { type: 'text', text: o.message.content[0].text } });
      if (o.type === 'assistant') await update(params.sessionId, { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: o.message.content[0].text } });
    }
    return { modes: { ...MODES, currentModeId: s.mode }, configOptions: configOptions(s) };
  },

  async setSessionMode(params) {
    const s = sessions.get(params.sessionId);
    if (s) s.mode = params.modeId;
    return {};
  },

  async setSessionConfigOption(params) {
    const s = sessions.get(params.sessionId);
    if (!s) throw new Error('unknown session');
    if (params.configId === 'model') s.model = params.value;
    if (params.configId === 'effort') s.effort = params.value;
    return { configOptions: configOptions(s) };
  },

  async cancel(params) {
    const s = sessions.get(params.sessionId);
    if (s?.pendingCancel) s.pendingCancel();
  },

  async prompt(params) {
    const { sessionId } = params;
    const s = sessions.get(sessionId);
    if (!s) throw new Error('unknown session');
    const text = (params.prompt.find((b) => b.type === 'text')?.text ?? '').trim();
    record(s, sessionId, { type: 'user', message: { role: 'user', content: [{ type: 'text', text }] } });
    await sdkState('running');
    let reply;
    let stopReason = 'end_turn';

    if (text === 'slow') {
      await new Promise((resolve) => { s.pendingCancel = resolve; });
      s.pendingCancel = null;
      stopReason = 'cancelled';
      reply = null;
    } else if (text === 'permission') {
      const toolCallId = `tool-${randomUUID().slice(0, 8)}`;
      await update(sessionId, { sessionUpdate: 'tool_call', toolCallId, title: 'Write hello.txt', kind: 'edit', status: 'pending', rawInput: { file_path: 'hello.txt' } });
      const res = await conn.requestPermission({
        sessionId,
        toolCall: { toolCallId, title: 'Write hello.txt', kind: 'edit', status: 'pending' },
        options: [
          { optionId: 'allow', name: 'Allow', kind: 'allow_once' },
          { optionId: 'allow_always', name: 'Always allow', kind: 'allow_always' },
          { optionId: 'reject', name: 'Reject', kind: 'reject_once' },
        ],
      });
      const answer = res.outcome.outcome === 'selected' ? res.outcome.optionId : 'cancelled';
      await update(sessionId, { sessionUpdate: 'tool_call_update', toolCallId, status: answer.startsWith('allow') ? 'completed' : 'failed',
        content: [{ type: 'content', content: { type: 'text', text: `answer=${answer}` } }] });
      reply = `Permission: ${answer}`;
      if (answer === 'cancelled') stopReason = 'cancelled';
    } else if (text.startsWith('title: ')) {
      record(s, sessionId, { type: 'ai-title', aiTitle: text.slice('title: '.length) });
      reply = 'Titled.';
    } else if (text === 'usage') {
      await update(sessionId, { sessionUpdate: 'usage_update', used: 1234, size: 200000, cost: { amount: 0.5, currency: 'USD' } });
      reply = 'Usage sent.';
    } else if (text === 'error') {
      await sdkState('idle');
      throw new Error('fake adapter failure');
    } else {
      reply = `Echo: ${text}`;
    }

    if (reply) {
      const messageId = randomUUID();
      const mid = Math.ceil(reply.length / 2);
      await update(sessionId, { sessionUpdate: 'agent_message_chunk', messageId, content: { type: 'text', text: reply.slice(0, mid) } });
      await sleep(5);
      await update(sessionId, { sessionUpdate: 'agent_message_chunk', messageId, content: { type: 'text', text: reply.slice(mid) } });
      record(s, sessionId, { type: 'assistant', message: { role: 'assistant', model: s.model, content: [{ type: 'text', text: reply }] } });
    }
    // The real SDK reports idle once the turn (and any drain) is over.
    setTimeout(() => { sdkState('idle').catch(() => {}); }, 20);
    return { stopReason };
  },
};

conn = new AgentSideConnection(() => agent, ndJsonStream(output, input));
