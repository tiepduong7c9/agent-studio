// Checks how ensure-daemon finds and retires other engine builds' daemons
// (src/daemon-procs.ts, retirePreviousDaemons in src/ensure-daemon.ts), with
// stand-in processes under a throwaway HOME. It never signals a process it
// didn't start: the kill test gets its process list from the stand-ins, and the
// real process list (where the sandbox allows one) is only matched, not acted on.
// Run: node scripts/check-daemon-retire.mjs  (Node 22.18+, which strips TS types)

import assert from 'assert/strict';
import { spawn, spawnSync } from 'child_process';
import fs from 'fs';
import module from 'module';
import os from 'os';
import path from 'path';
import { fileURLToPath, pathToFileURL } from 'url';

if (!process.env.CHECK_DAEMON_HOME) {
  // The engine's paths come from os.homedir() at import time: run in a child.
  const home = fs.mkdtempSync(path.join(os.tmpdir(), 'daemon-home-'));
  const r = spawnSync(process.execPath, [fileURLToPath(import.meta.url)], {
    env: { ...process.env, HOME: home, USERPROFILE: home, CHECK_DAEMON_HOME: home, XDG_RUNTIME_DIR: '' }, stdio: 'inherit',
  });
  fs.rmSync(home, { recursive: true, force: true });
  process.exit(r.status ?? 1);
}

const HOME = process.env.CHECK_DAEMON_HOME;
assert.equal(os.homedir(), HOME);

module.registerHooks({
  resolve(specifier, context, next) {
    if (specifier.startsWith('.') && specifier.endsWith('.js') && context.parentURL?.startsWith('file:')) {
      const ts = path.resolve(path.dirname(fileURLToPath(context.parentURL)), specifier).replace(/\.js$/, '.ts');
      if (fs.existsSync(ts)) return next(pathToFileURL(ts).href, context);
    }
    return next(specifier, context);
  },
});

const procs = await import('../src/daemon-procs.ts');
const { ENGINE_ID, STATE_DIR, PID_FILE } = await import('../src/constants.ts');
const { retirePreviousDaemons } = await import('../src/ensure-daemon.ts');
const ownDist = path.resolve(import.meta.dirname, '../src');
assert.equal(STATE_DIR, path.join(HOME, '.agent-studio'));

// --- Command-line matching.
{
  const p = (cmd) => procs.parseDaemonCmd(cmd, '/opt/dev/engine/dist');
  assert.deepEqual(p('/usr/bin/node /home/u/.agent-studio-server/0.5.12/dist/daemon.js'), { id: '0.5.12', stateDir: null });
  assert.deepEqual(p('/usr/bin/node /home/u/.agent-studio-server/0.5.13+61ffc0a3/dist/daemon.js --engine-id=0.5.13+61ffc0a3 --state-dir=/home/u/.agent-studio'), { id: '0.5.13+61ffc0a3', stateDir: '/home/u/.agent-studio' });
  assert.deepEqual(p('/usr/bin/node /home/u/.agent-studio-server/0.5.11/dist/cli.js daemon'), { id: '0.5.11', stateDir: null });
  assert.deepEqual(p('/Applications/Agent Studio.app/Contents/MacOS/Agent Studio /Applications/Agent Studio.app/Contents/Resources/engine/dist/daemon.js'), { id: null, stateDir: null });
  assert.deepEqual(p('node /opt/dev/engine/dist/daemon.js'), { id: null, stateDir: null });
  // Not ours.
  for (const cmd of [
    'node /home/u/.local/share/ccremote/dist/daemon.js',
    'node /home/u/.local/share/ccremote/0.4.0/dist/cli.js daemon',
    'node /home/u/.agent-studio-server/0.5.12/dist/cli.js version',
    'node /home/u/.agent-studio-server/0.5.12/dist/daemon.jsx',
    'vim /home/u/.agent-studio-server/0.5.12/dist/daemon.js.map',
    'grep daemon.js',
  ]) assert.equal(p(cmd), null, cmd);
}

// --- ps parsing (macOS).
{
  const text = '  101   501 /usr/bin/node /x/.agent-studio-server/1/dist/daemon.js\n  102     0 /sbin/launchd\n103 501 -zsh\n';
  assert.deepEqual(procs.parsePs(text, 501), [{ pid: 101, cmd: '/usr/bin/node /x/.agent-studio-server/1/dist/daemon.js' }, { pid: 103, cmd: '-zsh' }]);
  assert.equal(procs.homeFromPsEnv('node /a/daemon.js TERM=xterm HOME=/Users/u LANG=C', 'node /a/daemon.js'), '/Users/u');
  assert.equal(procs.homeFromPsEnv('node /a/daemon.js', 'node /a/daemon.js'), undefined);
}

