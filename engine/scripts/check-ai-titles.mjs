// Checks the transcript scan behind the /resume picker (src/acp/ai-titles.cjs
// and AcpSession.listConversations): titles, prompt counts (long lines, chunk
// boundaries, appends) and that a session reads its own Claude config dir.
// Run: npm run check:ai-titles  (works in a temp dir; no adapter is spawned)

import assert from 'assert/strict';
import fs from 'fs';
import os from 'os';
import path from 'path';
import { createRequire } from 'module';

const require = createRequire(import.meta.url);
const { readProjectTitles } = require('../src/acp/ai-titles.cjs');
const AcpSession = require('../src/acp/acp-session.cjs');

const root = fs.mkdtempSync(path.join(os.tmpdir(), 'check-ai-titles-'));
const cwd = '/work/my-project';
const configDir = path.join(root, 'account-a');
const projectDir = path.join(configDir, 'projects', cwd.replace(/[^a-zA-Z0-9]/g, '-'));
fs.mkdirSync(projectDir, { recursive: true });

const rec = (o) => JSON.stringify({ parentUuid: null, isSidechain: false, userType: 'external', cwd, sessionId: 'x', ...o });
const prompt = (text, extra = {}) => rec({ type: 'user', message: { role: 'user', content: text }, ...extra });
const toolResult = () => rec({ type: 'user', message: { role: 'user', content: [{ tool_use_id: 'toolu_1', type: 'tool_result', content: 'ok' }] } });
const assistant = (text) => rec({ type: 'assistant', message: { role: 'assistant', model: 'claude', content: [{ type: 'text', text }] } });

const A = 'aaaaaaaa-0000-4000-8000-000000000001';
const B = 'bbbbbbbb-0000-4000-8000-000000000002';
const fileA = path.join(projectDir, `${A}.jsonl`);
const fileB = path.join(projectDir, `${B}.jsonl`);

const bigPaste = 'x'.repeat(40 * 1024);        // > the 16 KB title-line cap
const hugeOutput = 'y'.repeat(1536 * 1024);    // spans the 1 MB read chunks
fs.writeFileSync(fileA, [
  prompt('first question'),
  assistant('answer'),
  toolResult(),
  rec({ type: 'user', isSidechain: true, message: { role: 'user', content: 'subagent task' } }),
  prompt('Base directory for this skill: …', { isMeta: true }),
  assistant(hugeOutput),
  prompt(bigPaste),
  JSON.stringify({ type: 'ai-title', sessionId: A, aiTitle: 'Fix the login bug' }),
  prompt('third question'),
].join('\n') + '\n');
fs.writeFileSync(fileB, prompt('only one') + '\n');
fs.utimesSync(fileA, new Date(1000), new Date(1000));
fs.utimesSync(fileB, new Date(2000), new Date(2000));

{
  const { files, titles } = await readProjectTitles(projectDir);
  const byId = new Map(files.map((f) => [f.sessionId, f]));
  assert.equal(titles.get(A), 'Fix the login bug');
  assert.equal(byId.get(A).prompts, 3, 'typed prompts only: not tool results, sidechains or meta lines');
  assert.equal(byId.get(B).prompts, 1);
  assert.equal(byId.get(A).size, fs.statSync(fileA).size);
}

// Appends are picked up incrementally, including a line split across scans.
{
  const line = prompt('fourth question');
  fs.appendFileSync(fileA, line.slice(0, 20));
  let { files } = await readProjectTitles(projectDir);
  assert.equal(files.find((f) => f.sessionId === A).prompts, 3, 'an unfinished line is not counted yet');
  fs.appendFileSync(fileA, line.slice(20) + '\n' + toolResult() + '\n');
  ({ files } = await readProjectTitles(projectDir));
  assert.equal(files.find((f) => f.sessionId === A).prompts, 4);
  fs.utimesSync(fileA, new Date(1000), new Date(1000));
}

// A session lists its own config dir's transcripts (an agent's account), newest
// first, with the first prompt standing in for a missing title.
{
  const s = new AcpSession({ cwd, env: { ...process.env, CLAUDE_CONFIG_DIR: configDir } });
  const list = await s.listConversations();
  assert.deepEqual(list.map((c) => c.sessionId), [B, A]);
  assert.equal(list[0].title, 'only one');
  assert.equal(list[1].title, 'Fix the login bug');
  assert.equal(list[1].prompts, 4);

  const other = new AcpSession({ cwd, env: { ...process.env, CLAUDE_CONFIG_DIR: path.join(root, 'account-b') } });
  assert.deepEqual(await other.listConversations(), [], 'another account sees none of them');
}

fs.rmSync(root, { recursive: true, force: true });
console.log('check-ai-titles: ok');
