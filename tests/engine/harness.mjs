// Runs a real engine daemon in a throwaway sandbox for the contract tests.
//
// - Builds nothing: it uses engine/dist (run `npm run build` in engine/ first;
//   `npm test` does). The dist files are copied into the sandbox so the daemon
//   resolves its runtime dependencies from a sandbox node_modules, where the
//   Claude ACP adapter is replaced by tests/engine/fake-adapter.mjs.
// - HOME points into the sandbox, so the engine's state dir (~/.agent-studio),
//   Claude's config dir and every agent/account folder live there. Nothing of the
//   user's real ~/.agent-studio or ~/.claude is read or written, and the user's
//   own daemon is never touched (ensure-daemon only retires daemons of the same
//   state dir).
// - CLAUDE_CONFIG_DIR is set explicitly (to the sandbox's ~/.claude) so no
//   Keychain lookup can match the user's real Claude login, PATH is minimal (no
//   `claude`, no `gh`), and API-key env vars are dropped: no network calls.
// - The daemon is started the way the app's remote bootstrap does it
//   (`node dist/cli.js connect-info` → ensure-daemon → `{ socket, version }`), and
//   tests talk to it over the real socket with tests/engine/wire.mjs.

import { execFileSync, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { WireClient, sessionManager } from './wire.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
export const REPO = path.resolve(here, '..', '..');
const ENGINE = path.join(REPO, 'engine');

export function assertEngineBuilt() {
  const need = ['daemon.js', 'cli.js', 'client.js', 'studio-mcp.js'];
  const missing = need.filter((f) => !fs.existsSync(path.join(ENGINE, 'dist', f)));
  if (missing.length) throw new Error(`engine/dist is missing ${missing.join(', ')} — run: (cd engine && npm run build)`);
  if (!fs.existsSync(path.join(ENGINE, 'node_modules', '@agentclientprotocol', 'sdk'))) {
    throw new Error('engine/node_modules is missing — run: (cd engine && npm ci --ignore-scripts)');
  }
}

export class Sandbox {
  constructor() {
    assertEngineBuilt();
    // Short base path: Unix socket paths are limited to ~104 bytes on macOS.
    const base = fs.existsSync('/tmp') ? '/tmp' : os.tmpdir();
    // realpath: on macOS /tmp is a symlink and git reports resolved paths.
    this.root = fs.realpathSync(fs.mkdtempSync(path.join(base, 'ase-')));
    this.home = path.join(this.root, 'h');
    this.stateDir = path.join(this.home, '.agent-studio');
    this.claudeDir = path.join(this.home, '.claude');
    this.engineDir = path.join(this.root, 'engine');
    fs.mkdirSync(this.claudeDir, { recursive: true });
    this._installEngine();
    this.env = this._env();
    this.clients = [];
  }

  _installEngine() {
    const dist = path.join(this.engineDir, 'dist');
    fs.mkdirSync(dist, { recursive: true });
    for (const f of fs.readdirSync(path.join(ENGINE, 'dist'))) {
      if (f.endsWith('.js')) fs.copyFileSync(path.join(ENGINE, 'dist', f), path.join(dist, f));
    }
    fs.copyFileSync(path.join(ENGINE, 'package.json'), path.join(this.engineDir, 'package.json'));
    const scope = path.join(this.engineDir, 'node_modules', '@agentclientprotocol');
    fs.mkdirSync(scope, { recursive: true });
    fs.symlinkSync(path.join(ENGINE, 'node_modules', '@agentclientprotocol', 'sdk'), path.join(scope, 'sdk'), 'dir');
    const fake = path.join(scope, 'claude-agent-acp');
    fs.mkdirSync(path.join(fake, 'dist'), { recursive: true });
    fs.writeFileSync(path.join(fake, 'package.json'), JSON.stringify({ name: '@agentclientprotocol/claude-agent-acp', version: '0.0.0-fake', type: 'module', main: 'dist/index.js' }));
    fs.copyFileSync(path.join(here, 'fake-adapter.mjs'), path.join(fake, 'dist', 'index.js'));
  }

  _env() {
    const env = {};
    for (const [k, v] of Object.entries(process.env)) {
      if (/^(ANTHROPIC_|CLAUDE_|AGENT_STUDIO_|XDG_RUNTIME_DIR$|GH_|GITHUB_TOKEN$|ELECTRON_RUN_AS_NODE$)/.test(k)) continue;
      env[k] = v;
    }
    return {
      ...env,
      HOME: this.home,
      USERPROFILE: this.home,
      CLAUDE_CONFIG_DIR: this.claudeDir,
      PATH: [path.dirname(process.execPath), '/usr/bin', '/bin'].join(path.delimiter),
      AGENT_STUDIO_IDLE_SUSPEND_MS: '0',
      GIT_CONFIG_NOSYSTEM: '1',
      GIT_AUTHOR_NAME: 'Test', GIT_AUTHOR_EMAIL: 'test@example.invalid',
      GIT_COMMITTER_NAME: 'Test', GIT_COMMITTER_EMAIL: 'test@example.invalid',
    };
  }

  cli(...args) {
    return spawnSync(process.execPath, [path.join(this.engineDir, 'dist', 'cli.js'), ...args], { env: this.env, encoding: 'utf8', timeout: 30_000 });
  }

  /** `cli.js connect-info`: ensures the daemon, returns { socket, version }. */
  connectInfo() {
    const r = this.cli('connect-info');
    if (r.status !== 0) throw new Error(`connect-info failed (${r.status}): ${r.stderr}\n${this.log()}`);
    const line = r.stdout.trim().split('\n').filter((l) => l.startsWith('{')).pop();
    this.info = JSON.parse(line);
    return this.info;
  }

  async connect(ctx = 'contract-test') {
    const info = this.info ?? this.connectInfo();
    const c = await WireClient.connect(info.socket, ctx);
    this.clients.push(c);
    return { c, sm: sessionManager(c) };
  }

  pid() {
    try { return Number(fs.readFileSync(path.join(this.stateDir, 'daemon.pid'), 'utf8').trim()); } catch { return null; }
  }

  log() {
    try { return fs.readFileSync(path.join(this.stateDir, 'logs', 'engine.log'), 'utf8'); } catch { return ''; }
  }

  /** SIGTERM the daemon and wait for it to go (its shutdown persists sessions). */
  async stopDaemon() {
    for (const c of this.clients.splice(0)) c.close();
    const pid = this.pid();
    if (!pid) return;
    try { process.kill(pid, 'SIGTERM'); } catch { return; }
    for (let i = 0; i < 100; i++) {
      try { process.kill(pid, 0); } catch { break; }
      await new Promise((r) => setTimeout(r, 50));
    }
    this.info = null;
  }

  async dispose() {
    await this.stopDaemon();
    // git worktrees and agent homes live under root; remove everything.
    fs.rmSync(this.root, { recursive: true, force: true });
  }

  /** A small git repository inside the sandbox (for agent task worktrees). */
  makeRepo(name = 'repo') {
    const dir = path.join(this.root, name);
    fs.mkdirSync(dir, { recursive: true });
    const g = (...a) => execFileSync('git', a, { cwd: dir, env: this.env, stdio: 'pipe' });
    g('init', '-q', '-b', 'main');
    fs.writeFileSync(path.join(dir, 'README.md'), '# test\n');
    g('add', '-A');
    g('commit', '-q', '-m', 'init');
    return dir;
  }
}

// ── helpers ───────────────────────────────────────────────────────────────────

/** Resolves with the first value `cb`-fed events produce that satisfies `pred`. */
export function waitFor(subscribe, pred, timeoutMs = 10_000, what = 'event') {
  return new Promise((resolve, reject) => {
    let sub;
    const timer = setTimeout(() => { sub?.dispose(); reject(new Error(`timed out waiting for ${what}`)); }, timeoutMs);
    sub = subscribe((v) => {
      if (!pred(v)) return;
      clearTimeout(timer);
      sub.dispose();
      resolve(v);
    });
  });
}

/** Collects a session's events until `pred(event, all)` is true. */
export function collectEvents(sm, sid, pred, timeoutMs = 10_000) {
  const events = [];
  return new Promise((resolve, reject) => {
    let sub;
    const timer = setTimeout(() => { sub?.dispose(); reject(new Error(`timed out; got ${events.map((e) => e.type).join(',')}`)); }, timeoutMs);
    sub = sm.onSessionEvent(sid, (e) => {
      events.push(e);
      if (pred(e, events)) { clearTimeout(timer); sub.dispose(); resolve(events); }
    });
  });
}

/** Polls `fn` until it returns a truthy value. */
export async function until(fn, timeoutMs = 10_000, what = 'condition') {
  const end = Date.now() + timeoutMs;
  for (;;) {
    const v = await fn();
    if (v) return v;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 50));
  }
}

/** Waits until the session's adapter is ready (snapshot has an acpSessionId and modeState). */
export function ready(sm, sid, timeoutMs = 10_000) {
  return until(async () => {
    const s = await sm.snapshot(sid);
    return s && s.acpSessionId && s.modeState ? s : null;
  }, timeoutMs, `session ${sid} ready`);
}

export const text = (t) => [{ type: 'text', text: t }];
