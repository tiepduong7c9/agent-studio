// Checks what restricts an agent's sessions: the home's settings.json and
// CLAUDE.md (src/acp/agent-home.ts), the options and prompts sessions get
// (AgentStore.sessionOptions/systemPrompt), and how a session is put in auto
// mode (AcpSession._applyInitialMode), all against throwaway folders.
// Run: node scripts/check-agent-home.mjs  (Node 22.18+, which strips TS types)

import assert from 'assert/strict';
import { spawnSync } from 'child_process';
import fs from 'fs';
import { createRequire } from 'module';
import os from 'os';
import path from 'path';
import { absoluteRule, credentialDeny, ensureHomeSettings, GH_DENY, homeSettingsFiles, initialHomeSettings, requiredDeny, SETTINGS_VERSION, settingsMarkerFile, taskPermissions } from '../src/acp/agent-home.ts';

const read = (f) => JSON.parse(fs.readFileSync(f, 'utf8'));
const SELF_DENY = ['Edit(/.claude/settings.json)', 'Edit(/.claude/settings.local.json)'];
const CRED_DENY = credentialDeny();

// The credential list: home-relative folders (/**) and files, the documented
// ~/ form, the agents' Claude logins, Keychains only on macOS, never gh.
{
  for (const r of ['Read(~/.ssh/**)', 'Read(~/.aws/**)', 'Read(~/.gnupg/**)', 'Read(~/.kube/**)', 'Read(~/.docker/config.json)',
    'Read(~/.netrc)', 'Read(~/.npmrc)', 'Read(~/.pypirc)', 'Read(~/.git-credentials)', 'Read(~/.config/gcloud/**)',
    'Read(~/.azure/**)', 'Read(~/.agent-studio/accounts/**)', 'Read(~/.claude/.credentials.json)']) {
    assert.ok(CRED_DENY.includes(r), `${r} denied`);
  }
  assert.ok(credentialDeny('darwin').includes('Read(~/Library/Keychains/**)'));
  assert.ok(!credentialDeny('linux').includes('Read(~/Library/Keychains/**)'));
  assert.ok(!CRED_DENY.includes(GH_DENY), 'gh depends on the agent setting');
  assert.equal(GH_DENY, 'Read(~/.config/gh/**)');
  for (const r of CRED_DENY) assert.equal(absoluteRule(r, '/h'), r, 'home-relative rules are kept as they are');
  assert.deepEqual(requiredDeny(), [...SELF_DENY, ...CRED_DENY]);
}

// absoluteRule: home-relative file rules become absolute; others are kept.
{
  const h = '/h/agent';
  assert.equal(absoluteRule('Edit(/.claude/settings.json)', h), 'Edit(//h/agent/.claude/settings.json)');
  assert.equal(absoluteRule('Edit(./state/**)', h), 'Edit(//h/agent/state/**)');
  assert.equal(absoluteRule('Read(docs/*.md)', h), 'Read(//h/agent/docs/*.md)');
  assert.equal(absoluteRule('Read(*.env)', h), 'Read(*.env)');
  assert.equal(absoluteRule('Read(//etc/hosts)', h), 'Read(//etc/hosts)');
  assert.equal(absoluteRule('Read(~/.ssh/**)', h), 'Read(~/.ssh/**)');
  assert.equal(absoluteRule('Bash(git push *)', h), 'Bash(git push *)');
  assert.equal(absoluteRule('mcp__agent__*', h), 'mcp__agent__*');
  assert.equal(absoluteRule('Edit', h), 'Edit');
}

