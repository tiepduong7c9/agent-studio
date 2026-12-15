// Checks AgentStore (src/acp/agents.ts): the files a home gets, and
// sessionOptions()/systemPrompt() for a front chat and its tasks. Run by
// check-agent-home.mjs with HOME set to a throwaway folder.
// Set PRINT_SESSION_OPTIONS=1 to print the options.

import assert from 'assert/strict';
import fs from 'fs';
import module from 'module';
import os from 'os';
import path from 'path';
import { fileURLToPath, pathToFileURL } from 'url';

// The engine imports its .ts files as ./x.js (esbuild maps them); do the same.
module.registerHooks({
  resolve(specifier, context, next) {
    if (specifier.startsWith('.') && specifier.endsWith('.js') && context.parentURL?.startsWith('file:')) {
      const ts = path.resolve(path.dirname(fileURLToPath(context.parentURL)), specifier).replace(/\.js$/, '.ts');
      if (fs.existsSync(ts)) return next(pathToFileURL(ts).href, context);
    }
    return next(specifier, context);
  },
});

const HOME = os.homedir();
assert.ok(HOME.startsWith(os.tmpdir()) || HOME.includes('agent-home-'), `refusing to run against a real HOME (${HOME})`);
const { AgentStore } = await import('../src/acp/agents.ts');
const { credentialDeny, GH_DENY } = await import('../src/acp/agent-home.ts');
const CRED_DENY = credentialDeny();

const store = new AgentStore();
const agent = store.create({ name: 'Tester' });
const home = agent.home;
const tasksFile = path.join(home, 'tasks.json');
const wt = path.join(home, 'work', 'task-1');
const repo = path.join(home, 'repos', 'proj');
fs.mkdirSync(wt, { recursive: true });
fs.writeFileSync(path.join(wt, '.git'), 'gitdir: elsewhere\n'); // a worktree's .git is a file
fs.mkdirSync(repo, { recursive: true });
fs.writeFileSync(path.join(home, 'ROLE.md'), '# Tester\n');
fs.mkdirSync(path.join(home, 'state'), { recursive: true });
fs.writeFileSync(path.join(home, 'state', 'notes.md'), 'n\n');
fs.mkdirSync(path.join(home, 'repos', 'other'), { recursive: true });
fs.writeFileSync(path.join(home, 'repos', 'other', 'README'), 'r\n');
fs.mkdirSync(path.join(home, 'work', 'old-task'), { recursive: true });
fs.writeFileSync(path.join(home, 'work', 'old-task', 'file'), 'f\n');
fs.mkdirSync(path.join(wt, '.claude'), { recursive: true });
fs.writeFileSync(path.join(wt, 'src.ts'), '\n');
fs.writeFileSync(tasksFile, JSON.stringify([{ id: 'task-1', title: 'T', sid: null, cwd: wt, repo, branch: 'b', base: 'main', worktree: true, createdAt: '' }]));

const settingsFile = path.join(home, '.claude', 'settings.json');
const localFile = path.join(home, '.claude', 'settings.local.json');
const claudeMd = path.join(home, 'CLAUDE.md');
const spellings = (p) => [...new Set([p, fs.realpathSync(p)])];
const readJson = (f) => JSON.parse(fs.readFileSync(f, 'utf8'));
const print = (label, o) => { if (process.env.PRINT_SESSION_OPTIONS) console.log(`--- ${label}\n${JSON.stringify(o, null, 2)}`); };

// A new home: settings.json with the restrictions, CLAUDE.md with the rules.
{
  const s = readJson(settingsFile);
  assert.equal(s.permissions.blockReadsOutsideWorkingDirectories, undefined);
  assert.equal(s.permissions.blockWritesOutsideWorkingDirectories, true);
  assert.deepEqual(s.permissions.deny, ['Edit(/.claude/settings.json)', 'Edit(/.claude/settings.local.json)', ...CRED_DENY]);
  assert.ok(!s.permissions.deny.includes(GH_DENY), 'the gh rule is never written to the home');
  assert.ok(s.permissions.allow.includes('mcp__agent__*'));
  assert.equal(s.sandbox, undefined);
  const md = fs.readFileSync(claudeMd, 'utf8');
  assert.match(md, /~\/\.ssh/);
  assert.match(md, /ask the user/);
  // Tracked in the home's history (only repos/ and work/ are ignored).
  assert.equal(fs.readFileSync(path.join(home, '.gitignore'), 'utf8'), 'repos/\nwork/\n');
}

