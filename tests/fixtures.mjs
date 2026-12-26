// Shared, language-neutral test cases live in docs/rewrite/fixtures/*.json so
// the Rust port can run exactly the same tables. Tests load them from here.

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

export const FIXTURES = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', 'docs', 'rewrite', 'fixtures');

export function loadFixture(name) {
  return JSON.parse(fs.readFileSync(path.join(FIXTURES, name), 'utf8'));
}
