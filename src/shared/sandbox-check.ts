// Can Claude Code's Bash sandbox run on a host? On Linux it needs bubblewrap
// (`bwrap`) and `socat`, and bwrap must be allowed to create user namespaces —
// Ubuntu 23.10+/24.04 blocks that by default through AppArmor
// (kernel.apparmor_restrict_unprivileged_userns=1), and bwrap then fails with
// "setting up uid map: Permission denied". When the sandbox can't start, every
// command in an agent session asks for approval. Agent Studio can't fix this
// itself (it needs sudo), so it checks on connect and shows what to run.
//
// This file is shared: main runs SANDBOX_PROBE and parses it with
// parseSandboxProbe(); the renderer builds the fix steps with sandboxFixSteps().
// Kept free of imports and non-erasable TS so `node` can load it directly
// (scripts/check-sandbox-probe.mjs).

/** What the probe found. `checked: false` means the probe didn't run or its
 *  output made no sense (timeout, no shell) — never warn on that. */
export interface SandboxCheck {
  /** Host key: 'local' or 'ssh:user@host'. */
  hostKey: string
  checked: boolean
  /** `uname -s`, e.g. 'Linux', 'Darwin'. */
  os: string
  /** Only Linux needs these checks; on other systems ok is always true. */
  linux: boolean
  hasBwrap: boolean
  hasSocat: boolean
  /** bwrap's smoke test (`bwrap --ro-bind / / --dev /dev true`) passed. */
  bwrapWorks: boolean
  /** Its stderr when it failed (one line, trimmed). */
  bwrapError: string
  /** kernel.apparmor_restrict_unprivileged_userns: 1, 0, or null if absent. */
  apparmorRestrictUserns: number | null
  /** kernel.unprivileged_userns_clone (older Debian): 0/1, or null if absent. */
  usernsClone: number | null
  /** The host's package manager, for the install command. */
  packageManager: 'apt' | 'dnf' | 'yum' | 'zypper' | 'pacman' | 'apk' | null
  /** What's wrong, in fix order. Empty when the sandbox can run. */
  problems: SandboxProblem[]
  ok: boolean
}

export type SandboxProblem =
  /** bwrap and/or socat are not installed. */
  | 'missing-tools'
  /** AppArmor blocks bwrap's user namespace. */
  | 'apparmor-userns'
  /** kernel.unprivileged_userns_clone=0. */
  | 'userns-clone'
  /** bwrap is there but fails for some other reason (see bwrapError). */
  | 'bwrap-failed'

const MARK = 'ASB_'

/** One `sh -lc` script. Every line it prints starts with ASB_ so a login
 *  shell's banner/MOTD output can't be mistaken for a result. Each command is
 *  bounded by `timeout` where the host has it. */
export const SANDBOX_PROBE = [
  `echo "${MARK}os=$(uname -s 2>/dev/null)"`,
  `[ "$(uname -s 2>/dev/null)" = Linux ] || exit 0`,
  `if command -v bwrap >/dev/null 2>&1; then echo "${MARK}bwrap=1"; else echo "${MARK}bwrap=0"; fi`,
  `if command -v socat >/dev/null 2>&1; then echo "${MARK}socat=1"; else echo "${MARK}socat=0"; fi`,
  `if command -v bwrap >/dev/null 2>&1; then`,
  `  if command -v timeout >/dev/null 2>&1; then t="timeout 5"; else t=""; fi`,
  `  err=$($t bwrap --ro-bind / / --dev /dev true 2>&1 >/dev/null); rc=$?`,
  `  echo "${MARK}bwrap_rc=$rc"`,
  `  printf '${MARK}bwrap_err=%s\\n' "$(printf '%s' "$err" | tr '\\n' ' ' | cut -c1-400)"`,
  `fi`,
  `echo "${MARK}apparmor_userns=$(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns 2>/dev/null)"`,
  `echo "${MARK}userns_clone=$(cat /proc/sys/kernel/unprivileged_userns_clone 2>/dev/null)"`,
  `for p in apt-get dnf yum zypper pacman apk; do command -v $p >/dev/null 2>&1 && { echo "${MARK}pm=$p"; break; }; done`,
  `exit 0`
].join('\n')

const PACKAGE_MANAGERS: Record<string, SandboxCheck['packageManager']> = {
  'apt-get': 'apt', dnf: 'dnf', yum: 'yum', zypper: 'zypper', pacman: 'pacman', apk: 'apk'
}

/** A result for a host whose probe couldn't run or be read. */
export function uncheckedSandbox(hostKey: string): SandboxCheck {
  return {
    hostKey, checked: false, os: '', linux: false, hasBwrap: false, hasSocat: false, bwrapWorks: false,
    bwrapError: '', apparmorRestrictUserns: null, usernsClone: null, packageManager: null, problems: [], ok: true
  }
}

const num = (v: string | undefined): number | null => {
  if (v === undefined || v.trim() === '') return null
  const n = Number(v.trim())
  return Number.isFinite(n) ? n : null
}

