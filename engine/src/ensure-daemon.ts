// Ensures the engine daemon is running and reachable, spawning it detached if
// not. Detached (not a managed child) is deliberate: the daemon outlives the
// client so sessions survive an app restart — the client just reconnects. This
// is the local analogue of VS Code Server persisting on the remote host.

import { execFileSync, spawn } from 'child_process';
import * as fs from 'fs';
import * as net from 'net';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { SOCKET_PATH, LOG_DIR, DAEMON_LOG, PID_FILE, ENGINE_ID, STATE_DIR } from './constants.js';
import { ENGINE_ID_ARG, STATE_DIR_ARG, listProcesses, parseDaemonCmd, staleDaemons, terminate, type ProcInfo } from './daemon-procs.js';

const __dirname = path.dirname(fileURLToPath(import.meta.url));

const LOG_ROTATE_BYTES = 10 * 1024 * 1024;

// The daemon's stdout/stderr go to an append-only log file rather than being
// discarded, so a crash leaves evidence — notably V8's own "FATAL ERROR: ...
// heap limit" line, which it prints just before aborting and which no JS-level
// handler can capture. The file is rotated (one previous generation kept) at
// spawn time. Returns null if the log can't be opened; the daemon still starts.
function openDaemonLog(): number | null {
  try {
    fs.mkdirSync(LOG_DIR, { recursive: true });
    try {
      if (fs.statSync(DAEMON_LOG).size > LOG_ROTATE_BYTES) fs.renameSync(DAEMON_LOG, `${DAEMON_LOG}.1`);
    } catch { /* no log yet */ }
    return fs.openSync(DAEMON_LOG, 'a');
  } catch {
    return null;
  }
}

function canConnect(): Promise<boolean> {
  return new Promise((resolve) => {
    const sock = net.createConnection(SOCKET_PATH);
    sock.once('connect', () => { sock.destroy(); resolve(true); });
    sock.once('error', () => resolve(false));
  });
}

function isAlive(pid: number): boolean {
  try { process.kill(pid, 0); return true; } catch (err: any) { return err?.code === 'EPERM'; }
}

/** The command line of `pid`, or null. */
function commandOf(pid: number): string | null {
  try {
    return process.platform === 'linux'
      ? fs.readFileSync(`/proc/${pid}/cmdline`, 'utf8').split('\0').filter(Boolean).join(' ')
      : execFileSync('ps', ['-p', String(pid), '-o', 'command='], { encoding: 'utf8', timeout: 2000 }).trim();
  } catch {
    return null;
  }
}

// One engine daemon per user and state dir. Our socket is keyed on ENGINE_ID,
// so when this client can't reach a daemon on it, any other engine daemon of
// this state dir is another build (older, or newer) — and PID_FILE may name a
// hung one of ours. They would all share sessions.json and the other state
// files, so retire them first:
//  - the daemon in PID_FILE, whatever its build (as long as it is one of our
//    daemons: a stale pid file's pid may now belong to anything);
//  - every other engine daemon of this user and state dir whose identity
//    differs from ours (or can't be told), found by command line — previous
//    builds leave more than one behind, and an older client that reconnects
//    starts its own build's daemon again (the next connect here retires it).
// SIGTERM runs a daemon's shutdown (adapters stop, every running session is
// persisted as 'suspended'), then the new daemon loads sessions.json and
// offers them for resume. SIGKILL only if one hasn't gone after 5 s;
// sessions.json is written on every change, and the loader marks
// still-'running' sessions as suspended anyway.
export async function retirePreviousDaemons(list: (keep: (cmd: string) => boolean) => ProcInfo[] = listProcesses): Promise<number[]> {
  if (process.platform === 'win32') return []; // Windows hosts aren't supported targets
  const pids = new Set<number>();
  let procs: ProcInfo[] = [];
  try {
    procs = list((cmd) => parseDaemonCmd(cmd, __dirname) !== null);
    for (const p of staleDaemons(procs, { engineId: ENGINE_ID, stateDir: STATE_DIR, ownDist: __dirname, selfPid: process.pid })) pids.add(p.pid);
  } catch (e) {
    console.warn(`[engine] can't list processes to retire older daemons: ${(e as Error).message}`);
  }
  try {
    const pid = parseInt(fs.readFileSync(PID_FILE, 'utf8').trim(), 10);
    if (Number.isInteger(pid) && pid > 0 && pid !== process.pid && isAlive(pid)) {
      const cmd = procs.find((p) => p.pid === pid)?.cmd ?? commandOf(pid);
      if (cmd && parseDaemonCmd(cmd, __dirname)) pids.add(pid);
    }
  } catch { /* no pid file: none running (or it shut down cleanly) */ }
  if (pids.size) await terminate([...pids]);
  return [...pids];
}

export interface EnsureDaemonOptions {
  /** Node binary to launch the daemon with. Defaults to process.execPath. */
  nodePath?: string;
  /** Give the daemon's sessions the agent-studio MCP tools. Only the desktop
   *  app's own local engine sets this; remote hosts (started via cli.js) don't. */
  studioMcp?: boolean;
}

export async function ensureDaemon(opts: EnsureDaemonOptions = {}): Promise<void> {
  if (await canConnect()) return;

  await retirePreviousDaemons();

  // daemon.js sits beside this module in dist/. ELECTRON_RUN_AS_NODE lets an
  // Electron host launch it as plain Node (harmlessly ignored by a real node).
  const daemonJs = path.join(__dirname, 'daemon.js');
  const logFd = openDaemonLog();
  const out = logFd ?? 'ignore';
  // The markers let a later client tell this daemon's build and state dir.
  const child = spawn(opts.nodePath || process.execPath, [daemonJs, `${ENGINE_ID_ARG}${ENGINE_ID}`, `${STATE_DIR_ARG}${STATE_DIR}`], {
    detached: true,
    stdio: ['ignore', out, out],
    env: { ...process.env, ELECTRON_RUN_AS_NODE: '1', ...(opts.studioMcp ? { AGENT_STUDIO_MCP: '1' } : {}) },
  });
  child.unref();
  if (logFd !== null) fs.closeSync(logFd); // the child holds its own copy

  for (let i = 0; i < 40; i++) {
    await new Promise((r) => setTimeout(r, 100));
    if (await canConnect()) return;
  }
  throw new Error('agent-studio engine daemon did not come up within 4s');
}
