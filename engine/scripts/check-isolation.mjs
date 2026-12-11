// Checks isolated mode's bwrap argument builder and config-folder setup
// (src/acp/isolation.ts). Pure: runs on any OS, never starts bwrap.
// Run: node scripts/check-isolation.mjs  (Node 22.18+, which strips TS types)

import assert from 'assert/strict';
import fs from 'fs';
import os from 'os';
import path from 'path';
import { bwrapArgs, describeCommand, guardExposure, prepareConfigDir, secretPaths, syncClaudeJson, SYSTEM_RO } from '../src/acp/isolation.ts';

const H = '/home/u';
const STATE = `${H}/.agent-studio`;
const AGENTS = `${STATE}/agents`;
const AGENT = `${AGENTS}/dev-abc123`;
const CFG = `${STATE}/isolation/dev-abc123/claude`;

/** A plan like AgentStore.isolationPlan builds; `over` replaces fields. */
function plan(over = {}) {
  const allowGh = over.allowGh ?? false;
  delete over.allowGh;
  return {
    hostHome: H,
    cwd: AGENT,
    writable: [AGENT],
    readOnly: [AGENT],
    protect: [`${AGENT}/.claude/settings.json`, `${AGENT}/.claude/settings.local.json`],
    configDir: CFG,
    configBinds: [
      { src: `${H}/.claude/settings.json`, dest: `${CFG}/settings.json`, rw: false },
      { src: `${H}/.claude/skills`, dest: `${CFG}/skills`, rw: false },
      { src: `${H}/.claude/.credentials.json`, dest: `${CFG}/.credentials.json`, rw: true },
    ],
    runtime: [`${H}/.nvm/versions/node/v22.18.0`, `${H}/.agent-studio-server/0.5.13+abc/`, '/usr'],
    system: SYSTEM_RO,
    extraRo: [`${H}/.gitconfig`, `${H}/.config/git`, ...(allowGh ? [`${H}/.config/gh`] : []), '/run/systemd/resolve'],
    sockets: [`${STATE}/isolation/dev-abc123/sock/s1.sock`],
    secrets: secretPaths(H, { allowGh }),
    containers: [H, STATE, AGENTS, `${STATE}/accounts`, `${STATE}/isolation`, `${STATE}/agent-plugins`],
    ...over,
  };
}

/** [flag, src, dest] triples of the bind mounts, in order. */
function binds(args) {
  const out = [];
  for (let i = 0; i < args.length; i++) {
    if (['--bind', '--ro-bind', '--ro-bind-try'].includes(args[i])) { out.push([args[i], args[i + 1], args[i + 2]]); i += 2; }
  }
  return out;
}
const modeOf = (args, dest) => binds(args).filter((b) => b[2] === dest).map((b) => b[0]).pop();
const indexOf = (args, dest) => binds(args).findIndex((b) => b[2] === dest);
/** Every host path a box shows (bind sources). */
const shown = (args) => binds(args).map((b) => b[1]);
const within = (p, dir) => { const r = path.relative(dir, p); return r === '' || (!!r && !r.startsWith('..') && !path.isAbsolute(r)); };

function assertNoSecrets(args, extra = []) {
  const secrets = [...secretPaths(H, { allowGh: false }).filter((s) => !s.endsWith('/.config/gh')), ...extra];
  for (const src of shown(args)) {
    for (const s of secrets) assert.ok(!within(src, s) && !within(s, src), `${src} exposes ${s}`);
    assert.notEqual(src, H, 'the whole home is shown');
    assert.notEqual(src, '/', 'the root is shown');
  }
}

