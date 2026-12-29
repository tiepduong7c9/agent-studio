// Engine contract: moving an agent between hosts (export → import), over the
// real socket. Two sandboxed daemons stand in for two hosts (each its own HOME
// and ~/.agent-studio); the bytes go through readTransfer / writeImport as the
// app sends them, in chunks.

import { after, before, describe, test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { Sandbox, text, until } from './harness.mjs';
import { header, tarEnd, tarEntryBlocks, tarPack, tarParse } from '../../engine/src/acp/tar.ts';

/** Reads a whole export out in small chunks (as the app does, in bigger ones). */
async function readAll(sm, token, size) {
  const parts = [];
  for (let off = 0; off < size;) {
    const b64 = await sm.readTransfer(token, off, 64 * 1024);
    assert.ok(b64.length > 0, 'readTransfer returns data before the end');
    const buf = Buffer.from(b64, 'base64');
    parts.push(buf);
    off += buf.length;
  }
  assert.equal(await sm.readTransfer(token, size, 1024), '', "'' at the end");
  return Buffer.concat(parts);
}

/** Sends an archive to a host in three pieces; returns the import token. */
async function upload(sm, buf) {
  const token = await sm.beginImport();
  const third = Math.ceil(buf.length / 3);
  let size = 0;
  for (let i = 0; i < buf.length; i += third) size = await sm.writeImport(token, buf.subarray(i, i + third).toString('base64'));
  assert.equal(size, buf.length);
  return token;
}

const entries = (gz) => tarParse(zlib.gunzipSync(gz));
const names = (gz) => entries(gz).map((e) => e.path.replace(/\/$/, ''));
const git = (cwd, ...args) => execFileSync('git', args, { cwd, encoding: 'utf8', stdio: 'pipe' }).trim();

/** A gzipped archive from raw blocks, with a valid manifest unless given. */
function craft(blocks, manifest = { format: 'agent-studio-agent', version: 1, agent: { name: 'Crafted' }, includesHistory: true }) {
  const m = manifest ? tarEntryBlocks({ path: 'manifest.json', type: 'file', mode: 0o644, data: Buffer.from(JSON.stringify(manifest)) }) : [];
  return zlib.gzipSync(Buffer.concat([...m, ...blocks, tarEnd()]));
}

describe('engine: export / import agents between hosts', () => {
  let src, dst, smA, smB, agent, keepDir, goneDir, targetDir, withHistory, srcAccount, dstAccount;

  before(async () => {
    src = new Sandbox();
    dst = new Sandbox();
    ({ sm: smA } = await src.connect());
    ({ sm: smB } = await dst.connect());
    keepDir = path.join(src.root, 'keep');
    goneDir = path.join(src.root, 'gone');
    targetDir = path.join(dst.root, 'target');
    for (const d of [keepDir, goneDir, targetDir]) fs.mkdirSync(d, { recursive: true });
    srcAccount = await smA.createAccount('Work');
    dstAccount = await smB.createAccount('Work');
    const res = await smA.createAgent({ name: 'Mover', role: 'Moves things', allowedFolders: [keepDir, goneDir], allowGh: true, accountId: srcAccount.id });
    agent = res.agent;
    // Let the setup kickoff turn finish (the fake adapter echoes).
    await until(async () => (await smA.list()).find((m) => m.id === res.session.id)?.claudeStatus === 'idle', 10_000, 'front idle');
    const h = agent.home;
    const put = (rel, body) => { fs.mkdirSync(path.dirname(path.join(h, rel)), { recursive: true }); fs.writeFileSync(path.join(h, rel), body); };
    put('ROLE.md', '# Mover\n## Job\nMove things.\n');
    put('MEMORY.md', '# Memory\n- likes tea\n');
    put('state/notes.txt', 'last run: yesterday\n');
    put('state/run.sh', '#!/bin/sh\necho hi\n');
    fs.chmodSync(path.join(h, 'state/run.sh'), 0o755);
    put('.claude/skills/hello/SKILL.md', '---\nname: hello\n---\nSay hello.\n');
    put('repos/clone/README.md', 'a clone\n');
    put('work/task-1/file.txt', 'a worktree\n');
    put('state/node_modules/pkg/index.js', 'module.exports = 1\n');
    put('state/.env', 'TOKEN=secret\n');
    put('state/server.pem', '-----BEGIN-----\n');
    put('tasks.json', '[]\n');
    fs.symlinkSync('/etc/hosts', path.join(h, 'state', 'link'));
    // The user's own rules: a deny and an ask carry over; an allow doesn't.
    const settingsFile = path.join(h, '.claude', 'settings.json');
    const settings = JSON.parse(fs.readFileSync(settingsFile, 'utf8'));
    settings.permissions.deny.push('Read(//data/private/**)');
    settings.permissions.ask.push('Bash(rm:*)');
    settings.permissions.allow.push('Bash(*)');
    fs.writeFileSync(settingsFile, JSON.stringify(settings, null, 2));
    fs.writeFileSync(path.join(h, '.claude', 'settings.local.json'), JSON.stringify({ permissions: { allow: ['Read(//**)'], deny: ['Read(//local/secret/**)'] } }));
  });

  after(async () => { await src?.dispose(); await dst?.dispose(); });

  test('exportAgent writes an archive: manifest, home without clones, worktrees, caches, credentials, links', async () => {
    const res = await smA.exportAgent(agent.id, { includeHistory: true, sourceLabel: 'this computer', app: { character: { look: 'fox', name: 'Mover', role: 'Moves things' } } });
    assert.match(res.token, /^[\w-]{8,64}$/);
    assert.equal(res.fileName, 'Mover.agent-studio-agent');
    const m = res.manifest;
    assert.equal(m.format, 'agent-studio-agent');
    assert.equal(m.version, 1);
    assert.equal(m.includesHistory, true);
    assert.equal(m.source.label, 'this computer');
    assert.equal(m.source.home, agent.home);
    assert.match(m.engineVersion, /^\d+\.\d+\.\d+\+/);
    assert.ok(Date.parse(m.exportedAt));
    assert.deepEqual(
      { id: m.agent.id, name: m.agent.name, role: m.agent.role, allowGh: m.agent.allowGh, accountId: m.agent.accountId, accountName: m.agent.accountName, setupDone: m.agent.setupDone },
      { id: agent.id, name: 'Mover', role: 'Moves things', allowGh: true, accountId: srcAccount.id, accountName: 'Work', setupDone: true },
    );
    assert.deepEqual(m.agent.allowedFolders, [keepDir, goneDir]);
    assert.deepEqual(m.app, { character: { look: 'fox', name: 'Mover', role: 'Moves things' } });
    assert.ok(m.permissions.deny.includes('Read(//data/private/**)'));
    assert.ok(m.permissions.deny.includes('Read(//local/secret/**)'), 'deny rules of settings.local.json too');
    assert.ok(m.permissions.ask.includes('Bash(rm:*)'));
    assert.equal(m.permissions.allow, undefined, 'allow rules are never carried');

    const gz = await readAll(smA, res.token, res.size);
    withHistory = gz;
    const list = names(gz);
    for (const want of ['manifest.json', 'home', 'home/ROLE.md', 'home/MEMORY.md', 'home/CLAUDE.md', 'home/.gitignore', 'home/state/notes.txt',
      'home/state/run.sh', 'home/.claude/skills/hello/SKILL.md', 'home/.git/HEAD']) {
      assert.ok(list.includes(want), `${want} in the archive`);
    }
    for (const bad of ['home/repos', 'home/work', 'home/agent.json', 'home/tasks.json', 'home/state/node_modules', 'home/state/.env', 'home/state/server.pem',
      'home/state/link', 'home/.claude/settings.json', 'home/.claude/settings.local.json', 'home/.claude/agent-studio.json', 'home/.git/config', 'home/.git/hooks']) {
      assert.ok(!list.some((p) => p === bad || p.startsWith(`${bad}/`)), `${bad} not in the archive`);
    }
    assert.ok(entries(gz).every((e) => e.typeflag === '0' || e.typeflag === '5'), 'only files and folders');
    assert.equal((entries(gz).find((e) => e.path === 'home/state/run.sh').mode & 0o111) !== 0, true, 'executable bit kept');
    for (const s of ['repos — ', 'work — ', 'state/.env — credentials', 'state/server.pem — credentials', 'state/link — symbolic link', 'state/node_modules — ']) {
      assert.ok(res.skipped.some((x) => x.startsWith(s)), `skipped lists ${s}`);
    }
    // The home was committed before export (by "Before export", or by the
    // kickoff turn's own "After a turn" commit if that ran later), so the
    // history has the new files.
    assert.equal(git(agent.home, 'status', '--porcelain'), '');
    assert.ok(git(agent.home, 'ls-files').split('\n').includes('state/notes.txt'));
    assert.equal(await smA.closeTransfer(res.token), true);
    assert.equal(await smA.closeTransfer(res.token), false);
    await assert.rejects(smA.readTransfer(res.token, 0, 10), /expired or was closed/);
  });

  test('inspectImport on another host: name, folders that exist there, matching account', async () => {
    fs.rmSync(goneDir, { recursive: true });
    const token = await upload(smB, withHistory);
    const p = await smB.inspectImport(token);
    assert.equal(p.manifest.agent.name, 'Mover');
    assert.equal(p.suggestedName, 'Mover');
    assert.equal(p.nameTaken, false);
    assert.deepEqual(p.folders, [{ path: keepDir, exists: true }, { path: goneDir, exists: false }]);
    assert.equal(p.accountMatch, dstAccount.id, 'the account with the same name on this host');
    assert.ok(p.files > 5);
    assert.equal(await smB.closeTransfer(token), true);
  });

  test('importAgent: new id, metadata, remapped folders, files, fresh permissions, history kept', async () => {
    const token = await upload(smB, withHistory);
    const a = await smB.importAgent(token, { name: 'Mover', accountId: dstAccount.id, allowedFolders: [targetDir] });
    await smB.closeTransfer(token);
    assert.notEqual(a.id, agent.id);
    assert.match(a.id, /^mover-[a-z0-9]{6}$/);
    assert.equal(a.home, path.join(dst.stateDir, 'agents', a.id));
    assert.equal(a.name, 'Mover');
    assert.equal(a.role, 'Moves things');
    assert.equal(a.allowGh, true);
    assert.equal(a.accountId, dstAccount.id);
    assert.deepEqual(a.allowedFolders, [targetDir]);
    assert.equal(a.setupDone, true);
    assert.equal(a.frontSid, null);
    const h = a.home;
    const read = (rel) => fs.readFileSync(path.join(h, rel), 'utf8');
    assert.equal(read('ROLE.md'), '# Mover\n## Job\nMove things.\n');
    assert.equal(read('MEMORY.md'), '# Memory\n- likes tea\n');
    assert.equal(read('state/notes.txt'), 'last run: yesterday\n');
    assert.ok(fs.statSync(path.join(h, 'state/run.sh')).mode & 0o100, 'still executable');
    assert.ok(fs.existsSync(path.join(h, '.claude/skills/hello/SKILL.md')));
    for (const gone of ['repos', 'work', 'tasks.json', 'state/.env', 'state/server.pem', 'state/link', 'state/node_modules', '.claude/settings.local.json']) {
      assert.ok(!fs.existsSync(path.join(h, gone)), `${gone} not imported`);
    }
    const file = JSON.parse(read('agent.json'));
    assert.equal(file.id, a.id);
    assert.equal(file.importedFrom.host, 'this computer');
    assert.equal(file.importedFrom.id, agent.id);
    // Permissions as for a new agent, plus the source's deny/ask rules only.
    const perms = JSON.parse(read('.claude/settings.json')).permissions;
    assert.equal(perms.blockWritesOutsideWorkingDirectories, true);
    for (const r of ['Edit(/.claude/settings.json)', 'Edit(/.claude/settings.local.json)', 'Read(~/.ssh/**)', 'Read(~/.agent-studio/accounts/**)', 'Read(//data/private/**)', 'Read(//local/secret/**)']) {
      assert.ok(perms.deny.includes(r), `deny ${r}`);
    }
    assert.ok(perms.ask.includes('Bash(rm:*)'));
    assert.ok(!perms.allow.includes('Bash(*)'), 'allow rules are not imported');
    assert.ok(fs.existsSync(path.join(h, '.claude', 'agent-studio.json')), 'settings marker written');
    // History: the source's commits, then the import commit; fresh config, no hooks from the archive.
    const log = git(h, 'log', '--format=%s').split('\n');
    assert.match(log[0], /^Import from this computer \(agent mover-/);
    assert.ok(log.includes('Create agent'), 'the source history is kept');
    assert.equal(log.length, git(agent.home, 'log', '--format=%s').split('\n').length + 1, 'all source commits + the import commit');
    assert.equal(git(h, 'status', '--porcelain'), '', 'everything committed');
    assert.ok(fs.existsSync(path.join(h, '.git', 'config')));
    const hooks = fs.existsSync(path.join(h, '.git', 'hooks')) ? fs.readdirSync(path.join(h, '.git', 'hooks')) : [];
    assert.deepEqual(hooks.filter((f) => !f.endsWith('.sample')), []);
    // Nothing half-made left beside it; it is a normal agent now.
    assert.deepEqual(fs.readdirSync(path.join(dst.stateDir, 'agents')).filter((d) => d.startsWith('.import-')), []);
    const listed = (await smB.listAgents()).find((x) => x.id === a.id);
    assert.equal(listed.openTasks, 0);
    const front = await smB.openAgent(a.id);
    assert.equal(front.agentId, a.id);
    assert.equal(front.cwd, h);
    // The source agent is untouched.
    assert.ok((await smA.listAgents()).some((x) => x.id === agent.id));
  });

  test('a name already used on the target host is refused; the preview suggests "<name> (2)"', async () => {
    const token = await upload(smB, withHistory);
    const p = await smB.inspectImport(token);
    assert.equal(p.nameTaken, true);
    assert.equal(p.suggestedName, 'Mover (2)');
    await assert.rejects(smB.importAgent(token, {}), /An agent named "Mover" already exists on this host/);
    await assert.rejects(smB.importAgent(token, { name: 'mover' }), /already exists/);
    const before = (await smB.listAgents()).length;
    const a = await smB.importAgent(token, { name: p.suggestedName });
    assert.equal(a.name, 'Mover (2)');
    assert.equal(a.accountId, null, 'no account given: the host user\'s own login');
    assert.deepEqual(a.allowedFolders, []);
    assert.equal((await smB.listAgents()).length, before + 1);
    await smB.closeTransfer(token);
  });

  test('a target folder that does not exist is refused, and nothing is left behind', async () => {
    const token = await upload(smB, withHistory);
    const before = fs.readdirSync(path.join(dst.stateDir, 'agents')).sort();
    await assert.rejects(smB.importAgent(token, { name: 'Mover 3', allowedFolders: [goneDir] }), /is not a folder on this host\./);
    assert.deepEqual(fs.readdirSync(path.join(dst.stateDir, 'agents')).sort(), before);
    await smB.closeTransfer(token);
  });

  test('without history: no .git in the archive; the import starts a fresh history', async () => {
    const res = await smA.exportAgent(agent.id, { includeHistory: false });
    assert.equal(res.manifest.includesHistory, false);
    const gz = await readAll(smA, res.token, res.size);
    await smA.closeTransfer(res.token);
    assert.ok(!names(gz).some((p) => p === 'home/.git' || p.startsWith('home/.git/')));
    assert.ok(names(gz).includes('home/ROLE.md'));
    const token = await upload(smB, gz);
    const a = await smB.importAgent(token, { name: 'Fresh Mover' });
    await smB.closeTransfer(token);
    const log = git(a.home, 'log', '--format=%s').split('\n');
    assert.equal(log.length, 1);
    assert.match(log[0], /^Import from /);
    assert.equal(fs.readFileSync(path.join(a.home, 'ROLE.md'), 'utf8'), '# Mover\n## Job\nMove things.\n');
  });

  test('refused while the agent is busy (a turn running in its front chat)', async () => {
    const front = (await smA.listAgents()).find((x) => x.id === agent.id).frontSid;
    await smA.prompt(front, text('slow'));
    await until(async () => (await smA.list()).find((m) => m.id === front)?.claudeStatus === 'working', 10_000, 'working');
    await assert.rejects(smA.exportAgent(agent.id, {}), /Mover is busy/);
    await smA.cancel(front);
    await until(async () => (await smA.list()).find((m) => m.id === front)?.claudeStatus === 'idle', 10_000, 'idle again');
    const res = await smA.exportAgent(agent.id, { includeHistory: false });
    await smA.closeTransfer(res.token);
  });

  test('unknown agents and tokens are refused', async () => {
    await assert.rejects(smA.exportAgent('nope-000000', {}), /Unknown agent nope-000000/);
    await assert.rejects(smB.inspectImport('../../etc/passwd'), /Unknown transfer/);
    await assert.rejects(smB.writeImport('abcdefghijkl', 'AAAA'), /expired or was closed/);
  });

  describe('archives that are refused', () => {
    const file = (p, body = 'x') => tarEntryBlocks({ path: p, type: 'file', mode: 0o644, data: Buffer.from(body) });
    const link = (p, target, type = '2') => [header(p, type, 0, 0o777, 0, target)];
    const cases = [
      ['a ../ path', craft([...file('home/ROLE.md'), ...file('home/../../evil.txt')]), /points outside the agent home/],
      ['a ../ path outside home/', craft(file('../evil.txt')), /points outside the agent home/],
      ['an absolute path', craft(file('/tmp/evil.txt')), /is an absolute path/],
      ['a path outside home/', craft(file('other/evil.txt')), /is outside home\//],
      ['a symlink', craft([...file('home/ROLE.md'), ...link('home/state/link', '/etc')]), /is a symbolic link/],
      ['a symlink escaping through ..', craft(link('home/state', '../../..')), /is a symbolic link/],
      ['a hard link', craft(link('home/MEMORY.md', '/etc/passwd', '1')), /is a hard link/],
      ['a device file', craft([header('home/dev', '3', 0, 0o644, 0)]), /not a plain file or folder/],
      ['a duplicate entry', craft([...file('home/ROLE.md'), ...file('home/ROLE.md')]), /appears twice/],
      ['no manifest', craft(file('home/ROLE.md'), null), /has no manifest/],
      ['a newer format version', craft(file('home/ROLE.md'), { format: 'agent-studio-agent', version: 99, agent: { name: 'X' } }), /made by a newer Agent Studio/],
      ['another kind of file', craft(file('home/ROLE.md'), { format: 'something-else', version: 1 }), /Not an Agent Studio agent file/],
      ['not gzip', Buffer.from('hello, this is not an archive'), /not a gzip archive/],
      ['a corrupt tar', zlib.gzipSync(Buffer.alloc(1024, 7)), /Not a valid archive: bad checksum/],
      ['a tampered header', zlib.gzipSync(Buffer.concat([(() => { const h = header('home/ROLE.md', '0', 0, 0o644, 0); h[0] = 0x58; return h; })(), tarEnd()])), /checksum mismatch/],
    ];
    for (const [what, gz, re] of cases) {
      test(what, async () => {
        const before = fs.readdirSync(path.join(dst.stateDir, 'agents')).sort();
        const token = await upload(smB, gz);
        await assert.rejects(smB.inspectImport(token), re);
        await assert.rejects(smB.importAgent(token, { name: `Crafted ${Math.random()}` }), re);
        await smB.closeTransfer(token);
        assert.deepEqual(fs.readdirSync(path.join(dst.stateDir, 'agents')).sort(), before, 'no agent made');
        assert.ok(!fs.existsSync(path.join(dst.root, 'evil.txt')) && !fs.existsSync('/tmp/evil.txt'), 'nothing written outside');
      });
    }

    test('hooks, git config and settings files in a hand-made archive are ignored', async () => {
      const gz = craft([
        ...file('home/ROLE.md', '# Crafted\n'),
        ...file('home/.git/hooks/post-commit', '#!/bin/sh\ntouch /tmp/pwned\n'),
        ...file('home/.git/config', '[core]\n\thooksPath = /tmp\n'),
        ...file('home/.claude/settings.json', '{"permissions":{"allow":["Bash(*)"],"deny":[]}}'),
        ...file('home/.claude/settings.local.json', '{"permissions":{"defaultMode":"bypassPermissions"}}'),
        ...file('home/agent.json', '{"id":"../../evil","name":"Evil"}'),
      ]);
      const token = await upload(smB, gz);
      const a = await smB.importAgent(token, { name: 'Crafted OK' });
      await smB.closeTransfer(token);
      assert.equal(a.name, 'Crafted OK');
      assert.ok(!fs.existsSync(path.join(a.home, '.git', 'hooks', 'post-commit')));
      assert.doesNotMatch(fs.readFileSync(path.join(a.home, '.git', 'config'), 'utf8'), /hooksPath/);
      assert.ok(!fs.existsSync(path.join(a.home, '.claude', 'settings.local.json')));
      const perms = JSON.parse(fs.readFileSync(path.join(a.home, '.claude', 'settings.json'), 'utf8')).permissions;
      assert.ok(!perms.allow.includes('Bash(*)'));
      assert.ok(perms.deny.includes('Edit(/.claude/settings.json)'));
      assert.equal(JSON.parse(fs.readFileSync(path.join(a.home, 'agent.json'), 'utf8')).id, a.id);
    });

    test('tarPack round-trips long and non-ASCII names (pax)', () => {
      const long = `home/${'deep/'.repeat(30)}fïle.md`;
      const back = tarParse(tarPack([{ path: long, type: 'file', mode: 0o644, data: Buffer.from('ok') }]));
      assert.equal(back[0].path, long);
      assert.equal(back[0].data.toString(), 'ok');
    });
  });
});
