// The pure rules of agent archives (engine/src/acp/agent-archive.ts) and the
// tar writer/reader (engine/src/acp/tar.ts). Engine-side logic: the engine
// stays Node, so no shared fixture; the end-to-end behaviour is pinned by
// tests/engine/transfer.contract.test.mjs.

import { describe, test } from 'node:test';
import assert from 'node:assert/strict';
import { archiveFileName, checkArchivePath, nameTaken, parseManifest, skipReason, suggestName } from '../../engine/src/acp/agent-archive.ts';
import { paxRecord, tarPack, tarParse } from '../../engine/src/acp/tar.ts';

describe('skipReason', () => {
  const kept = ['ROLE.md', 'MEMORY.md', 'CLAUDE.md', '.gitignore', 'state/notes.md', '.claude/skills/x/SKILL.md', '.env.example', 'state/keys.md', 'repository.md'];
  for (const rel of kept) test(`keeps ${rel}`, () => assert.equal(skipReason(rel, true), null));
  const skipped = {
    repos: 'clones', 'repos/x/README.md': 'clones', work: 'worktrees', 'agent.json': 'metadata', 'tasks.json': 'task list',
    '.claude/settings.json': 'permissions', '.claude/settings.local.json': 'permissions', '.claude/agent-studio.json': 'marker',
    'state/node_modules': 'dependencies', 'a/.cache/b': 'cache', 'x/__pycache__': 'cache', '.DS_Store': 'cache',
    'state/.env': 'credentials', '.env.local': 'credentials', 'state/server.pem': 'credentials', 'k.KEY': 'credentials',
    'id_ed25519': 'credentials', '.netrc': 'credentials', '.git-credentials': 'credentials',
    '.git/hooks': 'hooks', '.git/hooks/pre-commit': 'hooks', '.git/config': 'config', '.git/worktrees/x': 'worktree', '.git/index.lock': 'lock',
  };
  for (const [rel, why] of Object.entries(skipped)) {
    test(`skips ${rel}`, () => assert.match(skipReason(rel, true) ?? 'KEPT', new RegExp(why.split(' ')[0], 'i')));
  }
  test('.git only with history', () => {
    assert.equal(skipReason('.git', true), null);
    assert.equal(skipReason('.git/objects/ab/cdef', true), null);
    assert.match(skipReason('.git', false), /history/);
    assert.match(skipReason('.git/HEAD', false), /history/);
  });
  test('credential names inside .git are not matched (hashes)', () => assert.equal(skipReason('.git/refs/heads/x.key', true), null));
});

describe('checkArchivePath', () => {
  for (const ok of ['manifest.json', 'home', 'home/', 'home/ROLE.md', 'home/.git/HEAD', 'home/a b/ç.md']) {
    test(`accepts ${ok}`, () => assert.equal(checkArchivePath(ok), ok.replace(/\/$/, '')));
  }
  const bad = [
    ['', /no name/], ['/etc/passwd', /absolute/], ['C:/x', /absolute/], ['home/../x', /outside the agent home/], ['../x', /outside/],
    ['home/a/../../x', /outside/], ['home//x', /empty/], ['home/./x', /"\."/], ['home\\x', /backslash/], ['home/a\u0000b', /control/],
    ['other/x', /outside home\//], ['homework/x', /outside home\//],
  ];
  for (const [p, re] of bad) test(`refuses ${JSON.stringify(p)}`, () => assert.throws(() => checkArchivePath(p), re));
});

describe('parseManifest', () => {
  const base = { format: 'agent-studio-agent', version: 1, agent: { name: ' Mover ', allowedFolders: ['/a', 3, ''], allowGh: 'yes' } };
  test('fills defaults and trims', () => {
    const m = parseManifest(JSON.stringify(base));
    assert.equal(m.agent.name, 'Mover');
    assert.deepEqual(m.agent.allowedFolders, ['/a']);
    assert.equal(m.agent.allowGh, false, 'only true counts');
    assert.equal(m.includesHistory, false);
    assert.deepEqual(m.permissions, { ask: [], deny: [] });
    assert.equal(m.app, null);
  });
  test('refuses', () => {
    assert.throws(() => parseManifest('{'), /not valid JSON/);
    assert.throws(() => parseManifest(JSON.stringify({ ...base, format: 'x' })), /Not an Agent Studio agent file/);
    assert.throws(() => parseManifest(JSON.stringify({ ...base, version: 0 })), /no valid format version/);
    assert.throws(() => parseManifest(JSON.stringify({ ...base, version: 2 })), /newer Agent Studio/);
    assert.throws(() => parseManifest(JSON.stringify({ ...base, agent: { name: ' ' } })), /no agent name/);
  });
});

test('suggestName / nameTaken', () => {
  assert.equal(suggestName('Mover', ['Other']), 'Mover');
  assert.equal(suggestName('Mover', ['mover']), 'Mover (2)');
  assert.equal(suggestName('Mover', ['Mover', 'Mover (2)']), 'Mover (3)');
  assert.equal(suggestName('Mover (2)', ['Mover (2)']), 'Mover (3)');
  assert.equal(nameTaken(' MOVER ', ['Mover']), true);
  assert.equal(nameTaken('Mover 2', ['Mover']), false);
});

test('archiveFileName', () => {
  assert.equal(archiveFileName('Mover'), 'Mover.agent-studio-agent');
  assert.equal(archiveFileName('a/b:c'), 'a-b-c.agent-studio-agent');
  assert.equal(archiveFileName('...'), 'agent.agent-studio-agent');
});

test('tar: pax records and round trip', () => {
  const r = paxRecord('path', 'x'.repeat(95));
  assert.equal(Buffer.byteLength(r), Number(r.split(' ')[0]));
  const entries = [
    { path: 'home', type: 'dir', mode: 0o755 },
    { path: 'home/run.sh', type: 'file', mode: 0o755, data: Buffer.from('#!/bin/sh\n') },
    { path: `home/${'n'.repeat(120)}.md`, type: 'file', mode: 0o644, data: Buffer.alloc(1000, 1) },
  ];
  const back = tarParse(tarPack(entries));
  assert.deepEqual(back.map((e) => [e.path, e.typeflag, e.mode, e.size]), [
    ['home/', '5', 0o755, 0], ['home/run.sh', '0', 0o755, 10], [`home/${'n'.repeat(120)}.md`, '0', 0o644, 1000],
  ]);
  assert.deepEqual(back[2].data, Buffer.alloc(1000, 1));
});