// ── front chat: cwd = home, read-write; its settings files read-only on top ──
{
  const args = bwrapArgs(plan());
  assert.equal(args[0], '--die-with-parent');
  for (const f of ['--unshare-pid', '--new-session', '--unshare-ipc']) assert.ok(args.includes(f), f);
  assert.ok(!args.includes('--unshare-net'), 'network stays shared');
  assert.ok(!args.includes('--unshare-all'));
  // Home and /tmp are throwaway tmpfs, mounted before any bind under them.
  const tmpfsHome = args.findIndex((a, i) => a === '--tmpfs' && args[i + 1] === H);
  assert.ok(tmpfsHome > 0);
  assert.ok(tmpfsHome < args.indexOf('--bind'), 'home tmpfs before the binds');
  assert.ok(args.includes('/tmp') && args[args.indexOf('/tmp') - 1] === '--tmpfs');
  assert.equal(modeOf(args, AGENT), '--bind', 'front chat home is writable');
  assert.equal(modeOf(args, `${AGENT}/.claude/settings.json`), '--ro-bind');
  assert.equal(modeOf(args, `${AGENT}/.claude/settings.local.json`), '--ro-bind');
  assert.ok(indexOf(args, AGENT) < indexOf(args, `${AGENT}/.claude/settings.json`), 'protect after its folder');
  // Claude config: private folder rw, shared settings ro, the login rw.
  assert.equal(modeOf(args, CFG), '--bind');
  assert.equal(modeOf(args, `${CFG}/settings.json`), '--ro-bind');
  assert.equal(modeOf(args, `${CFG}/skills`), '--ro-bind');
  assert.equal(modeOf(args, `${CFG}/.credentials.json`), '--bind');
  assert.ok(indexOf(args, CFG) < indexOf(args, `${CFG}/settings.json`));
  // Runtime ro; one under /usr is left to the system mount.
  assert.equal(modeOf(args, `${H}/.nvm/versions/node/v22.18.0`), '--ro-bind');
  assert.equal(modeOf(args, `${H}/.agent-studio-server/0.5.13+abc`), '--ro-bind', 'trailing slash normalized');
  assert.equal(binds(args).filter((b) => b[2] === '/usr').length, 1);
  assert.equal(modeOf(args, '/usr'), '--ro-bind-try');
  assert.equal(modeOf(args, '/etc'), '--ro-bind-try');
  // git config read-only (if present); gh config absent without allowGh.
  assert.equal(modeOf(args, `${H}/.gitconfig`), '--ro-bind-try');
  assert.equal(modeOf(args, `${H}/.config/gh`), undefined);
  assert.equal(modeOf(args, `${STATE}/isolation/dev-abc123/sock/s1.sock`), '--bind');
  assert.deepEqual(args.slice(-2), ['--chdir', AGENT]);
  assertNoSecrets(args, [`${H}/.config/gh`]);
  // Nothing else from the home: every source under it is one of the plan's.
  const allowed = [AGENT, CFG, `${H}/.claude/settings.json`, `${H}/.claude/skills`, `${H}/.claude/.credentials.json`,
    `${H}/.nvm/versions/node/v22.18.0`, `${H}/.agent-studio-server/0.5.13+abc`, `${H}/.gitconfig`, `${H}/.config/git`,
    `${STATE}/isolation/dev-abc123/sock/s1.sock`];
  for (const src of shown(args).filter((s) => within(s, H))) {
    assert.ok(allowed.some((a) => within(src, a)), `unexpected ${src}`);
  }
  assert.ok(!shown(args).includes(`${H}/.claude`), 'never the whole ~/.claude');
}

// ── worktree task: home read-only, worktree and its clone writable inside it ──
{
  const wt = `${AGENT}/work/fix-bug-x1`;
  const clone = `${AGENT}/repos/app`;
  const plugin = `${STATE}/agent-plugins/dev-abc123`;
  const args = bwrapArgs(plan({ cwd: wt, writable: [wt, clone], readOnly: [AGENT, plugin] }));
  assert.equal(modeOf(args, AGENT), '--ro-bind');
  assert.equal(modeOf(args, wt), '--bind');
  assert.equal(modeOf(args, clone), '--bind');
  assert.equal(modeOf(args, plugin), '--ro-bind');
  assert.ok(indexOf(args, AGENT) < indexOf(args, wt), 'home before the worktree inside it');
  assert.ok(indexOf(args, AGENT) < indexOf(args, clone));
  assert.deepEqual(args.slice(-2), ['--chdir', wt]);
  assertNoSecrets(args, [`${H}/.config/gh`]);
}

// ── plain task folder in the home ──
{
  const t = `${AGENT}/work/notes-z9`;
  const args = bwrapArgs(plan({ cwd: t, writable: [t] }));
  assert.equal(modeOf(args, AGENT), '--ro-bind');
  assert.equal(modeOf(args, t), '--bind');
  assert.deepEqual(args.slice(-2), ['--chdir', t]);
}

// ── allowed folders: read-write, anywhere they are (outside the home too) ──
{
  const wt = `${AGENT}/work/feat-y`;
  const args = bwrapArgs(plan({ cwd: wt, writable: [wt, `${H}/src/project`, '/srv/data'] }));
  assert.equal(modeOf(args, `${H}/src/project`), '--bind');
  assert.equal(modeOf(args, '/srv/data'), '--bind');
  assert.equal(modeOf(args, `${H}/src`), undefined, 'not its parent');
}

