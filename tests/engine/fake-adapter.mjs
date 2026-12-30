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
//   "expired-login" → fails like the real adapter when the login has expired:
//                   RequestError.authRequired (-32000) with the CLI's text
//   (any prompt) while $CLAUDE_CONFIG_DIR/.fake-expired exists → the same: the
//                   login of that config folder has expired (the fake
//                   `claude auth login` removes the marker when it succeeds)
//   "demo-tools"  → thinking, tool calls (read with fenced output and a system
//                   reminder, edit with a diff, a failed command, a search) and
//                   plan updates, then a short reply (app-rs M3 demo)
//   "demo-plan"   → an ExitPlanMode-style permission whose tool call carries the
//                   plan as markdown, options without a reject kind
//   "form"        → an AskUserQuestion-style form elicitation; replies with the answer
//   "demo-images" → writes docs/shot.png and docs/diagram.svg into the session
//                   folder, a tool call that returns a screenshot image block,
//                   then markdown with images that load (file, svg, data:, https)
//                   and ones that can't, one per placeholder reason (app-rs M4)
//   "stream N"    → N small reply chunks 40 ms apart (cancellable; app-rs M5
//                   reconnect tests drop the connection / kill the daemon mid-reply)
//   "demo-big N"  → N real-shape rounds (thought, long read/command outputs, a
//                   diff, an image every 10th round, markdown with non-ASCII)
//   "demo-live N" → the same, 25 ms between updates, cancellable (stress probe)
//                   Every 25th round also has a ~130 KB command output. Both
//                   record their updates next to the transcript
//                   (<sessionId>.updates) so loadSession replays the whole
//                   turn when the session is resumed, as the real adapter
//                   replays a long conversation (app-rs load timing).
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
import zlib from 'node:zlib';
import { AgentSideConnection, RequestError, ndJsonStream } from '@agentclientprotocol/sdk';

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
  // A version-pinned id: the app's model picker tucks it under "More models"
  // (MODEL-002), and it has no effort levels (MODEL-004 hides the picker).
  { value: 'claude-opus-4-1', name: 'Opus 4.1', description: 'older model, no effort levels' },
];
const LEGACY_NO_EFFORT = new Set(['claude-opus-4-1']);
const EFFORTS = [
  { value: 'low', name: 'Low' },
  { value: 'high', name: 'High' },
];

const configDir = process.env.CLAUDE_CONFIG_DIR || path.join(os.homedir(), '.claude');
const sessions = new Map(); // sessionId -> { cwd, model, effort, mode, pendingCancel }