// --- Stand-in daemons, really started and signalled.
const standIn = (rel) => {
  const f = path.join(HOME, rel);
  fs.mkdirSync(path.dirname(f), { recursive: true });
  fs.writeFileSync(f, "if (process.argv.includes('--stubborn')) process.on('SIGTERM', () => {});\nsetInterval(() => {}, 1000);\nprocess.stdout.write('ready\\n');\n");
  return f;
};
const started = [];
async function start(name, rel, args = [], env = {}) {
  const script = standIn(rel);
  const child = spawn(process.execPath, [script, ...args], { env: { ...process.env, ...env }, stdio: ['ignore', 'pipe', 'inherit'] });
  await new Promise((resolve, reject) => {
    child.stdout.once('data', resolve);
    child.once('exit', () => reject(new Error(`${name} exited early`)));
  });
  const p = { name, child, pid: child.pid, cmd: [process.execPath, script, ...args].join(' '), home: env.HOME ?? HOME };
  started.push(p);
  return p;
}
const alive = (pid) => { try { process.kill(pid, 0); return true; } catch { return false; } };

try {
  const old12 = await start('0.5.12 (folder already pruned)', '.agent-studio-server/0.5.12/dist/daemon.js');
  fs.rmSync(path.join(HOME, '.agent-studio-server', '0.5.12'), { recursive: true });
  const old13 = await start('0.5.13', '.agent-studio-server/0.5.13/dist/daemon.js');
  const oldCli = await start('cli.js daemon', '.agent-studio-server/0.5.11/dist/cli.js', ['daemon']);
  const stubborn = await start('packaged app, ignores SIGTERM', 'Apps/Agent Studio.app/Contents/Resources/engine/dist/daemon.js', ['--stubborn']);
  const current = await start('current build', `.agent-studio-server/${ENGINE_ID}/dist/daemon.js`, [`--engine-id=${ENGINE_ID}`, `--state-dir=${STATE_DIR}`]);
  const currentLocal = await start('current build, packaged', 'Apps2/Agent Studio.app/Contents/Resources/engine/dist/daemon.js', [`--engine-id=${ENGINE_ID}`]);
  const otherHome = await start('other state dir', '.agent-studio-server/0.5.10/dist/daemon.js', [], { HOME: path.join(HOME, 'elsewhere') });
  const otherStateArg = await start('other state dir (marker)', '.agent-studio-server/0.5.9/dist/daemon.js', [`--state-dir=${path.join(HOME, 'elsewhere', '.agent-studio')}`]);
  const ccremote = await start('ccremote', '.local/share/ccremote/dist/daemon.js');
  const ccremoteCli = await start('ccremote cli', '.local/share/ccremote/dist/cli.js', ['daemon']);
  const hung = await start('hung daemon of this build, in PID_FILE', 'Apps3/Agent Studio.app/Contents/Resources/engine/dist/daemon.js', [`--engine-id=${ENGINE_ID}`]);
  fs.mkdirSync(STATE_DIR, { recursive: true });
  fs.writeFileSync(PID_FILE, String(hung.pid));

  // The current process posing as a daemon must never be picked.
  const list = (keep) => [
    ...started.filter((p) => alive(p.pid) && keep(p.cmd)).map(({ pid, cmd, home }) => ({ pid, cmd, home })),
    { pid: process.pid, cmd: `node ${HOME}/.agent-studio-server/0.0.1/dist/daemon.js`, home: HOME },
  ];

  const t0 = Date.now();
  const retired = await retirePreviousDaemons(list);
  const took = Date.now() - t0;
  const expectGone = [old12, old13, oldCli, stubborn, hung];
  const expectKept = [current, currentLocal, otherHome, otherStateArg, ccremote, ccremoteCli];
  assert.deepEqual([...retired].sort(), expectGone.map((p) => p.pid).sort(), 'retired set');
  for (const p of expectGone) assert.ok(!alive(p.pid), `${p.name} is gone`);
  for (const p of expectKept) assert.ok(alive(p.pid), `${p.name} still runs`);
  assert.ok(took >= 4900 && took < 9000, `SIGKILL after the 5 s grace (took ${took} ms)`);
  console.log(`retired ${expectGone.length} stand-ins (the stubborn one by SIGKILL after ${took} ms), kept ${expectKept.length}`);

  // A second pass finds nothing more.
  assert.deepEqual(await retirePreviousDaemons(list), []);

  // Real process list: matched only, never signalled. Every match must be one
  // of our stand-ins (the user's real daemons have another HOME).
  try {
    const real = procs.listProcesses((cmd) => procs.parseDaemonCmd(cmd, ownDist) !== null);
    const stale = procs.staleDaemons(real, { engineId: ENGINE_ID, stateDir: STATE_DIR, ownDist, selfPid: process.pid });
    const mine = new Set(started.map((p) => p.pid));
    for (const p of stale) assert.ok(mine.has(p.pid), `real listing would retire a process this check didn't start: ${p.pid} ${p.cmd}`);
    console.log(`real process listing: ${real.length} engine daemon(s) seen, none outside this check selected`);
  } catch (e) {
    if (e instanceof assert.AssertionError) throw e;
    console.log(`real process listing skipped: ${e.message}`);
  }
} finally {
  for (const p of started) { try { p.child.kill('SIGKILL'); } catch { /* gone */ } }
}

console.log('daemon retirement: all checks passed');
