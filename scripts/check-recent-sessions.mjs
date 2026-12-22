// Checks the strip's Recent picks (src/renderer/src/recent-sessions.ts): last
// viewed first, exclusions honoured, never-viewed sessions only fill gaps, and
// the viewed-times map stays bounded.
// Run: npm run check:recent-sessions  (Node 22.18+, which strips TS types)

import assert from 'assert/strict';
import { LAST_VIEWED_KEEP, pickRecent, stampViewed } from '../src/renderer/src/recent-sessions.ts';

const s = (id, t = 0) => ({ id, name: id, mode: 'acp', status: 'running', cwd: '/w', t });
const activity = (x) => x.t;
const ids = (list) => list.map((x) => x.id);

// Newest viewed first, at most three.
{
  const sessions = [s('a'), s('b'), s('c'), s('d')];
  const viewed = { a: 1, b: 4, c: 3, d: 2 };
  assert.deepEqual(ids(pickRecent(sessions, viewed, new Set(), activity)), ['b', 'c', 'd']);
  assert.deepEqual(ids(pickRecent(sessions, viewed, new Set(), activity, 2)), ['b', 'c']);
}

// The session on screen and the ones on the strip are skipped; the next ones move up.
{
  const sessions = [s('a'), s('b'), s('c'), s('d')];
  const viewed = { a: 1, b: 4, c: 3, d: 2 };
  assert.deepEqual(ids(pickRecent(sessions, viewed, new Set(['b', 'd']), activity)), ['c', 'a']);
}

// Never-viewed sessions fill free slots after the viewed ones, by engine activity.
{
  const sessions = [s('old', 1), s('new', 9), s('seen', 0)];
  assert.deepEqual(ids(pickRecent(sessions, { seen: 5 }, new Set(), activity)), ['seen', 'new', 'old']);
}

// Viewed ids that aren't live sessions (deleted, host offline) are ignored.
{
  assert.deepEqual(ids(pickRecent([s('a')], { gone: 9, a: 1 }, new Set(), activity)), ['a']);
  assert.deepEqual(pickRecent([], { gone: 9 }, new Set(), activity), []);
}

// A bad activity time (NaN) doesn't break the order.
{
  const sessions = [s('x', NaN), s('y', 3)];
  assert.deepEqual(ids(pickRecent(sessions, {}, new Set(), activity)), ['y', 'x']);
}

// stampViewed: sets the time, keeps the newest LAST_VIEWED_KEEP, doesn't mutate.
{
  const before = { a: 1 };
  const after = stampViewed(before, 'b', 2);
  assert.deepEqual(before, { a: 1 });
  assert.deepEqual(after, { a: 1, b: 2 });
  let m = {};
  for (let i = 0; i < LAST_VIEWED_KEEP + 5; i++) m = stampViewed(m, `s${i}`, i + 1);
  assert.equal(Object.keys(m).length, LAST_VIEWED_KEEP);
  assert.ok(!('s0' in m) && !('s4' in m) && 's5' in m, 'the oldest drop off');
  m = stampViewed(m, 's5', 1000);
  assert.equal(m.s5, 1000, 're-stamping an id moves it to the front');
}

console.log('check-recent-sessions: ok');
