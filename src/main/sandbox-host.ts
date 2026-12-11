import { execFile } from 'child_process'
import {
  parseSandboxProbe,
  SANDBOX_PROBE,
  uncheckedSandbox,
  type SandboxCheck
} from '../shared/sandbox-check'
import { LOCAL_HOST_KEY, sshTargetFor } from './engine'
import { sshExec } from './ssh-exec'

// Runs the sandbox prerequisite probe (shared/sandbox-check.ts) on a host — over
// the host's engine SSH connection, or locally when this machine is Linux — and
// caches the result per host until it disconnects or the user asks to check
// again. Best effort: any failure (timeout, exec error) yields an unchecked
// result, which the UI never warns about, and nothing here can fail a connect.

/** The whole probe gets this long; bwrap's own run is capped at 5 s inside it. */
const PROBE_TIMEOUT_MS = 10_000

const cache = new Map<string, Promise<SandboxCheck>>()

function runLocal(): Promise<string> {
  return new Promise((resolve, reject) => {
    execFile('sh', ['-c', SANDBOX_PROBE], { timeout: PROBE_TIMEOUT_MS, maxBuffer: 256 * 1024 }, (err, stdout) =>
      err && !stdout ? reject(err) : resolve(String(stdout))
    )
  })
}

async function probe(hostKey: string): Promise<SandboxCheck> {
  try {
    if (hostKey === LOCAL_HOST_KEY) {
      // Only Linux has these prerequisites; skip the spawn elsewhere.
      if (process.platform !== 'linux') return { ...uncheckedSandbox(hostKey), checked: true, os: process.platform }
      return parseSandboxProbe(hostKey, await runLocal())
    }
    const target = sshTargetFor(hostKey.slice('ssh:'.length))
    if (!target) return uncheckedSandbox(hostKey)
    const res = await sshExec(target.client, SANDBOX_PROBE, 256 * 1024, PROBE_TIMEOUT_MS)
    return parseSandboxProbe(hostKey, res.stdout)
  } catch {
    return uncheckedSandbox(hostKey)
  }
}

/** The host's sandbox check, run once per connection; `force` runs it again. */
export function checkHostSandbox(hostKey: string, force = false): Promise<SandboxCheck> {
  let p = cache.get(hostKey)
  if (!p || force) {
    p = probe(hostKey)
    cache.set(hostKey, p)
    // An unchecked result (e.g. the host wasn't ready) shouldn't stick.
    void p.then((r) => { if (!r.checked && cache.get(hostKey) === p) cache.delete(hostKey) })
  }
  return p
}

/** Forget a host's result (it disconnected), so the next connect re-checks. */
export function forgetHostSandbox(hostKey: string): void {
  cache.delete(hostKey)
}

/** Every cached result that has finished, for a renderer that (re)loads. */
export async function knownSandboxChecks(): Promise<SandboxCheck[]> {
  return (await Promise.all(cache.values())).filter((r) => r.checked)
}
