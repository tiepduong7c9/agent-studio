// Keeps the rewrite docs consistent: every feature in FEATURES.md has exactly
// one acceptance test in ACCEPTANCE.md (same IDs, same order), IDs are unique,
// and every ID the coverage table names exists.

import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { FIXTURES } from '../fixtures.mjs';

const DOCS = path.dirname(FIXTURES);
const read = (f) => fs.readFileSync(path.join(DOCS, f), 'utf8');
const ids = (text) => [...text.matchAll(/^### ([A-Z]+-\d{3}) /gm)].map((m) => m[1]);

const features = ids(read('FEATURES.md'));
const acceptance = ids(read('ACCEPTANCE.md'));

test('feature IDs are unique', () => {
  assert.deepEqual(features.filter((id, i) => features.indexOf(id) !== i), []);
});

test('every feature has one acceptance test, in the same order', () => {
  assert.deepEqual(acceptance, features);
});

test('dropped features are the same in both docs and each is marked', () => {
  const DROPPED = ['SESS-003', 'SESS-005', 'ROSTER-015', 'ROSTER-016', 'PROJ-006'];
  const dropped = (text) => [...text.matchAll(/^### ([A-Z]+-\d{3}) .* — DROPPED \(not ported\)$/gm)].map((m) => m[1]);
  const f = read('FEATURES.md');
  const a = read('ACCEPTANCE.md');
  assert.deepEqual(dropped(f), DROPPED);
  assert.deepEqual(dropped(a), DROPPED);
  assert.equal([...f.matchAll(/— DROPPED \(not ported\)\n- \*\*Status:\*\* Dropped — not ported/g)].length, DROPPED.length);
  assert.equal([...a.matchAll(/— DROPPED \(not ported\)\n\*\*SKIP — dropped, not ported\.\*\*/g)].length, DROPPED.length);
});

test('IDs named in FEATURES.md tables and lists exist', () => {
  const text = read('FEATURES.md');
  const head = text.slice(0, text.indexOf('\n# 1 '));
  const named = new Set();
  for (const m of head.matchAll(/\b([A-Z]+)-(\d{3})(?:…([A-Z]+)-(\d{3}))?/g)) {
    if (m[3]) for (let n = Number(m[2]); n <= Number(m[4]); n++) named.add(`${m[1]}-${String(n).padStart(3, '0')}`);
    else named.add(`${m[1]}-${m[2]}`);
  }
  const known = new Set(features);
  assert.deepEqual([...named].filter((id) => !known.has(id)), []);
});