// ensureHomeSettings: creates, then only adds what is missing.
{
  const home = fs.mkdtempSync(path.join(os.tmpdir(), 'agent-home-settings-'));
  const [file, local] = homeSettingsFiles(home);
  const marker = settingsMarkerFile(home);
  assert.equal(marker, path.join(home, '.claude', 'agent-studio.json'));
  const logs = [];
  const warn = (m) => logs.push(m);

  assert.equal(ensureHomeSettings(home, warn), true);
  const created = read(file);
  assert.deepEqual(created, initialHomeSettings());
  assert.ok(!('blockReadsOutsideWorkingDirectories' in created.permissions), 'no read block: it makes untraceable commands prompt in auto mode');
  assert.equal(created.permissions.blockWritesOutsideWorkingDirectories, true);
  assert.deepEqual(read(marker), { settingsVersion: SETTINGS_VERSION }, 'a new home is already migrated');
  assert.deepEqual(created.permissions.deny, [...SELF_DENY, ...CRED_DENY]);
  assert.equal(created.permissions.defaultMode, undefined, 'auto is ignored from project settings: the engine sets the mode');
  // Idempotent: nothing to add, file untouched.
  const before = fs.readFileSync(file, 'utf8');
  assert.equal(ensureHomeSettings(home, warn), false);
  assert.equal(fs.readFileSync(file, 'utf8'), before);

  // The one-time migration: a home from a test build (read block on, no
  // marker) loses the read block, and keeps everything else.
  fs.rmSync(marker);
  fs.writeFileSync(file, JSON.stringify({ permissions: { ...initialHomeSettings().permissions, blockReadsOutsideWorkingDirectories: true, allow: ['Bash(npm test)'] } }));
  assert.equal(ensureHomeSettings(home, warn), true);
  assert.ok(!('blockReadsOutsideWorkingDirectories' in read(file).permissions));
  assert.deepEqual(read(file).permissions.allow, ['Bash(npm test)']);
  assert.equal(read(marker).settingsVersion, SETTINGS_VERSION);
  // A user who turns it on again keeps it.
  const again = read(file);
  again.permissions.blockReadsOutsideWorkingDirectories = true;
  fs.writeFileSync(file, JSON.stringify(again));
  assert.equal(ensureHomeSettings(home, warn), false);
  assert.equal(read(file).permissions.blockReadsOutsideWorkingDirectories, true, "the user's re-added read block stays");
  // A false value from before the migration isn't ours: kept.
  fs.rmSync(marker);
  fs.writeFileSync(file, JSON.stringify({ permissions: { blockReadsOutsideWorkingDirectories: false } }));
  ensureHomeSettings(home, warn);
  assert.equal(read(file).permissions.blockReadsOutsideWorkingDirectories, false);
  // An invalid file waits: the migration runs once it can be read.
  fs.rmSync(marker);
  fs.writeFileSync(file, '{ broken');
  ensureHomeSettings(home, () => {});
  assert.ok(!fs.existsSync(marker));
  fs.writeFileSync(file, JSON.stringify({ permissions: { blockReadsOutsideWorkingDirectories: true } }));
  ensureHomeSettings(home, warn);
  assert.ok(!('blockReadsOutsideWorkingDirectories' in read(file).permissions));

  // An older home: user values kept, missing keys added, nothing removed.
  const old = {
    model: 'opus',
    permissions: { allow: ['mcp__agent__*', 'Edit(/MEMORY.md)'], ask: ['Edit(/ROLE.md)'], deny: ['Read(./secrets/**)', 'Read(~/.ssh/**)', GH_DENY], blockReadsOutsideWorkingDirectories: false, defaultMode: 'acceptEdits' },
    sandbox: { enabled: true },
  };
  fs.writeFileSync(file, JSON.stringify(old));
  assert.equal(ensureHomeSettings(home, warn), true);
  const merged = read(file);
  assert.equal(merged.model, 'opus');
  assert.deepEqual(merged.sandbox, { enabled: true }, 'other keys are left alone');
  assert.equal(merged.permissions.blockReadsOutsideWorkingDirectories, false, "the user's value wins");
  assert.equal(merged.permissions.blockWritesOutsideWorkingDirectories, true);
  assert.equal(merged.permissions.defaultMode, 'acceptEdits');
  assert.deepEqual(merged.permissions.allow, old.permissions.allow);
  assert.deepEqual(merged.permissions.ask, old.permissions.ask);
  // Missing entries appended once, the user's own (and duplicates of ours) kept.
  assert.deepEqual(merged.permissions.deny, ['Read(./secrets/**)', 'Read(~/.ssh/**)', GH_DENY, ...SELF_DENY, ...CRED_DENY.filter((r) => r !== 'Read(~/.ssh/**)')]);
  assert.equal(ensureHomeSettings(home, warn), false, 'nothing left to add');

  // No permissions block at all.
  fs.writeFileSync(file, JSON.stringify({ env: { A: '1' } }));
  ensureHomeSettings(home, warn);
  assert.deepEqual(read(file), { env: { A: '1' }, permissions: { blockWritesOutsideWorkingDirectories: true, deny: [...SELF_DENY, ...CRED_DENY] } });

  // Invalid files are never rewritten.
  assert.equal(logs.length, 0);
  fs.writeFileSync(file, '{ not json');
  assert.equal(ensureHomeSettings(home, warn), false);
  assert.equal(fs.readFileSync(file, 'utf8'), '{ not json');
  assert.match(logs[0], /invalid JSON/);
  fs.writeFileSync(file, JSON.stringify({ permissions: [] }));
  assert.equal(ensureHomeSettings(home, warn), false);
  assert.match(logs[1], /not an object/);
  fs.writeFileSync(file, JSON.stringify({ permissions: { deny: 'x' } }));
  ensureHomeSettings(home, warn);
  assert.equal(read(file).permissions.deny, 'x');
  assert.equal(read(file).permissions.blockWritesOutsideWorkingDirectories, true);

  // taskPermissions: both files, absolute paths, self-deny always there.
  fs.writeFileSync(file, JSON.stringify(initialHomeSettings()));
  fs.writeFileSync(local, JSON.stringify({ permissions: { defaultMode: 'auto', additionalDirectories: ['/x'], deny: ['Bash(rm -rf *)', 'Read(./private/**)'], blockReadsOutsideWorkingDirectories: false } }));
  const tp = taskPermissions(home, warn);
  assert.equal(tp.defaultMode, undefined);
  assert.equal(tp.additionalDirectories, undefined);
  assert.equal(tp.blockReadsOutsideWorkingDirectories, false, 'settings.local.json wins');
  assert.equal(tp.blockWritesOutsideWorkingDirectories, true);
  assert.deepEqual(tp.allow, ['mcp__agent__*', `Edit(/${home}/MEMORY.md)`, `Edit(/${home}/state/**)`]);
  assert.deepEqual(tp.ask, [`Edit(/${home}/ROLE.md)`, `Edit(/${home}/CLAUDE.md)`]);
  assert.deepEqual(tp.deny, [`Edit(/${file})`, `Edit(/${local})`, ...CRED_DENY, 'Bash(rm -rf *)', `Read(/${home}/private/**)`]);
  // Without any file: the defaults, credential denies included.
  fs.rmSync(path.join(home, '.claude'), { recursive: true });
  assert.deepEqual(taskPermissions(home, warn), { blockWritesOutsideWorkingDirectories: true, deny: [`Edit(/${file})`, `Edit(/${local})`, ...CRED_DENY] });
  fs.rmSync(home, { recursive: true, force: true });
}

