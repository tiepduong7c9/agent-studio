// Checks the roster's Team grouping (src/renderer/src/roster-groups.ts): an
// agent's task sessions are always listed under a header for that agent.
// Run: npm run check:roster-groups  (Node 22.18+, which strips TS types)

import assert from 'assert/strict';
import { buildTeamGroups, teamCount } from '../src/renderer/src/roster-groups.ts';

const s = (id, extra = {}) => ({ id, name: id, mode: 'acp', status: 'running', cwd: '/w', ...extra });
const task = (id, extra = {}) => s(id, { agentTask: id, ...extra });

const characters = [
  { id: 'studio', agent: { id: 'a-studio' } },
  { id: 'care', agent: { id: 'a-care' } },
  { id: 'plain' },
];

function build(sessions, assignments, active = {}) {
  return buildTeamGroups({
    sessions,
    active: new Map(Object.entries(active)),
    characters,
    assignments,
    activity: (x) => x.t ?? 0,
  });
}
// A compact picture: [character, head, ...task ids].
const shape = (groups) =>
  groups.map((g) => [
    g.characterId,
    g.head.kind === 'sessions' ? g.head.sessions.map((x) => x.id).join('+')
      : g.head.kind === 'elsewhere' ? `^${g.head.session.id}@${g.head.lane}`
      : g.head.kind,
    ...g.tasks.map((x) => x.id),
  ]);

// Parent in the same section: front chat heads its tasks, newest task first.
{
  const g = build(
    [s('front'), task('t1', { t: 1 }), task('t2', { t: 2 })],
    { front: 'studio', t1: 'studio', t2: 'studio' },
  );
  assert.deepEqual(shape(g), [['studio', 'front', 't2', 't1'], ['care', 'agent']]);
  assert.equal(teamCount(g), 4);
}

// Parent in another section: a stand-in header pointing at it.
{
  const g = build(
    [s('front'), task('t1')],
    { front: 'care', t1: 'care' },
    { front: 'needs' },
  );
  assert.deepEqual(shape(g), [['studio', 'agent'], ['care', '^front@needs', 't1']]);
  assert.equal(teamCount(g), 2, 'the stand-in header is not counted');
}

// Parent active and no tasks left in Team: no group at all.
{
  const g = build([s('front'), task('t1')], { front: 'care', t1: 'care' }, { front: 'needs', t1: 'scheduled' });
  assert.deepEqual(shape(g), [['studio', 'agent']]);
}

// Several active front chats: the header points at the most urgent.
{
  const g = build(
    [s('f1', { t: 5 }), s('f2', { t: 1 }), task('t1')],
    { f1: 'care', f2: 'care', t1: 'care' },
    { f1: 'scheduled', f2: 'needs' },
  );
  assert.deepEqual(shape(g)[0], ['care', '^f2@needs', 't1']);
}

// Parent missing (agent not running here): the agent row heads its tasks.
{
  const g = build([task('t1'), task('t2')], { t1: 'care', t2: 'care' });
  assert.deepEqual(shape(g), [['studio', 'agent'], ['care', 'agent', 't1', 't2']]);
}

// A plain character holding only task sessions: a label heads them.
{
  const g = build([task('t1')], { t1: 'plain' });
  assert.deepEqual(shape(g).at(-1), ['plain', 'label', 't1']);
}

// Several agents interleaved in session order: grouped per character, most
// recently active group first (ties in character-list order), each task under
// its own agent; sessions without a character are left for Recent.
{
  const sessions = [
    task('care-t1', { t: 3 }),
    s('studio-front'),
    task('studio-t1', { t: 2 }),
    task('care-t2', { t: 4 }),
    s('stray'),
    s('plain-1', { t: 1 }),
    s('plain-2', { t: 2 }),
    task('studio-t2', { t: 1 }),
  ];
  const assignments = {
    'care-t1': 'care', 'care-t2': 'care', 'studio-front': 'studio', 'studio-t1': 'studio',
    'studio-t2': 'studio', 'plain-1': 'plain', 'plain-2': 'plain',
  };
  const g = build(sessions, assignments, { 'studio-front': 'scheduled', 'studio-t2': 'needs' });
  assert.deepEqual(shape(g), [
    ['care', 'agent', 'care-t2', 'care-t1'],
    ['studio', '^studio-front@scheduled', 'studio-t1'],
    ['plain', 'plain-2+plain-1'],
  ]);
  const listed = g.flatMap((x) => [...(x.head.kind === 'sessions' ? x.head.sessions : []), ...x.tasks]).map((x) => x.id);
  assert.ok(!listed.includes('stray') && !listed.includes('studio-front') && !listed.includes('studio-t2'));
}

// Groups by recency: the newest of front chat and tasks decides; agents with
// no activity ("Not running") go last, in character-list order.
{
  const chars = [
    { id: 'a', agent: { id: 'a' } },
    { id: 'b', agent: { id: 'b' } },
    { id: 'c', agent: { id: 'c' } },
    { id: 'd', agent: { id: 'd' } },
    { id: 'e', agent: { id: 'e' } },
  ];
  const g = buildTeamGroups({
    sessions: [
      s('b-front', { t: 10 }),          // b: front chat newest
      s('c-front', { t: 1 }),
      task('c-t1', { t: 20 }),          // c: a task is newer than anything else
      task('c-t2', { t: 5 }),
      s('e-front', { t: NaN }),         // e: no usable timestamp
    ],
    active: new Map(),
    characters: chars,
    assignments: { 'b-front': 'b', 'c-front': 'c', 'c-t1': 'c', 'c-t2': 'c', 'e-front': 'e' },
    activity: (x) => x.t ?? 0,
  });
  assert.deepEqual(shape(g), [
    ['c', 'c-front', 'c-t1', 'c-t2'],
    ['b', 'b-front'],
    ['a', 'agent'],
    ['d', 'agent'],
    ['e', 'e-front'],
  ]);
}

// A stand-in header's front chat counts toward its group's recency.
{
  const g = build(
    [s('studio-front', { t: 1 }), s('care-front', { t: 9 }), task('care-t1', { t: 2 })],
    { 'studio-front': 'studio', 'care-front': 'care', 'care-t1': 'care' },
    { 'care-front': 'needs' },
  );
  assert.deepEqual(shape(g), [['care', '^care-front@needs', 'care-t1'], ['studio', 'studio-front']]);
}

console.log('check-roster-groups: ok');
