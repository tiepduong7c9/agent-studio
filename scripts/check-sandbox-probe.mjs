// Checks the host sandbox probe's parsing and fix steps (src/shared/sandbox-check.ts).
// Run: npm run check:sandbox-probe  (Node 22.18+, which strips TS types)

import assert from 'assert/strict';
import { spawnSync } from 'child_process';
import {
  APPARMOR_BWRAP_PROFILE,
  parseSandboxProbe,
  SANDBOX_PROBE,
  sandboxFixSteps,
  sandboxProblemSummary,
} from '../src/shared/sandbox-check.ts';

const H = 'ssh:me@agent-vm1';
const out = (...lines) => lines.join('\n') + '\n';
const VERIFY = 'bwrap --ro-bind / / --dev /dev true && echo "bwrap OK"';

// Everything OK (Ubuntu with the AppArmor profile already installed), with a login-shell banner first.
{
  const c = parseSandboxProbe(H, out(
    'Welcome to Ubuntu 24.04 LTS', 'os=Linux (not ours)',
    'ASB_os=Linux', 'ASB_bwrap=1', 'ASB_socat=1', 'ASB_bwrap_rc=0', 'ASB_bwrap_err=',
    'ASB_apparmor_userns=1', 'ASB_userns_clone=', 'ASB_pm=apt-get',
  ));
  assert.equal(c.checked, true);
  assert.equal(c.linux, true);
  assert.equal(c.bwrapWorks, true);
  assert.equal(c.apparmorRestrictUserns, 1);
  assert.equal(c.usernsClone, null);
  assert.equal(c.packageManager, 'apt');
  assert.deepEqual(c.problems, []);
  assert.equal(c.ok, true);
}

// bwrap missing (socat present), sysctl absent: install step, then verify.
{
  const c = parseSandboxProbe(H, out(
    'ASB_os=Linux', 'ASB_bwrap=0', 'ASB_socat=1', 'ASB_apparmor_userns=', 'ASB_userns_clone=', 'ASB_pm=apt-get',
  ));
  assert.equal(c.ok, false);
  assert.deepEqual(c.problems, ['missing-tools']);
  assert.equal(sandboxProblemSummary(c), 'bwrap not installed');
  const steps = sandboxFixSteps(c);
  assert.equal(steps.length, 2);
  assert.equal(steps[0].title, 'Install bubblewrap');
  assert.equal(steps[0].commands, 'sudo apt install bubblewrap socat');
  assert.match(steps[0].note, /dnf install bubblewrap socat/);
  assert.equal(steps[1].commands, VERIFY);
}

// Both missing on Ubuntu 24.04 (sysctl 1): install, then the AppArmor profile too.
{
  const c = parseSandboxProbe(H, out(
    'ASB_os=Linux', 'ASB_bwrap=0', 'ASB_socat=0', 'ASB_apparmor_userns=1', 'ASB_pm=apt-get',
  ));
  assert.deepEqual(c.problems, ['missing-tools', 'apparmor-userns']);
  assert.equal(sandboxProblemSummary(c), 'bwrap and socat not installed; AppArmor blocks bwrap');
  assert.deepEqual(sandboxFixSteps(c).map((s) => s.commands), ['sudo apt install bubblewrap socat', APPARMOR_BWRAP_PROFILE, VERIFY]);
}

// The agent-vm1 case: bwrap fails with the uid map error, sysctl at 1.
{
  const c = parseSandboxProbe(H, out(
    'ASB_os=Linux', 'ASB_bwrap=1', 'ASB_socat=1', 'ASB_bwrap_rc=1',
    'ASB_bwrap_err=bwrap: setting up uid map: Permission denied ',
    'ASB_apparmor_userns=1', 'ASB_userns_clone=', 'ASB_pm=apt-get',
  ));
  assert.equal(c.ok, false);
  assert.equal(c.bwrapWorks, false);
  assert.equal(c.bwrapError, 'bwrap: setting up uid map: Permission denied');
  assert.deepEqual(c.problems, ['apparmor-userns']);
  const steps = sandboxFixSteps(c);
  assert.deepEqual(steps.map((s) => s.commands), [APPARMOR_BWRAP_PROFILE, VERIFY]);
  assert.match(steps[0].commands, /profile bwrap \/usr\/bin\/bwrap flags=\(unconfined\) \{\n  userns,/);
  assert.match(steps[0].commands, /sudo apparmor_parser -r \/etc\/apparmor\.d\/bwrap$/);
}

// Non-Linux: checked, fine, nothing else probed.
{
  const c = parseSandboxProbe(H, out('ASB_os=Darwin'));
  assert.equal(c.checked, true);
  assert.equal(c.linux, false);
  assert.equal(c.os, 'Darwin');
  assert.equal(c.ok, true);
  assert.deepEqual(c.problems, []);
}

// Older Debian: userns_clone=0, Fedora package manager.
{
  const c = parseSandboxProbe(H, out(
    'ASB_os=Linux', 'ASB_bwrap=1', 'ASB_socat=0', 'ASB_bwrap_rc=1',
    'ASB_bwrap_err=bwrap: No permissions to creating new namespace', 'ASB_userns_clone=0', 'ASB_pm=dnf',
  ));
  assert.deepEqual(c.problems, ['missing-tools', 'userns-clone']);
  assert.equal(sandboxFixSteps(c)[0].commands, 'sudo dnf install bubblewrap socat');
  assert.equal(sandboxFixSteps(c)[0].note, undefined);
}

// Some other bwrap failure: shown as-is.
{
  const c = parseSandboxProbe(H, out(
    'ASB_os=Linux', 'ASB_bwrap=1', 'ASB_socat=1', 'ASB_bwrap_rc=1', 'ASB_bwrap_err=bwrap: execvp true: No such file', 'ASB_apparmor_userns=0',
  ));
  assert.deepEqual(c.problems, ['bwrap-failed']);
  assert.match(sandboxFixSteps(c)[0].note, /execvp true/);
}

// No marker output (probe timed out / shell broke): unchecked, never a warning.
{
  const c = parseSandboxProbe(H, 'some banner\n');
  assert.equal(c.checked, false);
  assert.equal(c.ok, true);
}

// The probe is valid sh and runs here (on a non-Linux machine it stops after uname).
{
  assert.equal(spawnSync('sh', ['-n', '-c', SANDBOX_PROBE]).status, 0, 'probe parses as sh');
  const r = spawnSync('sh', ['-c', SANDBOX_PROBE], { encoding: 'utf8', timeout: 15000 });
  assert.equal(r.status, 0);
  const c = parseSandboxProbe('local', r.stdout);
  assert.equal(c.checked, true);
  assert.equal(c.os, spawnSync('uname', ['-s'], { encoding: 'utf8' }).stdout.trim());
  if (c.os === 'Linux') console.log('local Linux check:', JSON.stringify(c));
}

console.log('sandbox probe checks passed');