// AcpSession._applyInitialMode against a stand-in adapter connection.
{
  const AcpSession = createRequire(import.meta.url)('../src/acp/acp-session.cjs');
  const modes = (current, ids = ['default', 'acceptEdits', 'plan', 'auto']) => ({ currentModeId: current, availableModes: ids.map((id) => ({ id, name: id })) });
  const warnings = [];
  const realWarn = console.warn;
  console.warn = (m) => warnings.push(m);
  // `fallback`: the mode the adapter switches to instead of auto (a model
  // without auto), announced as a current_mode_update before it answers.
  const session = (modeState, want, { fallback = null, fail = false } = {}) => {
    const s = new AcpSession({ cwd: os.tmpdir(), initialMode: () => want });
    s.acpSessionId = 'sid';
    s.modeState = modeState;
    s.calls = [];
    s._conn = {
      setSessionMode: async ({ modeId }) => {
        s.calls.push(modeId);
        if (fail) throw new Error('nope');
        if (modeId === 'auto' && fallback) s._onUpdate({ sessionId: 'sid', update: { sessionUpdate: 'current_mode_update', currentModeId: fallback } });
        return {};
      },
    };
    return s;
  };
  try {
    let s = session(modes('default'), 'auto');
    await s._applyInitialMode();
    assert.deepEqual(s.calls, ['auto']);
    assert.equal(s.modeState.currentModeId, 'auto');

    s = session(modes('auto'), 'auto');
    await s._applyInitialMode();
    assert.deepEqual(s.calls, [], 'already in auto');

    s = session(modes('default'), null);
    await s._applyInitialMode();
    assert.deepEqual(s.calls, [], 'no initial mode: left to the adapter');

    s = session(modes('default', ['default', 'acceptEdits', 'plan']), 'auto');
    await s._applyInitialMode();
    assert.deepEqual(s.calls, [], 'auto turned off by settings');
    assert.equal(s.modeState.currentModeId, 'default');
    assert.match(warnings.at(-1), /not available \(turned off by settings\)/);

    s = session(modes('default'), 'auto', { fallback: 'acceptEdits' });
    await s._applyInitialMode();
    assert.deepEqual(s.calls, ['auto', 'default'], 'model without auto: Manual, not acceptEdits');
    assert.equal(s.modeState.currentModeId, 'default');
    assert.match(warnings.at(-1), /not available for this model/);

    s = session(modes('plan'), 'auto', { fail: true });
    await s._applyInitialMode();
    assert.equal(s.modeState.currentModeId, 'plan');
    assert.match(warnings.at(-1), /could not switch to auto/);
  } finally {
    console.warn = realWarn;
  }
}

// AgentStore against a throwaway HOME (the engine's paths come from
// os.homedir() at import time, so in a child process).
{
  const home = fs.mkdtempSync(path.join(os.tmpdir(), 'agent-home-'));
  const r = spawnSync(process.execPath, [path.join(import.meta.dirname, 'check-agent-session-options.mjs')], {
    env: { ...process.env, HOME: home, USERPROFILE: home }, encoding: 'utf8',
  });
  process.stdout.write(r.stdout);
  process.stderr.write(r.stderr);
  fs.rmSync(home, { recursive: true, force: true });
  assert.equal(r.status, 0, 'session options checks failed');
}

console.log('agent-home: all checks passed');