// Nothing about a sandbox, and no mode in the options (set via ACP instead).
function common(opts, readOnly) {
  const { permissions } = opts.settings;
  assert.equal(opts.settings.sandbox, undefined);
  assert.equal(opts.permissionMode, undefined);
  assert.equal(permissions.blockReadsExemptPaths, undefined);
  assert.equal(permissions.blockReadsOutsideWorkingDirectories, undefined);
  for (const p of new Set(readOnly.flatMap(spellings))) assert.ok(permissions.allow.includes(`Read(/${p}/**)`), `reads of ${p} allowed`);
  // Read-only: nothing in the home becomes a working directory.
  assert.ok(!opts.additionalDirectories.includes(home));
}

// Front chat: it loads the home's settings itself, so only the host-only keys.
let front = store.sessionOptions(agent.id);
print('front chat', front);
common(front, [home]);
// (plus the gh deny: gh isn't allowed by default).
assert.deepEqual(Object.keys(front.settings.permissions).sort(), ['allow', 'deny']);
assert.deepEqual(front.settings.permissions.deny, [GH_DENY]);
assert.equal(front.plugins, undefined);

// Task: the home's permissions, with absolute paths.
let task = store.sessionOptions(agent.id, 'task-1');
print('task', task);
common(task, [home]);
assert.deepEqual(task.additionalDirectories, [repo]);
assert.equal(task.settings.permissions.blockWritesOutsideWorkingDirectories, true);
assert.ok(task.settings.permissions.deny.includes(`Edit(/${settingsFile})`));
assert.ok(task.settings.permissions.deny.includes(`Edit(/${localFile})`));
assert.ok(task.settings.permissions.ask.includes(`Edit(/${path.join(home, 'ROLE.md')})`));
for (const r of [...CRED_DENY, GH_DENY]) assert.ok(task.settings.permissions.deny.includes(r), `task denies ${r}`);
assert.equal(task.plugins, undefined);

// gh allowed: no gh deny for the chat or its tasks, even one the user put in
// settings.local.json (dropped from the tasks' copy); credential denies stay.
store.updateSettings(agent.id, { allowGh: true });
fs.writeFileSync(localFile, JSON.stringify({ permissions: { deny: [GH_DENY] } }));
front = store.sessionOptions(agent.id);
assert.equal(front.settings.permissions.deny, undefined);
task = store.sessionOptions(agent.id, 'task-1');
assert.ok(!task.settings.permissions.deny.includes(GH_DENY));
for (const r of CRED_DENY) assert.ok(task.settings.permissions.deny.includes(r));
assert.ok(readJson(localFile).permissions.deny.includes(GH_DENY), "the user's file is not changed");
fs.rmSync(localFile);
store.updateSettings(agent.id, { allowGh: false });
assert.ok(store.sessionOptions(agent.id, 'task-1').settings.permissions.deny.includes(GH_DENY));

// The user's own rules reach tasks, a read block they turn on included.
fs.writeFileSync(localFile, JSON.stringify({ permissions: { deny: ['Read(./secrets/**)'], blockReadsOutsideWorkingDirectories: true } }));
task = store.sessionOptions(agent.id, 'task-1');
assert.ok(task.settings.permissions.deny.includes(`Read(/${path.join(home, 'secrets/**')})`));
assert.equal(task.settings.permissions.blockReadsOutsideWorkingDirectories, true);
fs.rmSync(localFile);