// ── allowGh on: ~/.config/gh read-only; off: refusing to show it at all ──
{
  const on = bwrapArgs(plan({ allowGh: true }));
  assert.equal(modeOf(on, `${H}/.config/gh`), '--ro-bind-try');
  assertNoSecrets(on);
  assert.throws(() => bwrapArgs(plan({ extraRo: [`${H}/.config/gh`] })), /credentials/);
  assert.throws(() => bwrapArgs(plan({ writable: [AGENT, `${H}/.config`] })), /credentials/);
  assert.throws(() => bwrapArgs(plan({ writable: [AGENT, `${H}/.config/gh/hosts.yml`] })), /\.config\/gh/);
  // With gh allowed, ~/.config is still refused (it holds gcloud, op…).
  assert.throws(() => bwrapArgs(plan({ allowGh: true, writable: [AGENT, `${H}/.config`] })), /credentials/);
}

// ── another account: its folder's login, shared entries from ~/.claude ──
{
  const acct = `${STATE}/accounts/work-ab12`;
  const args = bwrapArgs(plan({
    configBinds: [
      { src: `${H}/.claude/settings.json`, dest: `${CFG}/settings.json`, rw: false },
      { src: `${acct}/.credentials.json`, dest: `${CFG}/.credentials.json`, rw: true },
    ],
  }));
  assert.equal(modeOf(args, `${CFG}/.credentials.json`), '--bind');
  assert.equal(binds(args).find((b) => b[2] === `${CFG}/.credentials.json`)[1], `${acct}/.credentials.json`);
  assert.ok(!shown(args).includes(acct), 'not the whole account folder');
  // The accounts folder itself (every account's login) is never shown.
  assert.throws(() => bwrapArgs(plan({ readOnly: [AGENT, `${STATE}/accounts`] })), /never shown whole/);
  // A config entry must land inside the private folder.
  assert.throws(() => bwrapArgs(plan({ configBinds: [{ src: '/x', dest: `${H}/.bashrc`, rw: true }] })), /outside/);
}

// ── refusals: secrets, the home, other agents, the root, relative paths ──
{
  for (const p of [`${H}/.ssh`, `${H}/.ssh/id_ed25519`, `${H}/.aws`, `${H}/.gnupg`, `${H}/.netrc`, `${H}/.docker`, `${H}/.kube/config`]) {
    assert.throws(() => bwrapArgs(plan({ writable: [AGENT, p] })), /credentials/, p);
    assert.throws(() => bwrapArgs(plan({ readOnly: [AGENT, p] })), /credentials/, p);
  }
  assert.throws(() => bwrapArgs(plan({ writable: [AGENT, H] })), /credentials|never shown whole/);
  assert.throws(() => bwrapArgs(plan({ writable: [AGENT, AGENTS] })), /never shown whole/);
  assert.throws(() => bwrapArgs(plan({ writable: [AGENT, STATE] })), /never shown whole|credentials/);
  assert.throws(() => bwrapArgs(plan({ writable: [AGENT, "/home"] })), /never shown whole|credentials/);
  assert.throws(() => bwrapArgs(plan({ writable: [AGENT, '/'] })), /whole file system/);
  assert.throws(() => bwrapArgs(plan({ writable: [AGENT, 'relative/dir'] })), /relative/);
  assert.throws(() => bwrapArgs(plan({ runtime: [H] })), /credentials|never shown whole/);
  assert.throws(() => bwrapArgs(plan({ sockets: [`${H}/.ssh/agent.sock`] })), /credentials/);
  // Another agent's home is fine to *name* only if put there; the builder
  // never adds one by itself.
  assert.ok(!shown(bwrapArgs(plan())).some((s) => within(s, AGENTS) && !within(s, AGENT)));
  guardExposure(plan());
}

// ── secrets list ──
{
  const s = secretPaths(H, { allowGh: false });
  for (const rel of ['.ssh', '.aws', '.gnupg', '.config/gh', '.netrc', '.git-credentials']) assert.ok(s.includes(`${H}/${rel}`), rel);
  assert.ok(!secretPaths(H, { allowGh: true }).includes(`${H}/.config/gh`));
}

