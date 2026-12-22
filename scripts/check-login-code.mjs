// Checks what the sign-in dialog types into Claude's login for a pasted code
// (src/renderer/src/login-code.ts): one token, copy junk dropped, one CR.
// Run: npm run check:login-code  (Node 22.18+, which strips TS types)

import assert from 'assert/strict';
import { loginCodeInput, looksLikeLoginCode } from '../src/renderer/src/login-code.ts';

const code = 'AbC-123_xyz#St4te-_9';

// A clean code gets exactly one Enter (CR: the login's terminal is in raw mode).
assert.equal(loginCodeInput(code), `${code}\r`);

// Whitespace and line breaks from copying (page text, a wrapped line) go.
assert.equal(loginCodeInput(`  ${code}\n`), `${code}\r`);
assert.equal(loginCodeInput(`AbC-123_\r\nxyz#St4te-_9`), `${code}\r`);
assert.equal(loginCodeInput(`\tAbC-123_xyz # St4te-_9 \r\n`), `${code}\r`);

// Bracketed-paste markers and stray control characters go.
assert.equal(loginCodeInput(`\x1b[200~${code}\x1b[201~`), `${code}\r`);
assert.equal(loginCodeInput(`${code}\x04\x7f`), `${code}\r`);

// Nothing to send.
assert.equal(loginCodeInput(''), null);
assert.equal(loginCodeInput(' \n\t\r'), null);
assert.equal(loginCodeInput('\x1b[200~\x1b[201~'), null);

// The shape Claude's login accepts.
assert.equal(looksLikeLoginCode(code), true);
assert.equal(looksLikeLoginCode(` ${code}\n`), true);
assert.equal(looksLikeLoginCode('no-state-here'), false);
assert.equal(looksLikeLoginCode('#state'), false);
assert.equal(looksLikeLoginCode('code#'), false);
assert.equal(looksLikeLoginCode(`${code}${code}`), false, 'pasted twice');
assert.equal(looksLikeLoginCode(''), false);

console.log('login-code: ok');