// An older home (settings from a test build with the read block on, no
// marker, no CLAUDE.md) is brought up to date at session start without losing
// the user's values; the read block goes, once.
const marker = path.join(home, '.claude', 'agent-studio.json');
assert.ok(fs.existsSync(marker));
fs.rmSync(marker);
fs.writeFileSync(settingsFile, JSON.stringify({ permissions: { allow: ['mcp__agent__*'], ask: ['Edit(/ROLE.md)'], deny: ['Bash(curl *)', 'Read(~/.aws/**)'], blockReadsOutsideWorkingDirectories: true }, sandbox: { excludedCommands: ['x'] } }));
fs.rmSync(claudeMd);
store.sessionOptions(agent.id);
{
  const s = readJson(settingsFile);
  assert.deepEqual(s.permissions.allow, ['mcp__agent__*']);
  assert.deepEqual(s.permissions.ask, ['Edit(/ROLE.md)']);
  assert.equal(s.permissions.blockReadsOutsideWorkingDirectories, undefined);
  assert.equal(readJson(marker).settingsVersion, 2);
  assert.equal(s.permissions.blockWritesOutsideWorkingDirectories, true);
  assert.deepEqual(s.permissions.deny, ['Bash(curl *)', 'Read(~/.aws/**)', 'Edit(/.claude/settings.json)', 'Edit(/.claude/settings.local.json)', ...CRED_DENY.filter((r) => r !== 'Read(~/.aws/**)')]);
  assert.deepEqual(s.sandbox, { excludedCommands: ['x'] });
  assert.ok(fs.existsSync(claudeMd));
}
// The user's CLAUDE.md is never overwritten.
fs.writeFileSync(claudeMd, 'mine\n');
store.sessionOptions(agent.id, 'task-1');
assert.equal(fs.readFileSync(claudeMd, 'utf8'), 'mine\n');

// Task with skills: a plugin outside the home that links to them, readable too.
const skills = path.join(home, '.claude', 'skills', 'demo');
fs.mkdirSync(skills, { recursive: true });
fs.writeFileSync(path.join(skills, 'SKILL.md'), '---\nname: demo\ndescription: d\n---\nhi\n');
task = store.sessionOptions(agent.id, 'task-1');
const plugin = path.join(HOME, '.agent-studio', 'agent-plugins', agent.id);
assert.deepEqual(task.plugins, [{ type: 'local', path: plugin }]);
assert.equal(fs.readlinkSync(path.join(plugin, 'skills')), path.join(home, '.claude', 'skills'));
assert.equal(JSON.parse(fs.readFileSync(path.join(plugin, '.claude-plugin', 'plugin.json'), 'utf8')).name, 'agent');
assert.ok(fs.existsSync(path.join(plugin, 'skills', 'demo', 'SKILL.md')));
common(task, [home, plugin]);
// The front chat still gets no plugin.
assert.equal(store.sessionOptions(agent.id).plugins, undefined);

// A plain task folder in the home loads the home's skills itself: no plugin.
const plain = path.join(home, 'work', 'task-2');
fs.mkdirSync(plain, { recursive: true });
fs.writeFileSync(tasksFile, JSON.stringify([...JSON.parse(fs.readFileSync(tasksFile, 'utf8')), { id: 'task-2', title: 'P', sid: null, cwd: plain, createdAt: '' }]));
assert.equal(store.sessionOptions(agent.id, 'task-2').plugins, undefined);
common(store.sessionOptions(agent.id, 'task-2'), [home]);

// Skills removed: the plugin goes too.
fs.rmSync(path.join(home, '.claude', 'skills'), { recursive: true });
assert.equal(store.sessionOptions(agent.id, 'task-1').plugins, undefined);
assert.ok(!fs.existsSync(plugin));

// Both prompts: how to shape shell commands, the boundary, no sandbox.
for (const prompt of [store.systemPrompt(agent.id), store.systemPrompt(agent.id, 'task-1')]) {
  assert.match(prompt, /## Shell commands/);
  assert.match(prompt, /auto mode/);
  assert.match(prompt, /`cd <dir> && cmd \| head`/);
  assert.match(prompt, /Edit and Write tools, not scripts or heredocs/);
  assert.doesNotMatch(prompt, /containing `=`/, 'the = rule came from the sandbox auto-allow');
  assert.match(prompt, /~\/\.ssh/);
  assert.doesNotMatch(prompt, /sandbox/i);
}

console.log('agent session options: all checks passed');
