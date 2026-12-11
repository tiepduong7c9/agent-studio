// Checks the agent sandbox merge (src/acp/agent-sandbox.ts).
// Run: node scripts/check-agent-sandbox.mjs  (Node 22.18+, which strips TS types)

import assert from 'assert/strict';
import fs from 'fs';
import os from 'os';
import path from 'path';
import { homeSettingsFiles, mergeSandbox, readUserSandbox } from '../src/acp/agent-sandbox.ts';

const generated = () => ({
  enabled: true,
  allowUnsandboxedCommands: false,
  filesystem: { denyRead: ['/Users/u/Desktop'], allowRead: ['/w'], allowWrite: ['/w'], denyWrite: ['/h/.claude/settings.json'] },
  network: { allowedDomains: ['*'], allowMachLookup: ['com.apple.trustd.agent'] },
});

// No user block: generated settings unchanged.
assert.deepEqual(mergeSandbox(generated(), {}), generated());

// The reported case.
{
  const out = mergeSandbox(generated(), { allowUnsandboxedCommands: true, excludedCommands: ['node tools/fetch.js*', 'node tools/fetch.js*', 3] });
  assert.equal(out.allowUnsandboxedCommands, true);
  assert.deepEqual(out.excludedCommands, ['node tools/fetch.js*']);
  assert.equal(out.enabled, true);
  assert.deepEqual(out.filesystem, generated().filesystem);
}

// Non-boolean allowUnsandboxedCommands is ignored; enabled only turns off with an explicit false.
assert.equal(mergeSandbox(generated(), { allowUnsandboxedCommands: 'yes' }).allowUnsandboxedCommands, false);
assert.equal(mergeSandbox(generated(), { enabled: 0 }).enabled, true);
assert.equal(mergeSandbox(generated(), { enabled: false }).enabled, false);

// filesystem/network: union, generated entries kept, non-array keys ignored.
{
  const out = mergeSandbox(generated(), {
    filesystem: { denyRead: [], allowWrite: ['/w', '/x'], denyWrite: ['/y'], disabled: true },
    network: { allowedDomains: ['example.com'], allowLocalBinding: true },
  });
  assert.deepEqual(out.filesystem, { denyRead: ['/Users/u/Desktop'], allowRead: ['/w'], allowWrite: ['/w', '/x'], denyWrite: ['/h/.claude/settings.json', '/y'] });
  assert.deepEqual(out.network, { allowedDomains: ['*', 'example.com'], allowMachLookup: ['com.apple.trustd.agent'] });
}

// Reading files: local wins for single values, lists combine; missing / invalid files are skipped.
{
  const home = fs.mkdtempSync(path.join(os.tmpdir(), 'agent-sandbox-'));
  const files = homeSettingsFiles(home);
  const logs = [];
  const log = (m) => logs.push(m);
  assert.deepEqual(readUserSandbox(files, log), {});
  assert.equal(logs.length, 0);

  fs.mkdirSync(path.join(home, '.claude'));
  fs.writeFileSync(files[0], JSON.stringify({ permissions: {}, sandbox: { allowUnsandboxedCommands: true, excludedCommands: ['a'], filesystem: { allowWrite: ['/p'] } } }));
  fs.writeFileSync(files[1], JSON.stringify({ sandbox: { allowUnsandboxedCommands: false, excludedCommands: ['b', 'a'], filesystem: { allowWrite: ['/q'] } } }));
  assert.deepEqual(readUserSandbox(files, log), { allowUnsandboxedCommands: false, excludedCommands: ['a', 'b'], filesystem: { allowWrite: ['/p', '/q'] } });

  fs.writeFileSync(files[1], '{ not json');
  assert.deepEqual(readUserSandbox(files, log), { allowUnsandboxedCommands: true, excludedCommands: ['a'], filesystem: { allowWrite: ['/p'] } });
  assert.equal(logs.length, 1);
  assert.match(logs[0], /invalid JSON/);

  fs.writeFileSync(files[1], JSON.stringify({ sandbox: 'nope' }));
  readUserSandbox(files, log);
  assert.match(logs[1], /not an object/);
  fs.rmSync(home, { recursive: true, force: true });
}

console.log('agent-sandbox: all checks passed');
