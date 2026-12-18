// Checks the task-update notice an agent's front chat gets (src/acp/task-notice.ts):
// the task's final reply comes first and whole, a long one is cut at the end on
// a line boundary (never in the middle), and recent tool steps follow.
// Run: npm run check:task-notice  (Node 22.18+, which strips TS types)

import assert from 'assert/strict';
import { cutAtEnd, makeTaskNotice, noticesBlock, taskNoticeText, NOTICE_META_KEY, REPLY_MAX, STEPS_MAX } from '../src/acp/task-notice.ts';
import { latestTurn } from '../src/acp/transcript.ts';

const user = (text) => ({ type: 'acp_user', blocks: [{ type: 'text', text }] });
const say = (text) => ({ type: 'acp_update', update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text } } });
const tool = (id, title, status = 'completed') => ({ type: 'acp_update', update: { sessionUpdate: 'tool_call', toolCallId: id, title, status } });
const toolDone = (id, status) => ({ type: 'acp_update', update: { sessionUpdate: 'tool_call_update', toolCallId: id, status } });

// The final reply is the last stretch of text, after the tool calls; steps keep their latest status.
{
  const events = [
    user('old'), say('old reply'),
    user('Sort the team section'),
    say('Let me look.'),
    tool('t1', 'Read src/roster-groups.ts', 'pending'), toolDone('t1', 'completed'),
    say('Also fix the doc comment.'),
    tool('t2', 'Edit src/roster-groups.ts', 'pending'), toolDone('t2', 'failed'),
    say('Done. **Checks:** all passed.\n\nBranch: feat/team-sort-recent'),
  ];
  const turn = latestTurn(events);
  assert.equal(turn.reply, 'Done. **Checks:** all passed.\n\nBranch: feat/team-sort-recent');
  assert.deepEqual(turn.steps, [
    { title: 'Read src/roster-groups.ts', status: 'completed' },
    { title: 'Edit src/roster-groups.ts', status: 'failed' },
  ]);

  const n = makeTaskNotice({ taskId: 'team-rrss', title: 'Team section: sort by recent', status: 'done', turn });
  assert.equal(n.status, 'done');
  assert.equal(n.replyCut, 0);
  const text = taskNoticeText(n);
  assert.equal(text, [
    'Task team-rrss ("Team section: sort by recent") finished its turn.',
    '',
    'Reply:',
    'Done. **Checks:** all passed.',
    '',
    'Branch: feat/team-sort-recent',
    '',
    'Steps:',
    '- Read src/roster-groups.ts',
    '- Edit src/roster-groups.ts (failed)',
  ].join('\n'));
}

// A long reply: cut at the end on a line boundary, never in the middle; marked as cut.
{
  const lines = Array.from({ length: 400 }, (_, i) => `Line ${i} of the final summary.`);
  const long = lines.join('\n');
  const { text, cut } = cutAtEnd(long, REPLY_MAX);
  assert.ok(text.length <= REPLY_MAX);
  assert.ok(long.startsWith(text), 'kept text is a prefix of the reply');
  assert.ok(text.endsWith('summary.'), 'cut on a line boundary');
  assert.equal(cut, long.length - text.length);
  assert.ok(!text.includes('omitted'));

  const n = makeTaskNotice({ taskId: 'x', title: 'X', status: 'done', turn: { reply: long, steps: [], pending: [] } });
  const out = taskNoticeText(n);
  assert.ok(out.includes('Line 0 of the final summary.'));
  assert.match(out, /\[Reply cut here: \d+ more characters\. read_task shows all of it\.\]/);
  assert.ok(!out.includes('Line 399'));
}

// A cut inside a code fence closes the fence.
{
  const body = '```\n' + 'x'.repeat(50) + '\n' + Array.from({ length: 50 }, () => 'code line').join('\n');
  const { text } = cutAtEnd(`Intro\n${body}\n\`\`\`\nAfter`, 120);
  assert.ok(text.endsWith('\n```'));
  assert.equal((text.match(/```/g) || []).length % 2, 0);
}

// No newline near the end: cut at a word boundary.
{
  const { text } = cutAtEnd('word '.repeat(100), 52);
  assert.ok(text.endsWith('word'));
}

// Only the last STEPS_MAX steps, with the total; waiting / error states.
{
  const steps = Array.from({ length: 20 }, (_, i) => ({ title: `Step ${i}`, status: 'completed' }));
  const n = makeTaskNotice({ taskId: 'a', title: 'A', status: 'waiting', turn: { reply: '', steps, pending: ['Waiting for the user to approve: Bash rm -rf build'] } });
  assert.equal(n.steps.length, STEPS_MAX);
  assert.equal(n.steps[0].title, `Step ${20 - STEPS_MAX}`);
  const text = taskNoticeText(n);
  assert.ok(text.startsWith('Task a ("A") is waiting for the user.'));
  assert.ok(text.includes(`Recent steps (last ${STEPS_MAX} of 20):`));
  assert.ok(text.includes('Waiting for the user to approve: Bash rm -rf build'));
  assert.ok(text.includes('Reply: (no text in its latest turn)'));

  const f = makeTaskNotice({ taskId: 'b', title: 'B', status: 'done', turn: { reply: 'Trying.', steps: [], pending: [], error: 'Internal error' } });
  assert.equal(f.status, 'failed');
  assert.ok(taskNoticeText(f).includes('Error: Internal error'));

  const e = makeTaskNotice({ taskId: 'c', title: 'C', status: 'exited', turn: null });
  assert.ok(taskNoticeText(e).startsWith('Task c ("C") stopped (its session ended).'));
}

// The prompt block: one prefixed text for the model, the notices in _meta for the app.
{
  const a = makeTaskNotice({ taskId: 'a', title: 'A', status: 'done', turn: { reply: 'One.', steps: [], pending: [] } });
  const b = makeTaskNotice({ taskId: 'b', title: 'B', status: 'done', turn: { reply: 'Two.', steps: [], pending: [] } });
  const block = noticesBlock([a, b]);
  assert.equal(block.type, 'text');
  assert.ok(block.text.startsWith('[Agent Studio] Task a ("A") finished its turn.'));
  assert.ok(block.text.includes('\n\n---\n\nTask b ("B") finished its turn.'));
  assert.deepEqual(block._meta[NOTICE_META_KEY].notices, [a, b]);
  assert.deepEqual(JSON.parse(JSON.stringify(block)), block, 'survives JSON (history, SSH)');
}

console.log('check-task-notice: ok');
