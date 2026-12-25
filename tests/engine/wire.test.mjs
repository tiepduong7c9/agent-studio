// The engine's value encoding and framing, checked byte for byte against the
// shared fixtures (docs/rewrite/fixtures/wire-values.json) that the Rust client
// must also pass. No daemon needed.

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { decodeValue, encodeMessage, encodeValue, frame } from './wire.mjs';
import { loadFixture } from '../fixtures.mjs';

const fx = loadFixture('wire-values.json');

const fromJson = (v) => {
  if (v && typeof v === 'object' && !Array.isArray(v)) {
    if (v.$undefined) return undefined;
    if (typeof v.$buffer === 'string') return Buffer.from(v.$buffer, 'hex');
  }
  return v;
};

for (const c of fx.cases) {
  test(`encode: ${c.name}`, () => {
    assert.equal(Buffer.concat(encodeValue(fromJson(c.value))).toString('hex'), c.hex);
  });
  test(`decode: ${c.name}`, () => {
    const pos = { i: 0 };
    const buf = Buffer.from(c.hex, 'hex');
    assert.deepEqual(decodeValue(buf, pos), fromJson(c.value));
    assert.equal(pos.i, buf.length, 'consumes exactly the encoded bytes');
  });
}

test('frame: header is type, id, ack, length (u32 big-endian)', () => {
  const bytes = frame(encodeMessage([100, 0, 'sessionManager', 'list'], undefined));
  assert.equal(bytes.toString('hex'), fx.frameExample.hex);
  assert.equal(bytes.readUInt8(0), 1);
  assert.equal(bytes.readUInt32BE(9), bytes.length - 13);
});
