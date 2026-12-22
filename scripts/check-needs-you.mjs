// Checks the "Needs you" derivation (src/renderer/src/needs-you.ts): what puts a
// session in the list and what takes it out again.
// Run: npm run check:needs-you  (Node 22.18+, which strips TS types)

import assert from 'assert/strict';
import {
  NO_ATTENTION, applySessions, laneFor, markViewed, needsYouList, pruneAttention,
} from '../src/renderer/src/needs-you.ts';

const meta = (id, extra = {}) => ({ id, name: id, mode: 'acp', status: 'running', cwd: '/w', ...extra });

// A tiny driver: feed session lists through applySessions the way App does,
// remembering each session's previous claudeStatus.
function world() {
  let a = NO_ATTENTION;
  let sessions = [];
  const prev = new Map();
  let t = 1000;
  return {
    get a() { return a; },
    set a(v) { a = v; },
    push(list, viewing = { sid: null, focused: true }) {
      sessions = list;
      a = applySessions(a, prev, sessions, viewing, t++);
      for (const s of sessions) prev.set(s.id, s.claudeStatus);
    },
    view(sid) { a = markViewed(a, sid, sessions); },
    needs() { return needsYouList(sessions, a).map((s) => s.id); },
  };
}

// Done, then viewed.
{
  const w = world();
  w.push([meta('a', { claudeStatus: 'working' })]);
  assert.deepEqual(w.needs(), []);
  w.push([meta('a', { claudeStatus: 'idle' })]); // finished while another session was on screen
  assert.deepEqual(w.needs(), ['a']);
  w.push([meta('a', { claudeStatus: 'idle' })]); // re-broadcast keeps the first time
  assert.equal(w.a.done.a, 1001);
  w.view('a');
  assert.deepEqual(w.needs(), []);
}

// A new turn clears done without viewing.
{
  const w = world();
  w.push([meta('a', { claudeStatus: 'working' })]);
  w.push([meta('a', { claudeStatus: 'idle' })]);
  w.push([meta('a', { claudeStatus: 'working' })]);
  assert.deepEqual(w.needs(), []);
}

// Finished while open and the window focused: never flagged.
{
  const w = world();
  const on = { sid: 'a', focused: true };
  w.push([meta('a', { claudeStatus: 'working' })], on);
  w.push([meta('a', { claudeStatus: 'idle' })], on);
  assert.deepEqual(w.needs(), []);
}

// Finished while open but the window unfocused: flagged until the user comes
// back (App calls markViewed on window focus for the session on screen).
{
  const w = world();
  const away = { sid: 'a', focused: false };
  w.push([meta('a', { claudeStatus: 'working' })], away);
  w.push([meta('a', { claudeStatus: 'idle' })], away);
  assert.deepEqual(w.needs(), ['a']);
  w.push([meta('a', { claudeStatus: 'idle' })], away); // still away
  assert.deepEqual(w.needs(), ['a']);
  w.view('a'); // window focused again, 'a' still on screen
  assert.deepEqual(w.needs(), []);
}

// The next session-list push while watching also clears it (marker landed
// before the focus came back).
{
  const w = world();
  w.push([meta('a', { claudeStatus: 'working' })], { sid: 'a', focused: false });
  w.push([meta('a', { claudeStatus: 'idle' })], { sid: 'a', focused: false });
  w.push([meta('a', { claudeStatus: 'idle' })], { sid: 'a', focused: true });
  assert.deepEqual(w.needs(), []);
}

// Exited, then viewed; it comes back if it exits again after running.
{
  const w = world();
  w.push([meta('a', { status: 'exited' })]);
  assert.deepEqual(w.needs(), ['a']);
  w.view('a');
  assert.deepEqual(w.needs(), []);
  w.push([meta('a', { status: 'exited' })]);
  assert.deepEqual(w.needs(), [], 'stays seen while still exited');
  w.push([meta('a', { status: 'running' })]);
  w.push([meta('a', { status: 'exited' })]);
  assert.deepEqual(w.needs(), ['a'], 'a fresh exit needs you again');
}

