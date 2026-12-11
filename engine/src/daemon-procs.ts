// Finding this user's engine daemons, so ensure-daemon can retire the ones of
// other engine builds. Every build has its own socket (keyed on ENGINE_ID), but
// they all share the state dir (~/.agent-studio: sessions.json and the rest),
// so only one may run. An older client can still start its own build's daemon
// at any time; the next connect of a newer client retires it again.

import { execFileSync } from 'child_process';
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

export interface ProcInfo {
  pid: number;
  /** The command line, arguments joined by spaces. */
  cmd: string;
  /** The process's HOME, when it can be read. */
  home?: string;
}

/** Marks a daemon's command line with its identity and state dir (daemon.js
 *  ignores its arguments); older daemons lack them. */
export const ENGINE_ID_ARG = '--engine-id=';
export const STATE_DIR_ARG = '--state-dir=';

const escapeRe = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
const DAEMON_TAIL = String.raw`/(?:daemon\.js|cli\.js\s+daemon)(?=\s|$)`;

/** For one of our engine daemons' command lines, its identity (null when the
 *  line doesn't say) and state dir (null likewise); null for anything else.
 *  Ours are `.../dist/daemon.js` (spawned) or `.../dist/cli.js daemon`
 *  (foreground) under ~/.agent-studio-server/<id>/ on remotes, the packaged
 *  app's Resources/engine/, or `ownDist` (this engine's own dist folder).
 *  Other programs' daemons (ccremote's under ~/.local/share/ccremote, …)
 *  don't match. */
export function parseDaemonCmd(cmd: string, ownDist: string): { id: string | null; stateDir: string | null } | null {
  const remote = new RegExp(String.raw`/\.agent-studio-server/([^/\s]+)/dist` + DAEMON_TAIL).exec(cmd);
  const local = new RegExp(String.raw`(?:/Resources/engine/dist|${escapeRe(ownDist.replace(/\/+$/, ''))})` + DAEMON_TAIL).test(cmd);
  if (!remote && !local) return null;
  const arg = (prefix: string) => {
    const m = new RegExp(String.raw`(?:^|\s)${escapeRe(prefix)}(\S+)`).exec(cmd);
    return m ? m[1] : null;
  };
  return { id: arg(ENGINE_ID_ARG) ?? (remote ? remote[1] : null), stateDir: arg(STATE_DIR_ARG) };
}

/** The state dir a daemon uses: what its command line says, else the one its
 *  HOME gives, else the user's default one. */
export function daemonStateDir(p: ProcInfo, parsed: { stateDir: string | null }): string {
  if (parsed.stateDir) return parsed.stateDir;
  return path.join(p.home || os.userInfo().homedir, '.agent-studio');
}

/** `ps -axo pid=,uid=,command=` output → this user's processes. */
export function parsePs(text: string, uid: number): ProcInfo[] {
  const out: ProcInfo[] = [];
  for (const line of text.split('\n')) {
    const m = /^\s*(\d+)\s+(\d+)\s+(.*)$/.exec(line);
    if (m && Number(m[2]) === uid) out.push({ pid: Number(m[1]), cmd: m[3] });
  }
  return out;
}

/** HOME from `ps -E -ww -o command= -p <pid>` output (the command line, then
 *  the environment). */
export function homeFromPsEnv(text: string, cmd: string): string | undefined {
  const env = text.startsWith(cmd) ? text.slice(cmd.length) : text;
  const m = /(?:^|\s)HOME=(\S+)/.exec(env);
  return m ? m[1] : undefined;
}

/** This user's processes whose command line `keep` accepts, with their HOME.
 *  Linux reads /proc; macOS asks ps. Throws if processes can't be listed. */
export function listProcesses(keep: (cmd: string) => boolean): ProcInfo[] {
  const uid = process.getuid?.() ?? -1;
  if (process.platform === 'linux') {
    const out: ProcInfo[] = [];
    for (const name of fs.readdirSync('/proc')) {
      if (!/^\d+$/.test(name)) continue;
      try {
        if (fs.statSync(`/proc/${name}`).uid !== uid) continue;
        const cmd = fs.readFileSync(`/proc/${name}/cmdline`, 'utf8').split('\0').filter(Boolean).join(' ');
        if (!keep(cmd)) continue;
        let home: string | undefined;
        try {
          home = fs.readFileSync(`/proc/${name}/environ`, 'utf8').split('\0').find((e) => e.startsWith('HOME='))?.slice(5);
        } catch { /* not readable */ }
        out.push({ pid: Number(name), cmd, home });
      } catch { /* gone */ }
    }
    return out;
  }
  const text = execFileSync('ps', ['-axo', 'pid=,uid=,command='], { encoding: 'utf8', timeout: 5000, maxBuffer: 16 * 1024 * 1024 });
  return parsePs(text, uid).filter((p) => keep(p.cmd)).map((p) => {
    try {
      const env = execFileSync('ps', ['-E', '-ww', '-o', 'command=', '-p', String(p.pid)], { encoding: 'utf8', timeout: 2000 });
      return { ...p, home: homeFromPsEnv(env.trim(), p.cmd) };
    } catch { return p; }
  });
}

/** The engine daemons that must go: this user's, with the given state dir and
 *  a different identity (unknown counts as different), never `selfPid`. */
export function staleDaemons(procs: ProcInfo[], opts: { engineId: string; stateDir: string; ownDist: string; selfPid: number }): ProcInfo[] {
  return procs.filter((p) => {
    if (p.pid === opts.selfPid) return false;
    const parsed = parseDaemonCmd(p.cmd, opts.ownDist);
    if (!parsed) return false;
    if (path.resolve(daemonStateDir(p, parsed)) !== path.resolve(opts.stateDir)) return false;
    return parsed.id !== opts.engineId;
  });
}

function isAlive(pid: number): boolean {
  try { process.kill(pid, 0); return true; } catch (err: any) { return err?.code === 'EPERM'; }
}

/** SIGTERM every pid (its shutdown suspends and persists its sessions), then
 *  SIGKILL whatever is still there after `graceMs`. */
export async function terminate(pids: number[], graceMs = 5000): Promise<void> {
  const sent = pids.filter((pid) => { try { process.kill(pid, 'SIGTERM'); return true; } catch { return false; } });
  const wait = async (ms: number) => {
    for (let t = 0; t < ms && sent.some(isAlive); t += 100) await new Promise((r) => setTimeout(r, 100));
  };
  await wait(graceMs);
  const left = sent.filter(isAlive);
  for (const pid of left) { try { process.kill(pid, 'SIGKILL'); } catch { /* already gone */ } }
  if (left.length) await wait(2000);
}
