import { createHash } from 'crypto';
import * as os from 'os';
import * as path from 'path';

// Per-user engine state. Mirrors ccremote's ~/.ccremote but rebranded; this is
// where the daemon keeps its socket, pid, and persisted sessions.
export const STATE_DIR = path.join(os.homedir(), '.agent-studio');

// Display version. Bumping it is optional: the engine's identity also carries a
// build id, so any code change already counts as a new engine.
export const VERSION = '0.5.13';

// Content hash of the engine's sources + lockfile, injected by esbuild.mjs
// (`define`). 'dev' only when the TS is run unbundled (e.g. scripts/check-*).
declare const __ENGINE_BUILD_ID__: string;
export const BUILD_ID: string = typeof __ENGINE_BUILD_ID__ === 'string' ? __ENGINE_BUILD_ID__ : 'dev';

// The engine's full identity. Keys the daemon socket (so a changed engine gets
// its own, fresh daemon), the remote install dir (~/.agent-studio-server/<id>/)
// and the provisioning check (`cli.js version` prints it).
export const ENGINE_ID = `${VERSION}+${BUILD_ID}`;

// Platform-correct control channel: a Unix domain socket on posix, a named pipe
// on Windows. This mirrors VS Code's createStaticIPCHandle (prefer
// XDG_RUNTIME_DIR, fall back to the state dir) but under our own "agent-studio-"
// prefix,
// and — crucially — keys the socket on a hash of the full ENGINE_ID. VS Code
// truncates the version to 4 chars, so semver patches (0.1.0 vs 0.1.1) collide
// on one socket, which let a stale daemon of the OLD code be reused after an
// upgrade. Hashing the full id (version + build id) gives every distinct build
// its own socket, and thus a freshly-spawned daemon running the matching code;
// ensure-daemon retires the previous one.
function daemonSocketPath(): string {
  const scope = createHash('sha256').update(STATE_DIR).digest('hex').slice(0, 8);
  const ver = createHash('sha256').update(ENGINE_ID).digest('hex').slice(0, 8);
  if (process.platform === 'win32') return `\\\\.\\pipe\\agent-studio-${scope}-${ver}-daemon-sock`;
  const name = `agent-studio-${scope}-${ver}-daemon.sock`;
  const xdg = process.env['XDG_RUNTIME_DIR'];
  if (process.platform !== 'darwin' && xdg && !process.env['VSCODE_PORTABLE']) {
    return path.join(xdg, name);
  }
  return path.join(STATE_DIR, name);
}
export const SOCKET_PATH = daemonSocketPath();

export const PID_FILE = path.join(STATE_DIR, 'daemon.pid');
export const LOG_DIR = path.join(STATE_DIR, 'logs');
export const DAEMON_LOG = path.join(LOG_DIR, 'engine.log');
export const SESSIONS_FILE = path.join(STATE_DIR, 'sessions.json');