/** Read SANDBOX_PROBE's stdout into a SandboxCheck. */
export function parseSandboxProbe(hostKey: string, stdout: string): SandboxCheck {
  const kv = new Map<string, string>()
  for (const raw of stdout.split('\n')) {
    const line = raw.replace(/\r$/, '')
    if (!line.startsWith(MARK)) continue
    const eq = line.indexOf('=')
    if (eq < 0) continue
    kv.set(line.slice(MARK.length, eq), line.slice(eq + 1))
  }
  const os = (kv.get('os') ?? '').trim()
  if (!os) return uncheckedSandbox(hostKey)
  const base = uncheckedSandbox(hostKey)
  if (os !== 'Linux') return { ...base, checked: true, os }

  const hasBwrap = kv.get('bwrap') === '1'
  const hasSocat = kv.get('socat') === '1'
  const bwrapWorks = hasBwrap && num(kv.get('bwrap_rc')) === 0
  const bwrapError = hasBwrap && !bwrapWorks ? (kv.get('bwrap_err') ?? '').trim() : ''
  const apparmorRestrictUserns = num(kv.get('apparmor_userns'))
  const usernsClone = num(kv.get('userns_clone'))
  const packageManager = PACKAGE_MANAGERS[(kv.get('pm') ?? '').trim()] ?? null

  const problems: SandboxProblem[] = []
  if (!hasBwrap || !hasSocat) problems.push('missing-tools')
  if (!bwrapWorks) {
    // A uid-map / permission error is the userns restriction; so is the
    // sysctl being on while bwrap isn't installed yet (it'll fail once it is).
    const usernsError = /uid map|permission denied|operation not permitted|no permissions|namespace/i.test(bwrapError)
    if (apparmorRestrictUserns === 1 && (usernsError || !hasBwrap)) problems.push('apparmor-userns')
    else if (usernsClone === 0 && (usernsError || !hasBwrap)) problems.push('userns-clone')
    else if (usernsError && apparmorRestrictUserns !== 0) problems.push('apparmor-userns')
    else if (hasBwrap) problems.push('bwrap-failed')
  }
  return {
    hostKey, checked: true, os, linux: true, hasBwrap, hasSocat, bwrapWorks, bwrapError,
    apparmorRestrictUserns, usernsClone, packageManager, problems, ok: problems.length === 0
  }
}

/** One step of the "How to fix" dialog: what it does, and the commands. */
export interface SandboxFixStep {
  title: string
  note?: string
  commands: string
}

export const APPARMOR_BWRAP_PROFILE = `sudo tee /etc/apparmor.d/bwrap >/dev/null <<'EOF'
abi <abi/4.0>,
include <tunables/global>

profile bwrap /usr/bin/bwrap flags=(unconfined) {
  userns,
  include if exists <local/bwrap>
}
EOF
sudo apparmor_parser -r /etc/apparmor.d/bwrap`

function installCommand(pm: SandboxCheck['packageManager']): { commands: string; note?: string } {
  switch (pm) {
    case 'dnf': return { commands: 'sudo dnf install bubblewrap socat' }
    case 'yum': return { commands: 'sudo yum install bubblewrap socat' }
    case 'zypper': return { commands: 'sudo zypper install bubblewrap socat' }
    case 'pacman': return { commands: 'sudo pacman -S bubblewrap socat' }
    case 'apk': return { commands: 'sudo apk add bubblewrap socat' }
    default:
      return {
        commands: 'sudo apt install bubblewrap socat',
        note: 'On Fedora/RHEL: sudo dnf install bubblewrap socat'
      }
  }
}

/** The commands to run on the host, in order, ending with the check. */
export function sandboxFixSteps(c: SandboxCheck): SandboxFixStep[] {
  const steps: SandboxFixStep[] = []
  if (c.problems.includes('missing-tools')) {
    const missing = [!c.hasBwrap && 'bubblewrap', !c.hasSocat && 'socat'].filter(Boolean).join(' and ')
    steps.push({ title: `Install ${missing}`, ...installCommand(c.packageManager) })
  }
  if (c.problems.includes('apparmor-userns')) {
    steps.push({
      title: 'Let bwrap create user namespaces (AppArmor)',
      note: 'This system restricts unprivileged user namespaces (kernel.apparmor_restrict_unprivileged_userns = 1). This profile allows it for bwrap only.',
      commands: APPARMOR_BWRAP_PROFILE
    })
  }
  if (c.problems.includes('userns-clone')) {
    steps.push({
      title: 'Allow unprivileged user namespaces',
      note: 'kernel.unprivileged_userns_clone is 0 on this system.',
      commands: [
        'sudo sysctl -w kernel.unprivileged_userns_clone=1',
        "echo 'kernel.unprivileged_userns_clone=1' | sudo tee /etc/sysctl.d/90-bwrap-userns.conf"
      ].join('\n')
    })
  }
  if (c.problems.includes('bwrap-failed')) {
    steps.push({
      title: 'bwrap fails on this host',
      note: c.bwrapError ? `It said: ${c.bwrapError}` : 'It exited with an error and printed nothing.',
      commands: 'bwrap --ro-bind / / --dev /dev true'
    })
  }
  steps.push({
    title: 'Check it works, then reconnect',
    commands: 'bwrap --ro-bind / / --dev /dev true && echo "bwrap OK"'
  })
  return steps
}

/** One line for banners and inline notes. */
export function sandboxProblemSummary(c: SandboxCheck): string {
  const parts: string[] = []
  if (c.problems.includes('missing-tools')) {
    const missing = [!c.hasBwrap && 'bwrap', !c.hasSocat && 'socat'].filter(Boolean).join(' and ')
    parts.push(`${missing} not installed`)
  }
  if (c.problems.includes('apparmor-userns')) parts.push('AppArmor blocks bwrap')
  if (c.problems.includes('userns-clone')) parts.push('user namespaces are off')
  if (c.problems.includes('bwrap-failed')) parts.push('bwrap fails')
  return parts.join('; ')
}
