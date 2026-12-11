// Checks AgentStore.sessionOptions() (src/acp/agents.ts) for a front chat and a
// task. Run by check-agent-sandbox.mjs with HOME set to a throwaway folder.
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

const store = new AgentStore();
const agent = store.create({ name: 'Tester' });
const home = agent.home;
const tasksFile = path.join(home, 'tasks.json');
const wt = path.join(home, 'work', 'task-1');
const repo = path.join(home, 'repos', 'proj');
fs.mkdirSync(wt, { recursive: true });
fs.writeFileSync(path.join(wt, '.git'), 'gitdir: elsewhere\n'); // a worktree's .git is a file
fs.mkdirSync(repo, { recursive: true });
fs.writeFileSync(tasksFile, JSON.stringify([{ id: 'task-1', title: 'T', sid: null, cwd: wt, repo, branch: 'b', base: 'main', worktree: true, createdAt: '' }]));

const settingsFiles = [path.join(home, '.claude', 'settings.json'), path.join(home, '.claude', 'settings.local.json')];
const spellings = (p) => [...new Set([p, fs.realpathSync(p)])];

function common(opts, readOnly) {
  const { permissions, sandbox } = opts.settings;
  assert.equal(permissions.blockReadsOutsideWorkingDirectories, true);
  assert.equal(permissions.blockWritesOutsideWorkingDirectories, true);
  const exempt = readOnly.flatMap(spellings);
  assert.deepEqual(permissions.blockReadsExemptPaths, [...new Set(exempt)]);
  assert.deepEqual(permissions.allow, [...new Set(exempt)].map((p) => `Read(/${p}/**)`));
  assert.deepEqual(permissions.deny, settingsFiles.map((f) => `Edit(/${f})`));
  // Read-only: nothing in the home becomes a working directory or writable.
  assert.ok(!opts.additionalDirectories.includes(home));
  assert.ok(!sandbox.filesystem.allowWrite.includes(home));
  for (const p of readOnly) assert.ok(sandbox.filesystem.allowRead.includes(p));
  assert.deepEqual(sandbox.filesystem.denyWrite, settingsFiles);
  assert.ok(sandbox.filesystem.denyRead.includes(path.join(HOME, '.agent-studio', 'accounts')));
  assert.ok(sandbox.filesystem.denyRead.includes(path.join(HOME, 'Documents')));
  assert.equal(sandbox.enabled, true);
  assert.equal(sandbox.allowUnsandboxedCommands, false);
  assert.equal(sandbox.autoAllowBashIfSandboxed, true);
}

const print = (label, o) => { if (process.env.PRINT_SESSION_OPTIONS) console.log(`--- ${label}\n${JSON.stringify(o, null, 2)}`); };

// Front chat: home readable, no plugin (it loads the home's skills itself).
let front = store.sessionOptions(agent.id);
print('front chat', front);
common(front, [home]);
assert.equal(front.plugins, undefined);

// Task without skills: home readable, the clone writable, no plugin.
let task = store.sessionOptions(agent.id, 'task-1');
common(task, [home]);
assert.deepEqual(task.additionalDirectories, [repo]);
assert.deepEqual(task.settings.sandbox.filesystem.allowWrite, [repo]);
assert.equal(task.plugins, undefined);

// Task with skills: a plugin outside the home that links to them, readable too.
const skills = path.join(home, '.claude', 'skills', 'demo');
fs.mkdirSync(skills, { recursive: true });
fs.writeFileSync(path.join(skills, 'SKILL.md'), '---\nname: demo\ndescription: d\n---\nhi\n');
task = store.sessionOptions(agent.id, 'task-1');
print('task', task);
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

// The user's override turns auto-allow off.
fs.writeFileSync(settingsFiles[0], JSON.stringify({ sandbox: { autoAllowBashIfSandboxed: false } }));
assert.equal(store.sessionOptions(agent.id, 'task-1').settings.sandbox.autoAllowBashIfSandboxed, false);
fs.rmSync(settingsFiles[0]);

// Skills removed: the plugin goes too.
fs.rmSync(path.join(home, '.claude', 'skills'), { recursive: true });
assert.equal(store.sessionOptions(agent.id, 'task-1').plugins, undefined);
assert.ok(!fs.existsSync(plugin));

console.log('agent session options: all checks passed');