// ── describeCommand quotes what needs it ──
assert.equal(describeCommand(['bwrap', '--bind', '/a b', '/a b', '--', 'node']), "bwrap --bind '/a b' '/a b' -- node");

// ── prepareConfigDir / syncClaudeJson on a real temp folder ──
{
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'isolation-'));
  const real = path.join(root, 'home', '.claude');
  fs.mkdirSync(path.join(real, 'skills', 'x'), { recursive: true });
  fs.writeFileSync(path.join(real, 'settings.json'), '{"model":"opus"}\n');
  fs.writeFileSync(path.join(real, '.credentials.json'), '{"claudeAiOauth":{}}\n');
  const realJson = path.join(root, 'home', '.claude.json');
  fs.writeFileSync(realJson, JSON.stringify({ oauthAccount: { emailAddress: 'a@b' }, userID: 'u1', hasCompletedOnboarding: true, mcpServers: { secret: { env: { TOKEN: 'x' } } }, projects: { '/p': {} } }));
  const isoDir = path.join(root, 'iso');
  const { configDir, binds: cb } = prepareConfigDir({ realConfigDir: real, realClaudeJson: realJson, isolationDir: isoDir });
  assert.equal(configDir, path.join(isoDir, 'claude'));
  const by = Object.fromEntries(cb.map((b) => [path.basename(b.dest), b]));
  assert.equal(by['settings.json'].src, fs.realpathSync(path.join(real, 'settings.json')));
  assert.equal(by['settings.json'].rw, false);
  assert.equal(by.skills.src, fs.realpathSync(path.join(real, 'skills')));
  assert.equal(by['.credentials.json'].rw, true);
  // Missing entries get an empty stand-in, so the agent can't create them.
  assert.equal(by.agents.src, path.join(isoDir, 'empty', 'dir'));
  assert.equal(by['CLAUDE.md'].src, path.join(isoDir, 'empty', 'file'));
  // Mount points exist with the right kind.
  assert.ok(fs.statSync(path.join(configDir, 'skills')).isDirectory());
  assert.ok(fs.statSync(path.join(configDir, 'settings.json')).isFile());
  assert.ok(fs.statSync(path.join(configDir, '.credentials.json')).isFile());
  // Every bind stays inside the private folder.
  for (const b of cb) assert.ok(within(b.dest, configDir));
  // .claude.json: login keys only — no MCP servers (and their env), no projects.
  const priv = JSON.parse(fs.readFileSync(path.join(configDir, '.claude.json'), 'utf8'));
  assert.deepEqual(priv, { oauthAccount: { emailAddress: 'a@b' }, userID: 'u1', hasCompletedOnboarding: true });
  // Re-sync keeps the private file's own keys and takes login changes.
  fs.writeFileSync(path.join(configDir, '.claude.json'), JSON.stringify({ ...priv, numStartups: 3 }));
  fs.writeFileSync(realJson, JSON.stringify({ oauthAccount: { emailAddress: 'c@d' } }));
  syncClaudeJson(realJson, path.join(configDir, '.claude.json'));
  const again = JSON.parse(fs.readFileSync(path.join(configDir, '.claude.json'), 'utf8'));
  assert.equal(again.oauthAccount.emailAddress, 'c@d');
  assert.equal(again.numStartups, 3);
  // Idempotent; a stand-in turns into the real entry once it exists.
  fs.mkdirSync(path.join(real, 'agents'));
  const second = prepareConfigDir({ realConfigDir: real, realClaudeJson: realJson, isolationDir: isoDir });
  assert.equal(second.binds.find((b) => b.dest.endsWith('/agents')).src, fs.realpathSync(path.join(real, 'agents')));
  // An account folder's links into ~/.claude are followed to their targets.
  const acct = path.join(root, 'acct');
  fs.mkdirSync(acct);
  fs.symlinkSync(path.join(real, 'settings.json'), path.join(acct, 'settings.json'));
  const third = prepareConfigDir({ realConfigDir: acct, realClaudeJson: path.join(acct, '.claude.json'), isolationDir: path.join(root, 'iso2') });
  assert.equal(third.binds.find((b) => b.dest.endsWith('/settings.json')).src, fs.realpathSync(path.join(real, 'settings.json')));
  assert.ok(!third.binds.some((b) => b.dest.endsWith('.credentials.json')), 'no login file, no bind');
  fs.rmSync(root, { recursive: true, force: true });
}

console.log('check-isolation: all good');
