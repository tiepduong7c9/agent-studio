// Checks that an open approval/form can't leave a session stuck at 'waiting'
// (which shows as "Needs you") once it's answered or its turn is over.
// Run: npm run check:prompt-status  (no adapter is spawned)

import assert from 'assert/strict';
import { createRequire } from 'module';

const require = createRequire(import.meta.url);
const AcpSession = require('../src/acp/acp-session.cjs');

function session() {
  const s = new AcpSession({ cwd: '/tmp' });
  s._hasPrompted = true;
  s._sdkStateAuthoritative = true; // the SDK's session_state_changed drives idle
  const statuses = [];
  s.listeners.add((e) => { if (e.type === 'acp_status') statuses.push(e.claudeStatus); });
  return { s, statuses };
}
const ask = (s) => { let answer; s._onPermission({ toolCall: {} }).then((r) => { answer = r; }); return () => answer; };
const openId = (s) => [...s._pending.keys()].at(-1);
const tick = () => new Promise((r) => setImmediate(r));

// Two parallel approvals: answering one keeps 'waiting', the second goes on.
{
  const { s } = session();
  s._promptInFlight = true;
  s._setStatus('working');
  ask(s); const first = openId(s);
  ask(s); const second = openId(s);
  assert.equal(s.claudeStatus, 'waiting');
  s.resolvePermission(first, 'allow');
  assert.equal(s.claudeStatus, 'waiting', 'one approval still open');
  s.resolvePermission(second, 'allow');
  assert.equal(s.claudeStatus, 'working');
}

// Stopping the turn while an approval is open: it's answered as cancelled and
// the status leaves 'waiting'.
{
  const { s } = session();
  s._promptInFlight = true;
  s._setStatus('working');
  const answer = ask(s);
  const id = openId(s);
  s.cancel();
  await tick();
  assert.deepEqual(answer(), { outcome: { outcome: 'cancelled' } });
  assert.equal(s._pending.size, 0);
  assert.equal(s.history.find((h) => h.requestId === id).resolved, '__cancelled__');
  assert.equal(s.claudeStatus, 'working', 'the cancelled turn winds down from working');
}

// The SDK went idle while the approval was open (ignored then); the turn is
// over, so closing the stale prompt lands on idle instead of sticking.
{
  const { s, statuses } = session();
  s._promptInFlight = true;
  s._setStatus('working');
  ask(s);
  s._onSdkState('idle');
  assert.equal(s.claudeStatus, 'waiting', "an open prompt outranks a stray idle");
  s._promptInFlight = false; // prompt() came back cancelled
  s._cancelOpenPrompts();
  s._settleAfterStalePrompts();
  assert.equal(s.claudeStatus, 'idle');
  assert.deepEqual(statuses, ['working', 'waiting', 'idle']);
}

// A form (AskUserQuestion) is closed the same way.
{
  const { s } = session();
  s._promptInFlight = true;
  let res;
  s._onElicitation({ mode: 'form' }).then((r) => { res = r; });
  s.cancel();
  await tick();
  assert.deepEqual(res, { action: 'cancel' });
  assert.notEqual(s.claudeStatus, 'waiting');
}

// A new conversation drops prompts that belonged to the old one.
{
  const { s } = session();
  const answer = ask(s);
  s._resetThread();
  await tick();
  assert.deepEqual(answer(), { outcome: { outcome: 'cancelled' } });
  assert.equal(s._pending.size, 0);
}

console.log('check-prompt-status: ok');