// Exited while on screen and focused: seen straight away.
{
  const w = world();
  w.push([meta('a', { status: 'running' })], { sid: 'a', focused: true });
  w.push([meta('a', { status: 'exited' })], { sid: 'a', focused: true });
  assert.deepEqual(w.needs(), []);
}

// Waiting, then resolved: viewing alone doesn't clear an open approval, the
// answer does.
{
  const w = world();
  w.push([meta('a', { claudeStatus: 'waiting' })]);
  w.view('a');
  assert.deepEqual(w.needs(), ['a']);
  w.push([meta('a', { claudeStatus: 'working' })]);
  assert.deepEqual(w.needs(), []);
  // Cancelled while waiting (engine settles straight to idle): not "done".
  w.push([meta('a', { claudeStatus: 'waiting' })]);
  w.push([meta('a', { claudeStatus: 'idle' })]);
  assert.deepEqual(w.needs(), []);
}

// Snoozed: out of the list while that prompt is open; dropped once it's
// answered, so a later prompt or a finished turn needs you again.
{
  const w = world();
  w.push([meta('a', { claudeStatus: 'waiting' })]);
  w.a = { ...w.a, snoozed: { a: true } };
  assert.deepEqual(w.needs(), []);
  w.push([meta('a', { claudeStatus: 'working' })]);
  assert.deepEqual(w.a.snoozed, {});
  w.push([meta('a', { claudeStatus: 'idle' })]);
  assert.deepEqual(w.needs(), ['a'], 'done after a snooze still needs you');
  w.push([meta('a', { claudeStatus: 'waiting' })]);
  assert.deepEqual(w.needs(), ['a'], 'a new prompt asks afresh');
}

// Deleted sessions are pruned; live ones kept; unchanged state is reused.
{
  const a = { done: { a: 1, gone: 2 }, seenExited: { gone: true }, snoozed: { gone: true, b: true } };
  const p = pruneAttention(a, new Set(['a', 'b']));
  assert.deepEqual(p, { done: { a: 1 }, seenExited: {}, snoozed: { b: true } });
  assert.equal(pruneAttention(p, new Set(['a', 'b'])), p);
}

// An agent's task: done or exited doesn't need you (its agent reports back),
// though the done marker is kept for a quiet "done" in its row; waiting does.
{
  const task = (extra) => meta('t', { agentId: 'ag', agentTask: 'task-1', ...extra });
  const w = world();
  w.push([task({ claudeStatus: 'working' })]);
  w.push([task({ claudeStatus: 'idle' })]);
  assert.deepEqual(w.needs(), [], 'done task not listed');
  assert.ok(w.a.done.t, 'done marker kept for the row');
  assert.equal(laneFor(task({ claudeStatus: 'idle' }), w.a), 'idle');
  w.push([task({ status: 'exited' })]);
  assert.deepEqual(w.needs(), [], 'exited task not listed');
  w.push([task({ claudeStatus: 'waiting' })]);
  assert.deepEqual(w.needs(), ['t'], 'waiting task needs you');
}

// A stale done marker stored for a task before this rule: not counted.
{
  const a = { ...NO_ATTENTION, done: { t: 5 } };
  const s = [meta('t', { agentId: 'ag', agentTask: 'task-1', claudeStatus: 'idle' })];
  assert.deepEqual(needsYouList(s, a), []);
}

// An agent's front chat keeps the usual rule: done needs you until viewed.
{
  const w = world();
  w.push([meta('f', { agentId: 'ag', claudeStatus: 'working' })]);
  w.push([meta('f', { agentId: 'ag', claudeStatus: 'idle' })]);
  assert.deepEqual(w.needs(), ['f']);
  w.view('f');
  assert.deepEqual(w.needs(), []);
}

// Same definition everywhere: list order is session order, idle/running/
// scheduled sessions aren't in it.
{
  const w = world();
  w.push([
    meta('run', { claudeStatus: 'working' }),
    meta('wait', { claudeStatus: 'waiting' }),
    meta('idle', { claudeStatus: 'idle' }),
    meta('sched', { schedule: { kind: 'loop' } }),
    meta('ex', { status: 'exited' }),
  ]);
  assert.deepEqual(w.needs(), ['wait', 'ex']);
}

console.log('check-needs-you: ok');