function configOptions(s) {
  const model = { id: 'model', type: 'select', category: 'model', name: 'Model', currentValue: s.model, options: MODELS };
  if (LEGACY_NO_EFFORT.has(s.model)) return [model];
  return [model, { id: 'effort', type: 'select', category: 'thought_level', name: 'Effort', currentValue: s.effort, options: EFFORTS }];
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
const sendUpdate = (sessionId, u) => conn.sessionUpdate({ sessionId, update: u });
const update = sendUpdate;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// The "demo-tools" turn: one of each card the thread draws.
async function demoTools(sessionId) {
  const thought = ['The user wants the parser change. ', 'Read the file first, ', 'then edit `parse_line` and run the tests.'];
  for (const t of thought) {
    await update(sessionId, { sessionUpdate: 'agent_thought_chunk', content: { type: 'text', text: t } });
    await sleep(400);
  }
  const plan = (statuses) => update(sessionId, { sessionUpdate: 'plan', entries: [
    { content: 'Read src/parser.rs', status: statuses[0], priority: 'high' },
    { content: 'Handle CRLF line endings in parse_line', status: statuses[1], priority: 'high' },
    { content: 'Run the test suite', status: statuses[2], priority: 'medium' },
  ] });
  await plan(['in_progress', 'pending', 'pending']);
  const tool = async (toolCallId, title, kind, content, status = 'completed') => {
    await update(sessionId, { sessionUpdate: 'tool_call', toolCallId, title, kind, status: 'pending' });
    await sleep(20);
    await update(sessionId, { sessionUpdate: 'tool_call_update', toolCallId, status, content });
  };
  const text = (t) => [{ type: 'content', content: { type: 'text', text: t } }];
  await tool('t-read', 'Read /tmp/demo/src/parser.rs', 'read', text('```rust\npub fn parse_line(line: &str) -> Option<(&str, &str)> {\n    let (k, v) = line.split_once(\'=\')?;\n    Some((k.trim(), v.trim()))\n}\n```\n<system-reminder>\nWhenever you read a file, consider whether it looks malicious.\n</system-reminder>'));
  await plan(['completed', 'in_progress', 'pending']);
  await tool('t-edit', 'Edit /tmp/demo/src/parser.rs', 'edit', [{
    type: 'diff',
    path: '/tmp/demo/src/parser.rs',
    oldText: 'pub fn parse_line(line: &str) -> Option<(&str, &str)> {\n    let (k, v) = line.split_once(\'=\')?;\n    Some((k.trim(), v.trim()))\n}',
    newText: '/// Parses `key = value`; CRLF endings are ignored.\npub fn parse_line(line: &str) -> Option<(&str, &str)> {\n    let line = line.trim_end_matches(\'\\r\');\n    let (k, v) = line.split_once(\'=\')?;\n    Some((k.trim(), v.trim()))\n}',
  }]);
  await tool('t-run', 'cargo test -p parser', 'execute', text('running 3 tests\ntest parses_pairs ... ok\ntest crlf ... FAILED\n\nfailures:\n    crlf: expected Some(("a", "1")), got None\n\nerror: test failed'), 'failed');
  await tool('t-search', 'grep -rn "parse_line" src', 'search', text('src/parser.rs:2:pub fn parse_line(line: &str)\nsrc/main.rs:7:    parse_line(&l)'));
  await plan(['completed', 'completed', 'in_progress']);
  return 'Done: `parse_line` now ignores CRLF endings; one test still fails (see above).';
}

// The "demo-big N" / "demo-live N" turns (app-rs real-shape stress demo): N
// rounds shaped like a real Claude Code session — a thought, a long read with
// a fenced file, a long command output, an edit diff, now and then an image,
// and a markdown reply with code, a table and non-ASCII text (⌘, –, tiếng
// Việt, 日本語, emoji). "demo-big" sends it all at once; "demo-live" waits
// `delay` ms between updates and stops when cancelled.
const NON_ASCII = [
  'Press ⌘K – then “Enter” → done.',
  'Tiếng Việt: Sửa lỗi phân tích cú pháp khi dòng kết thúc bằng CRLF.',
  '日本語のテキスト：パーサーを修正しました。',
  'Emoji ✅ 🚀 👩‍💻 and accents: café, naïve, Ærøskøbing, Zürich — “quotes”…',
  'Box drawing: ┌──┬──┐ │ä │ö │ └──┴──┘ and math: ∑ x² ≤ ∞ ± √2',
];
// Slices by code point, so no lone surrogate halves end up on the wire.
const cut = (s, a, b) => Array.from(s).slice(a, b).join('');
async function demoBig(sessionId, n, delay = 0, isCancelled = () => false) {
  const pause = () => (delay ? sleep(delay) : Promise.resolve());
  // Recorded for loadSession's replay (one JSON update per line).
  const s = sessions.get(sessionId);
  const replayFile = s && transcript(s, sessionId).replace(/\.jsonl$/, '.updates');
  let recorded = 0;
  const update = (sid, u) => {
    if (replayFile) {
      fs.appendFileSync(replayFile, JSON.stringify(u) + '\n');
      recorded++;
    }
    return sendUpdate(sid, u);
  };
  const text = (t) => [{ type: 'content', content: { type: 'text', text: t } }];
  let last = '';
  for (let r = 1; r <= n && !isCancelled(); r++) {
    const na = NON_ASCII[r % NON_ASCII.length];
    await update(sessionId, { sessionUpdate: 'agent_thought_chunk', content: { type: 'text', text: `Round ${r}: ${na} Check the file, then run the tests.` } });
    await pause();
    const lines = Array.from({ length: 120 + (r % 5) * 40 }, (_, i) => `    let v${i} = parse_line("k${i} = ${cut(na, 0, 12)}"); // ${i}`);
    await update(sessionId, { sessionUpdate: 'tool_call', toolCallId: `big-read-${r}`, title: `Read /tmp/demo/src/mod_${r}.rs`, kind: 'read', status: 'pending' });
    await update(sessionId, { sessionUpdate: 'tool_call_update', toolCallId: `big-read-${r}`, status: 'completed', content: text('```rust\nfn round_' + r + '() {\n' + lines.join('\n') + '\n}\n```') });
    await pause();
    // Every 25th round a very long output (~130 KB), like a full build log.
    const outLines = r % 25 === 0 ? 3000 : 400;
    const out = Array.from({ length: outLines }, (_, i) => `test m${r}::case_${i} ... ${i % 97 === 5 ? 'FAILED — ' + na : 'ok'}`).join('\n');
    await update(sessionId, { sessionUpdate: 'tool_call', toolCallId: `big-run-${r}`, title: `cargo test -p mod_${r} -- --nocapture`, kind: 'execute', status: 'pending' });
    await update(sessionId, { sessionUpdate: 'tool_call_update', toolCallId: `big-run-${r}`, status: r % 7 === 3 ? 'failed' : 'completed', content: text(out) });
    await pause();
    await update(sessionId, { sessionUpdate: 'tool_call', toolCallId: `big-edit-${r}`, title: `Edit /tmp/demo/src/mod_${r}.rs`, kind: 'edit', status: 'pending' });
    await update(sessionId, { sessionUpdate: 'tool_call_update', toolCallId: `big-edit-${r}`, status: 'completed', content: [{
      type: 'diff', path: `/tmp/demo/src/mod_${r}.rs`,
      oldText: lines.slice(0, 30).join('\n'),
      newText: lines.slice(0, 30).map((l, i) => (i % 4 === 0 ? `${l} // ${na}` : l)).join('\n'),
    }] });
    await pause();
    if (r % 10 === 0) {
      await update(sessionId, { sessionUpdate: 'tool_call', toolCallId: `big-shot-${r}`, title: 'Screenshot http://localhost:5173', kind: 'fetch', status: 'pending' });
      await update(sessionId, { sessionUpdate: 'tool_call_update', toolCallId: `big-shot-${r}`, status: 'completed', content: [
        { type: 'content', content: { type: 'image', mimeType: 'image/png', data: demoPng(320, 180, r * 7).toString('base64') } },
      ] });
      await pause();
    }
    last = [
      `### Round ${r} – ${na}`,
      '',
      `I changed \`round_${r}\` in src/mod_${r}.rs and ran the tests (${r % 7 === 3 ? '1 failure' : 'all green'}).`,
      '',
      '| File | Change | Note |',
      '|---|---|---|',
      `| src/mod_${r}.rs | +${r % 13} −${r % 5} | ${cut(na, 0, 20)} |`,
      `| README.md | docs | “${cut(na, -12)}” |`,
      '',
      '```ts',
      `export function round${r}(s: string): string {`,
      `  return s.replace(/\\r$/, '') + ' – ${r}'; // ⌘`,
      '}',
      '```',
      '',
      `- [x] ${na}`,
      `- [ ] Follow-up for round ${r}`,
    ].join('\n');
    const messageId = randomUUID();
    const mid = Math.ceil(Array.from(last).length / 2);
    await update(sessionId, { sessionUpdate: 'agent_message_chunk', messageId, content: { type: 'text', text: cut(last, 0, mid) } });
    await pause();
    await update(sessionId, { sessionUpdate: 'agent_message_chunk', messageId, content: { type: 'text', text: cut(last, mid) } });
    await pause();
  }
  return { last, recorded };
}

// A gradient PNG with a few bands (no image library: zlib + a CRC table).
const CRC = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
function crc32(buf) {
  let c = 0xffffffff;
  for (const b of buf) c = CRC[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function demoPng(w, h, hue = 0) {
  const raw = Buffer.alloc((w * 3 + 1) * h);
  for (let y = 0; y < h; y++) {
    const row = y * (w * 3 + 1);
    for (let x = 0; x < w; x++) {
      const band = Math.floor((x / w) * 6) % 2 === 0 ? 1 : 0.8;
      raw[row + 1 + x * 3] = Math.round((40 + (x / w) * 180 + hue) % 256 * band);
      raw[row + 2 + x * 3] = Math.round((60 + (y / h) * 150) * band);
      raw[row + 3 + x * 3] = Math.round((200 - (x / w) * 80 + hue / 2) % 256);
    }
  }
  const chunk = (type, data) => {
    const len = Buffer.alloc(4); len.writeUInt32BE(data.length);
    const body = Buffer.concat([Buffer.from(type), data]);
    const crc = Buffer.alloc(4); crc.writeUInt32BE(crc32(body));
    return Buffer.concat([len, body, crc]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0); ihdr.writeUInt32BE(h, 4); ihdr[8] = 8; ihdr[9] = 2;
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk('IHDR', ihdr), chunk('IDAT', zlib.deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]);
}

const DEMO_SVG = `<svg xmlns="http://www.w3.org/2000/svg" width="360" height="120" viewBox="0 0 360 120">
<rect width="360" height="120" rx="10" fill="#1e2430"/>
<rect x="20" y="35" width="90" height="50" rx="6" fill="#3a6ea5"/><text x="65" y="65" font-size="14" text-anchor="middle" fill="#fff" font-family="sans-serif">engine</text>
<rect x="250" y="35" width="90" height="50" rx="6" fill="#4f8a5b"/><text x="295" y="65" font-size="14" text-anchor="middle" fill="#fff" font-family="sans-serif">app-rs</text>
<path d="M115 60 H245" stroke="#c8ccd4" stroke-width="3" marker-end="url(#a)"/>
<defs><marker id="a" markerWidth="8" markerHeight="8" refX="6" refY="4" orient="auto"><path d="M0 0 L8 4 L0 8 z" fill="#c8ccd4"/></marker></defs>
</svg>`;

// The "demo-images" turn (app-rs M4): one image of each source and one per
// placeholder reason.
async function demoImages(sessionId, cwd) {
  fs.mkdirSync(path.join(cwd, 'docs'), { recursive: true });
  fs.writeFileSync(path.join(cwd, 'docs', 'shot.png'), demoPng(480, 270, 0));
  fs.writeFileSync(path.join(cwd, 'docs', 'diagram.svg'), DEMO_SVG);
  const toolCallId = 't-shot';
  await update(sessionId, { sessionUpdate: 'tool_call', toolCallId, title: 'Screenshot https://example.com', kind: 'fetch', status: 'pending' });
  await sleep(20);
  await update(sessionId, { sessionUpdate: 'tool_call_update', toolCallId, status: 'completed', content: [
    { type: 'content', content: { type: 'image', mimeType: 'image/png', data: demoPng(320, 200, 90).toString('base64') } },
    { type: 'content', content: { type: 'text', text: 'Saved a 320×200 screenshot.' } },
  ] });
  const dot = demoPng(24, 24, 160).toString('base64');
  return [
    "Here's the screenshot I saved in the project:",
    '',
    '![Project screenshot](docs/shot.png)',
    '',
    'The architecture diagram (SVG): ![Architecture](docs/diagram.svg "Diagram") and a tiny data URI:',
    '',
    `![dot](data:image/png;base64,${dot})`,
    '',
    'From the web:',
    '',
    '![PNG transparency demo](https://upload.wikimedia.org/wikipedia/commons/4/47/PNG_transparency_demonstration_1.png)',
    '',
    "These can't show:",
    '',
    '![a](http://example.com/x.png)',
    '',
    '![b](/etc/hosts.png)',
    '',
    '![c](~/x.png)',
    '',
    '![d](docs/missing.png)',
  ].join('\n');
}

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
    // A demo-big turn's assistant line stands for all of its recorded updates.
    const replayFile = file.replace(/\.jsonl$/, '.updates');
    const recorded = fs.existsSync(replayFile) ? fs.readFileSync(replayFile, 'utf8').split('\n').filter((l) => l.trim()) : [];
    for (const line of fs.readFileSync(file, 'utf8').split('\n')) {
      if (!line.trim()) continue;
      const o = JSON.parse(line);
      if (o.type === 'user') await update(params.sessionId, { sessionUpdate: 'user_message_chunk', content: { type: 'text', text: o.message.content[0].text } });
      if (o.type === 'assistant' && o.demoBig) {
        for (const u of recorded.splice(0, o.demoBig)) await update(params.sessionId, JSON.parse(u));
      } else if (o.type === 'assistant') {
        await update(params.sessionId, { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: o.message.content[0].text } });
      }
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
    const expired = fs.existsSync(path.join(configDir, '.fake-expired'));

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
    } else if (text === 'demo-tools') {
      reply = await demoTools(sessionId);
    } else if (text === 'demo-images') {
      reply = await demoImages(sessionId, s.cwd);
    } else if (/^demo-(big|live) \d+$/.test(text)) {
      // Replies are streamed inside demoBig; only the transcript gets the last one.
      const [kind, count] = text.slice('demo-'.length).split(' ');
      let cancelled = false;
      s.pendingCancel = () => { cancelled = true; };
      const { last, recorded } = await demoBig(sessionId, Number(count), kind === 'live' ? 25 : 0, () => cancelled);
      s.pendingCancel = null;
      // demoBig: how many recorded updates loadSession replays in place of this line.
      record(s, sessionId, { type: 'assistant', demoBig: recorded, message: { role: 'assistant', model: s.model, content: [{ type: 'text', text: last }] } });
      if (cancelled) stopReason = 'cancelled';
      reply = null;
    } else if (text === 'demo-plan') {
      const toolCallId = `plan-${randomUUID().slice(0, 8)}`;
      const plan = '## Plan: syntax highlighting\n\n1. Add `studio_core::highlight` (syntect, fancy-regex)\n2. Cache results per view; resume while streaming\n3. Colour tokens from `ui::theme`\n\n| Step | Risk |\n|---|---|\n| syntaxes | binary size |\n| streaming | re-highlight cost |';
      await update(sessionId, { sessionUpdate: 'tool_call', toolCallId, title: 'Ready to code?', kind: 'think', status: 'pending' });
      const res = await conn.requestPermission({
        sessionId,
        toolCall: { toolCallId, title: 'Ready to code?', kind: 'think', status: 'pending', content: [{ type: 'content', content: { type: 'text', text: plan } }] },
        options: [
          { optionId: 'acceptEdits', name: 'Yes, and auto-accept edits', kind: 'allow_always' },
          { optionId: 'default', name: 'Yes, and manually approve edits', kind: 'allow_once' },
          { optionId: 'plan', name: 'No, keep planning', kind: 'reject_once' },
        ],
      });
      const answer = res.outcome.outcome === 'selected' ? res.outcome.optionId : 'cancelled';
      await update(sessionId, { sessionUpdate: 'tool_call_update', toolCallId, status: answer === 'cancelled' ? 'cancelled' : 'completed' });
      reply = `Plan answer: ${answer}`;
      if (answer === 'cancelled') stopReason = 'cancelled';
    } else if (text === 'form') {
      const meta = (description) => ({ '_claude/askUserQuestionOption': { description } });
      const res = await conn.createElicitation({
        sessionId,
        mode: 'form',
        message: 'A couple of questions before I start:',
        requestedSchema: {
          type: 'object',
          properties: {
            question_0: { type: 'string', title: 'Which highlighter should the chat use?', oneOf: [
              { const: 'syntect', title: 'syntect', _meta: meta('pure Rust, bundled Sublime syntaxes') },
              { const: 'tree-sitter', title: 'tree-sitter — C grammars, more precise' },
            ] },
            question_1: { type: 'array', title: 'Which platforms should I test?', description: 'Pick any', items: { anyOf: [
              { const: 'macOS', title: 'macOS' },
              { const: 'Linux', title: 'Linux' },
            ] } },
            question_1_other: { type: 'string', title: 'Anything else?', description: 'Optional note' },
          },
        },
      });
      reply = `Form answer: ${JSON.stringify(res)}`;
    } else if (/^stream \d+$/.test(text)) {
      // Many small chunks, 40 ms apart, so a client can drop its connection or
      // have the daemon killed mid-reply (app-rs M5 reconnect tests); cancellable.
      const n = Number(text.slice('stream '.length));
      const messageId = randomUUID();
      let cancelled = false;
      s.pendingCancel = () => { cancelled = true; };
      const parts = [];
      for (let i = 1; i <= n && !cancelled; i++) {
        const part = `chunk ${i} `;
        parts.push(part);
        await update(sessionId, { sessionUpdate: 'agent_message_chunk', messageId, content: { type: 'text', text: part } });
        await sleep(40);
      }
      s.pendingCancel = null;
      record(s, sessionId, { type: 'assistant', message: { role: 'assistant', model: s.model, content: [{ type: 'text', text: parts.join('') }] } });
      if (cancelled) stopReason = 'cancelled';
      reply = null;
    } else if (text === 'usage') {
      await update(sessionId, { sessionUpdate: 'usage_update', used: 1234, size: 200000, cost: { amount: 0.5, currency: 'USD' } });
      reply = 'Usage sent.';
    } else if (expired || text === 'expired-login') {
      await sdkState('idle');
      throw RequestError.authRequired(undefined, 'Login expired · Run /login to sign in again, or re-authenticate your Anthropic profile');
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
