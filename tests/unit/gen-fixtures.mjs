// Regenerates docs/rewrite/fixtures/<logic>.json from tests/unit/inputs.mjs by
// running the current code. Run: npm run fixtures — then review the diff.
// Fixture shape: { description, source, cases: [{ fn, name, args, now?, expected }] }.

import fs from 'node:fs';
import path from 'node:path';
import { FIXTURES } from '../fixtures.mjs';
import { INPUTS } from './inputs.mjs';
import { SUBJECTS, asJson, withNow } from './subjects.mjs';
import { embeddedData } from './theme.mjs';

for (const [file, spec] of Object.entries(INPUTS)) {
  const subjects = SUBJECTS[file];
  const cases = [];
  for (const [fn, name, args, now] of spec.cases) {
    if (!subjects[fn]) throw new Error(`${file}: no subject ${fn}`);
    const plain = asJson(args); // run on exactly what the fixture stores
    // Async subjects (studio-tools) return a promise.
    const expected = asJson(await withNow(now, () => subjects[fn](plain)));
    cases.push({ fn, name, args: plain, ...(now != null ? { now } : {}), expected });
  }
  const out = { description: spec.description, generatedBy: 'tests/unit/gen-fixtures.mjs', cases };
  fs.writeFileSync(path.join(FIXTURES, file), JSON.stringify(out, null, 2) + '\n');
  console.log(`${file}: ${cases.length} cases`);
}

// The colour registry and built-in themes the Rust app embeds (theme.json's data).
const themesOut = path.join(FIXTURES, '../../../app-rs/crates/core/data/themes.json');
fs.mkdirSync(path.dirname(themesOut), { recursive: true });
fs.writeFileSync(themesOut, JSON.stringify(embeddedData()) + '\n');
console.log(`app-rs/crates/core/data/themes.json: written`);
