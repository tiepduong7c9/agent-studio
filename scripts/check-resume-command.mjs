// Checks the /resume command helpers (src/renderer/src/resume-command.ts):
// parsing, filtering past conversations and resolving `/resume <id>`.
// Run: npm run check:resume-command  (Node 22.18+, which strips TS types)

import assert from 'assert/strict';
import {
  filterConversations, formatSize, isSessionId, parseResume, resolveResumeId, resumeDetail, timeAgo,
} from '../src/renderer/src/resume-command.ts';

// Parsing what was typed.
assert.equal(parseResume('/resume'), '');
assert.equal(parseResume('  /resume  '), '');
assert.equal(parseResume('/resume abc'), 'abc');
assert.equal(parseResume('/resume  fix the  bug '), 'fix the  bug');
assert.equal(parseResume('/resumes'), null);
assert.equal(parseResume('/new'), null);
assert.equal(parseResume('please /resume'), null);

const A = '0b6f0c1e-1111-4a4a-9c9c-000000000001';
const B = '0b6f0c1e-2222-4a4a-9c9c-000000000002';
const C = '7d1e2f3a-3333-4b4b-8d8d-000000000003';
const list = [
  { sessionId: A, title: 'Fix login bug', mtime: 100 },
  { sessionId: C, title: null, mtime: 300 },
  { sessionId: B, title: 'Add resume picker', mtime: 200 },
];

// Newest first; words match the title or the id, case-insensitively.
assert.deepEqual(filterConversations(list, '').map((c) => c.sessionId), [C, B, A]);
assert.deepEqual(filterConversations(list, 'LOGIN').map((c) => c.sessionId), [A]);
assert.deepEqual(filterConversations(list, 'resume picker').map((c) => c.sessionId), [B]);
assert.deepEqual(filterConversations(list, 'picker login'), []);
assert.deepEqual(filterConversations(list, '7d1e').map((c) => c.sessionId), [C]);
assert.equal(list[0].sessionId, A, 'the input list is not reordered');

// `/resume <id>`: exact id or a prefix only one conversation has.
assert.equal(resolveResumeId(list, A.toUpperCase())?.sessionId, A);
assert.equal(resolveResumeId(list, '7d1e')?.sessionId, C);
assert.equal(resolveResumeId(list, '0b6f0c1e'), null, 'ambiguous prefix');
assert.equal(resolveResumeId(list, 'zzz'), null);
assert.equal(resolveResumeId(list, ''), null);
assert.ok(isSessionId(A));
assert.ok(!isSessionId('0b6f0c1e'));
assert.ok(!isSessionId('fix login'));

// Row labels.
const now = 10 * 86400_000;
assert.equal(timeAgo(now - 5_000, now), 'just now');
assert.equal(timeAgo(now - 5 * 60_000, now), '5m ago');
assert.equal(timeAgo(now - 3 * 3600_000, now), '3h ago');
assert.equal(timeAgo(now - 2 * 86400_000, now), '2d ago');
assert.equal(timeAgo(now + 60_000, now), 'just now', 'clock skew never reads as the future');
assert.equal(formatSize(512), '512 B');
assert.equal(formatSize(2048), '2 KB');
assert.equal(formatSize(1.5 * 1024 * 1024), '1.5 MB');
assert.equal(resumeDetail({ sessionId: A, title: null, mtime: now - 3 * 3600_000, prompts: 12, size: 2048 }, now), '3h ago · 12 prompts · 2 KB');
assert.equal(resumeDetail({ sessionId: A, title: null, mtime: now, prompts: 1 }, now), 'just now · 1 prompt');
assert.equal(resumeDetail({ sessionId: A, title: null, mtime: now }, now), 'just now', 'older engines send neither count');

console.log('check-resume-command: ok');
