// Checks chat file-path detection and resolution (src/renderer/src/acp/file-refs.ts).
// Run: npm run check:file-refs  (Node 22.18+, which strips TS types)

import assert from 'assert/strict';
import { isFileShaped, makeMatcher, pathTokens } from '../src/renderer/src/acp/file-refs.ts';

const HOME = '/home/me/.agent-studio/agents/caredocs-reviewer-foteku';
const REPORT = 'work/review-pr-4556-zmge/.pr-review/pr-4556/pr-4556-review.html';
const tokens = (s) => pathTokens(s).map((t) => t.text);

// Tokenizing: the report path survives whole, prose punctuation is trimmed,
// URLs and issue refs don't produce path tokens.
assert.deepEqual(tokens(`Open ${REPORT}.`), [REPORT]);
assert.deepEqual(tokens(`(see ${REPORT})`), [REPORT]);
assert.deepEqual(tokens('see https://github.com/owner/repo/blob/main/a.html'), []);
assert.deepEqual(tokens('fixed in owner/repo#12'), ['owner/repo']);
assert.deepEqual(tokens('src/a.ts:12:3, then'), ['src/a.ts']);
assert.deepEqual(tokens('1/2 of it, and/or 2026/12/11'), ['1/2', 'and/or', '2026/12/11']); // tokens, but see isFileShaped

// Shape test for paths that aren't in the project index.
for (const p of [
  REPORT, 'dir/sub/.hidden/file.ext', './a/b.md', '../x/y.json', 'a/b.test.ts',
  '/abs/path/report.html',
]) assert.equal(isFileShaped(p), true, p);
for (const p of [
  'and/or', '1/2', '2026/12/11', '12/11/2026', 'owner/repo', 'src/components',
  'a/.pr-review', 'report.html', 'v1/2.0', 'a//b.ts', '~/notes/a.md', '//github.com/a.html',
]) assert.equal(isFileShaped(p), false, p);

// Matcher over an index that, like an agent home, gitignores work/.
const indexed = new Set(['ROLE.md', 'MEMORY.md', 'state/notes.md', 'src/app.ts']);
function setup({ cwd = HOME, onDisk = [] } = {}) {
  const probed = [];
  const disk = new Set(onDisk);
  const match = makeMatcher({
    files: indexed, root: HOME, cwd,
    exists: (abs) => disk.has(abs),
    probe: (abs) => probed.push(abs),
  });
  return { match, probed };
}

// Indexed files keep working: relative, absolute, basename, line refs.
{
  const { match, probed } = setup();
  assert.deepEqual(match('state/notes.md'), { rel: 'state/notes.md', abs: `${HOME}/state/notes.md` });
  assert.deepEqual(match(`${HOME}/src/app.ts`), { rel: 'src/app.ts', abs: `${HOME}/src/app.ts` });
  assert.deepEqual(match('ROLE.md'), { rel: 'ROLE.md', abs: `${HOME}/ROLE.md` });
  assert.deepEqual(match('src/app.ts:40'), { rel: 'src/app.ts', abs: `${HOME}/src/app.ts` });
  assert.deepEqual(probed, []);
}

// The reported case: a gitignored relative path is probed, then linked once
// the probe confirms it exists.
{
  const abs = `${HOME}/${REPORT}`;
  const before = setup();
  assert.equal(before.match(REPORT), null);
  assert.ok(before.probed.includes(abs), 'probes the cwd-relative path');
  const after = setup({ onDisk: [abs] });
  assert.deepEqual(after.match(REPORT), { rel: REPORT, abs });
  assert.deepEqual(after.match(`${abs}`), { rel: REPORT, abs }, 'absolute form too');
}

// A task session: cwd is a worktree under the agent home; relative paths
// resolve against it.
{
  const cwd = `${HOME}/work/task-1`;
  const abs = `${cwd}/.pr-review/out/report.html`;
  const { match } = setup({ cwd, onDisk: [abs] });
  assert.deepEqual(match('.pr-review/out/report.html'), { rel: 'work/task-1/.pr-review/out/report.html', abs });
  assert.deepEqual(match('./.pr-review/out/report.html'), { rel: 'work/task-1/.pr-review/out/report.html', abs });
}

// Negatives: never linked, never probed.
{
  const { match, probed } = setup();
  for (const t of ['and/or', '1/2', '2026/12/11', 'owner/repo', 'arr.length', 'missing.md', '~/x/y.md'])
    assert.equal(match(t), null, t);
  assert.deepEqual(probed, []);
}

// Paths outside the project root are neither linked nor probed.
{
  const { match, probed } = setup({ onDisk: ['/etc/hosts.txt'] });
  assert.equal(match('/etc/hosts.txt'), null);
  assert.equal(match('../../../../../../etc/x/hosts.txt'), null);
  assert.deepEqual(probed, []);
}

console.log('file-refs checks passed');
