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

// D18 (2026-12-28): dropped from the rewrite, user rarely uses them.
const D18_IDS = ['STATUS-003', ...[1, 2, 3, 4, 5, 6, 8, 9, 10].map((n) => `GIT-${String(n).padStart(3, '0')}`), ...[1, 2, 3, 4, 5, 6, 7, 8].map((n) => `TERM-00${n}`)];

// D21 (2026-12-29): tags dropped from the rewrite, user doesn't use them.
const D21_IDS = ['TAG-001', 'TAG-002', 'TAG-003', 'TAG-004', 'THEME-004'];

const features = ids(read('FEATURES.md'));
const acceptance = ids(read('ACCEPTANCE.md'));

test('feature IDs are unique', () => {
  assert.deepEqual(features.filter((id, i) => features.indexOf(id) !== i), []);
});

test('every feature has one acceptance test, in the same order', () => {
  assert.deepEqual(acceptance, features);
});

test('dropped features are the same in both docs and each is marked', () => {
  const DROPPED = ['SESS-003', 'SESS-005', 'ROSTER-015', 'ROSTER-016', 'PROJ-006', ...D18_IDS, ...D21_IDS];
  const dropped = (text) => [...text.matchAll(/^### ([A-Z]+-\d{3}) .* — DROPPED \(not ported\)$/gm)].map((m) => m[1]);
  const f = read('FEATURES.md');
  const a = read('ACCEPTANCE.md');
  assert.deepEqual(dropped(f).sort(), [...DROPPED].sort());
  assert.deepEqual(dropped(a).sort(), [...DROPPED].sort());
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

// PLAN.md: the feature → phase map (§7) names every feature exactly once, the
// dropped ones in the Dropped column, and each phase's "IDs:" list in §3 matches
// its map column.
const expand = (text) => {
  const out = [];
  for (const m of text.matchAll(/\b([A-Z]+)-(\d{3})(?:…([A-Z]+)-(\d{3}))?/g)) {
    if (m[3]) for (let n = Number(m[2]); n <= Number(m[4]); n++) out.push(`${m[1]}-${String(n).padStart(3, '0')}`);
    else out.push(`${m[1]}-${m[2]}`);
  }
  return out;
};

const planMap = () => {
  const plan = read('PLAN.md');
  const start = plan.indexOf('\n## 7. ');
  assert.ok(start > 0, 'PLAN.md has a section 7');
  const rows = plan.slice(start).split('\n').filter((l) => l.startsWith('|'));
  const header = rows[0].split('|').slice(1, -1).map((c) => c.trim());
  const columns = Object.fromEntries(header.slice(1).map((h) => [h, []]));
  for (const row of rows.slice(2)) {
    const cells = row.split('|').slice(1, -1);
    header.slice(1).forEach((h, i) => columns[h].push(...expand(cells[i + 1] ?? '')));
  }
  return { plan, columns };
};

test('PLAN.md maps every feature to exactly one phase', () => {
  const { columns } = planMap();
  const all = Object.values(columns).flat();
  assert.deepEqual(all.filter((id, i) => all.indexOf(id) !== i), [], 'mapped twice');
  assert.deepEqual(features.filter((id) => !all.includes(id)), [], 'not mapped');
  assert.deepEqual(all.filter((id) => !features.includes(id)), [], 'unknown IDs');
  assert.deepEqual(columns.Dropped.sort(), ['PROJ-006', 'ROSTER-015', 'ROSTER-016', 'SESS-003', 'SESS-005', ...D18_IDS, ...D21_IDS].sort());
});

test('PLAN.md map counts line matches the map', () => {
  const { plan, columns } = planMap();
  const line = plan.match(/^Counts: (.*)$/m);
  assert.ok(line, 'Counts line');
  const stated = Object.fromEntries([...line[1].matchAll(/(P\d|Dropped) (\d+)/g)].map((m) => [m[1], Number(m[2])]));
  const actual = Object.fromEntries(Object.entries(columns).filter(([, v]) => v.length).map(([k, v]) => [k, v.length]));
  assert.deepEqual(stated, actual);
});

test('PLAN.md phase sections list the same IDs as the map', () => {
  const { plan, columns } = planMap();
  for (const phase of ['0', '1', '2', '3', '4', '5']) {
    const at = plan.indexOf(`\n### Phase ${phase} — `);
    assert.ok(at > 0, `Phase ${phase} section`);
    const section = plan.slice(at, plan.indexOf('\n### ', at + 1));
    const ids = section.match(/- \*\*IDs:\*\*([\s\S]*?)\n- \*\*/);
    assert.ok(ids, `Phase ${phase} has an IDs list`);
    assert.deepEqual(expand(ids[1]).sort(), [...columns[`P${phase}`]].sort(), `Phase ${phase}`);
  }
});

// PLAN.md Phase 2 milestones: every Phase 2 ID is in some milestone's *IDs*
// list and no other ID is; only IDs marked "(part" appear in more than one.
test('PLAN.md Phase 2 milestones cover the Phase 2 IDs', () => {
  const { plan, columns } = planMap();
  const at = plan.indexOf('\n#### Phase 2 milestones');
  assert.ok(at > 0, 'Phase 2 milestones section');
  const section = plan.slice(at, plan.indexOf('\n### ', at + 1));
  const lists = [...section.matchAll(/^- \*IDs:\*([\s\S]*?)(?=\n- \*|\n\n)/gm)].map((m) => m[1]);
  assert.equal(lists.length, 8, 'eight milestones');
  const all = lists.flatMap((l) => [...new Set(expand(l))]);
  const p2 = new Set(columns.P2);
  assert.deepEqual([...new Set(all)].filter((id) => !p2.has(id)), [], 'not Phase 2 IDs');
  assert.deepEqual([...p2].filter((id) => !all.includes(id)), [], 'in no milestone');
  const parts = new Set(lists.flatMap((l) => [...l.matchAll(/\b([A-Z]+-\d{3}) \(part/g)].map((m) => m[1])));
  const twice = [...new Set(all.filter((id, i) => all.indexOf(id) !== i))];
  assert.deepEqual(twice.filter((id) => !parts.has(id)), [], 'in two milestones without "(part"');
});

// PLAN.md Phase 3 milestones: the same rule for the Phase 3 IDs, and every
// earlier-phase partial carried to Phase 3 (app-rs/docs/phase2-summary.md
// "Carried to Phase 3", Phase 1's SESS-002 / SESS-012 remote parts) is named in
// exactly one milestone's *Also* list.
const P3_CARRIED = ['NAV-004', 'NAV-012', 'PREF-004', 'NOTIF-005', 'BOARD-002', 'BOARD-010', 'BOARD-012', 'ACCT-006', 'GIT-011', 'AGENT-009', 'AGENT-010', 'SESS-002', 'SESS-012'];

test('PLAN.md Phase 3 milestones cover the Phase 3 IDs and the carried partials', () => {
  const { plan, columns } = planMap();
  const at = plan.indexOf('\n#### Phase 3 milestones');
  assert.ok(at > 0, 'Phase 3 milestones section');
  const section = plan.slice(at, plan.indexOf('\n### ', at + 1));
  const heads = [...section.matchAll(/^\*\*P3-M(\d) — /gm)].map((m) => Number(m[1]));
  assert.deepEqual(heads, [1, 2, 3, 4, 5, 6], 'six milestones in order');
  const lists = [...section.matchAll(/^- \*IDs:\*([\s\S]*?)(?=\n- \*|\n\n)/gm)].map((m) => m[1]);
  const all = lists.flatMap((l) => [...new Set(expand(l))]);
  const p3 = new Set(columns.P3);
  assert.deepEqual([...new Set(all)].filter((id) => !p3.has(id)), [], 'not Phase 3 IDs');
  assert.deepEqual([...p3].filter((id) => !all.includes(id)), [], 'in no milestone');
  const parts = new Set(lists.flatMap((l) => [...l.matchAll(/\b([A-Z]+-\d{3}) \(part/g)].map((m) => m[1])));
  const twice = [...new Set(all.filter((id, i) => all.indexOf(id) !== i))];
  assert.deepEqual(twice.filter((id) => !parts.has(id)), [], 'in two milestones without "(part"');
  const also = [...section.matchAll(/^- \*Also:\*([\s\S]*?)(?=\n- \*|\n\n)/gm)].flatMap((m) => [...new Set(expand(m[1]))]);
  for (const id of P3_CARRIED) assert.equal(also.filter((x) => x === id).length, 1, `${id} carried once`);
  assert.deepEqual(also.filter((id) => p3.has(id)), [], 'Phase 3 IDs belong in *IDs*, not *Also*');
});
