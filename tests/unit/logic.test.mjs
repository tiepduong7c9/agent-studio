// Table-driven tests of the app's pure logic against the shared fixtures in
// docs/rewrite/fixtures/ (the same tables the Rust port must pass). A failure
// means behaviour changed: fix the code, or — if the change is intended —
// regenerate with `npm run fixtures` and review the diff.

import { describe, test } from 'node:test';
import assert from 'node:assert/strict';
import { loadFixture } from '../fixtures.mjs';
import { INPUTS } from './inputs.mjs';
import { SUBJECTS, asJson, withNow } from './subjects.mjs';

for (const file of Object.keys(INPUTS)) {
  const fx = loadFixture(file);
  describe(file, () => {
    test('fixture covers every input case', () => {
      assert.deepEqual(fx.cases.map((c) => `${c.fn}: ${c.name}`), INPUTS[file].cases.map(([fn, name]) => `${fn}: ${name}`));
    });
    for (const c of fx.cases) {
      test(`${c.fn}: ${c.name}`, async () => {
        // Async subjects (studio-tools) return a promise.
        const got = asJson(await withNow(c.now, () => SUBJECTS[file][c.fn](c.args)));
        assert.deepEqual(got, c.expected);
      });
    }
  });
}
