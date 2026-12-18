// Checks how the chat recognises prompts the app sent (src/renderer/src/acp/app-messages.ts):
// task-update notices from their _meta, from their text (built by the engine's
// task-notice.ts, or in the old "Latest:" format), other "[Agent Studio]"
// messages as system messages, and the user's own prompts as neither.
// Run: npm run check:app-messages  (Node 22.18+, which strips TS types)

import assert from 'assert/strict';
import { parseAppMessage } from '../src/renderer/src/acp/app-messages.ts';
import { makeTaskNotice, noticesBlock } from '../engine/src/acp/task-notice.ts';

const turn = (reply, extra = {}) => ({ reply, steps: [], pending: [], ...extra });
const steps = (n) => Array.from({ length: n }, (_, i) => ({ title: `Read src/file-${i}.ts`, status: i === n - 1 ? 'failed' : 'completed' }));

// The user's own prompts are left alone.
assert.equal(parseAppMessage('Please sort the team section'), null);
assert.equal(parseAppMessage('Task x ("y") finished its turn.'), null, 'needs the prefix');

// Other app messages read as system messages.
{
  const m = parseAppMessage('[Agent Studio] This conversation is getting long, so it will be restarted after this turn.');
  assert.deepEqual(m, { kind: 'system', text: 'This conversation is getting long, so it will be restarted after this turn.' });
}

// From _meta and from text alike, the card gets the same update.
{
  const reply = 'Done. **Checks:** all passed.\n\n- one\n- two\n\nBranch: `feat/team-sort-recent`';
  const a = makeTaskNotice({ taskId: 'team-rrss', title: 'Team section: sort by recent', status: 'done', turn: turn(reply, { steps: steps(12) }) });
  const b = makeTaskNotice({
    taskId: 'other-1x2y', title: 'Other (with "quotes")', status: 'waiting',
    turn: turn('', { pending: ['Waiting for the user to approve: Bash npm publish'] }),
  });
  const c = makeTaskNotice({ taskId: 'bad-9', title: 'Bad', status: 'done', turn: turn('x'.repeat(5000), { error: 'Internal error', interrupted: true }) });
  const block = noticesBlock([a, b, c]);

  const viaMeta = parseAppMessage(block.text, block._meta);
  const viaText = parseAppMessage(block.text);
  assert.equal(viaMeta.kind, 'tasks');
  assert.deepEqual(viaText, viaMeta, 'text parse matches _meta');

  const [ua, ub, uc] = viaMeta.updates;
  assert.equal(ua.taskId, 'team-rrss');
  assert.equal(ua.title, 'Team section: sort by recent');
  assert.equal(ua.status, 'done');
  assert.equal(ua.reply, reply);
  assert.equal(ua.replyCut, 0);
  assert.equal(ua.stepCount, 12);
  assert.equal(ua.steps.length, 8);
  assert.deepEqual(ua.steps.at(-1), { title: 'Read src/file-11.ts', status: 'failed' });

  assert.equal(ub.status, 'waiting');
  assert.equal(ub.title, 'Other (with "quotes")');
  assert.equal(ub.reply, '');
  assert.deepEqual(ub.waitingOn, ['Waiting for the user to approve: Bash npm publish']);

  assert.equal(uc.status, 'failed');
  assert.equal(uc.error, 'Internal error');
  assert.equal(uc.interrupted, true);
  assert.ok(uc.replyCut > 0);
  assert.ok(uc.reply.length <= 4000);
}

// The old engine's text, middle-cut reply and all.
{
  const old = [
    '[Agent Studio] Task team-section-sort-by-rec-rrss ("Team section: sort by recent") finished its turn. Latest:',
    '  • Read src/renderer/src/roster-groups.ts (completed)',
    '  • grep -n "sort" src (completed)',
    'Assistant: Also fix the `activity` doc comment, then update the check script.',
    '  • Edit src/renderer/src/roster-groups.ts (completed)',
    '… [5277 characters omitted] …',
    'hind a stand-in header counts toward its group\'s rank.',
    '',
    '**Checks:** all passed.',
    '',
    'Task other-ab12 ("Other") is waiting for the user. Latest:',
    'Assistant: May I run it?',
    'Waiting for the user to approve: Bash rm -rf build',
  ].join('\n');
  const m = parseAppMessage(old);
  assert.equal(m.kind, 'tasks');
  const [u, w] = m.updates;
  assert.equal(u.taskId, 'team-section-sort-by-rec-rrss');
  assert.equal(u.status, 'done');
  assert.equal(u.stepCount, 3);
  assert.equal(u.steps[1].title, 'grep -n "sort" src');
  assert.equal(u.reply, 'hind a stand-in header counts toward its group\'s rank.\n\n**Checks:** all passed.');
  assert.equal(u.clippedStart, true);
  assert.equal(w.status, 'waiting');
  assert.equal(w.reply, 'May I run it?');
  assert.deepEqual(w.waitingOn, ['Waiting for the user to approve: Bash rm -rf build']);
}

// Broken _meta falls back to the text.
{
  const m = parseAppMessage('[Agent Studio] Hello', { agentStudio: { notices: [{ kind: 'task' }] } });
  assert.deepEqual(m, { kind: 'system', text: 'Hello' });
}

console.log('check-app-messages: ok');
