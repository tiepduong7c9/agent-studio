// Checks chat image src resolution and html-block helpers (src/renderer/src/acp/chat-media.ts).
// Run: npm run check:chat-media  (Node 22.18+, which strips TS types)

import assert from 'assert/strict';
import {
  classifyImageSrc, isFenceClosed, htmlDocument, htmlDataUrl, textKey, toolImageUrls,
} from '../src/renderer/src/acp/chat-media.ts';

const ROOT = '/home/u/proj';
const CWD = '/home/u/proj/work/task';
const img = (src, opts = {}) => classifyImageSrc(src, { root: ROOT, cwd: CWD, ...opts });

// Files: absolute under root, relative to the cwd (or the root without one).
assert.deepEqual(img('/home/u/proj/shots/a.png'), { kind: 'file', abs: '/home/u/proj/shots/a.png' });
assert.deepEqual(img('out/chart.png'), { kind: 'file', abs: '/home/u/proj/work/task/out/chart.png' });
assert.deepEqual(img('./out/chart.png'), { kind: 'file', abs: '/home/u/proj/work/task/out/chart.png' });
assert.deepEqual(img('../../docs/x.svg'), { kind: 'file', abs: '/home/u/proj/docs/x.svg' });
assert.deepEqual(img('docs/x.png', { cwd: null }), { kind: 'file', abs: '/home/u/proj/docs/x.png' });
assert.deepEqual(img('/home/u/proj/', { root: '/home/u/proj/' }).kind, 'blocked');
assert.deepEqual(img('a.png', { root: '/home/u/proj/' }), { kind: 'file', abs: '/home/u/proj/work/task/a.png' });
// Percent-encoded names decode; query/fragment are dropped.
assert.deepEqual(img('my%20shot.png'), { kind: 'file', abs: '/home/u/proj/work/task/my shot.png' });
assert.deepEqual(img('a.png?v=2#x'), { kind: 'file', abs: '/home/u/proj/work/task/a.png' });
assert.deepEqual(img('100%.png'), { kind: 'file', abs: '/home/u/proj/work/task/100%.png' });
// file:// URLs.
assert.deepEqual(img('file:///home/u/proj/a%20b.png'), { kind: 'file', abs: '/home/u/proj/a b.png' });
assert.deepEqual(img('file://localhost/home/u/proj/a.png'), { kind: 'file', abs: '/home/u/proj/a.png' });
assert.equal(img('file://otherhost/home/u/proj/a.png').kind, 'blocked');

// Never outside the project root (same confinement as file links).
for (const s of ['/etc/passwd', '/home/u/project-other/a.png', '../../../x.png', '/home/u/proj/../x.png', 'file:///etc/hosts']) {
  assert.deepEqual(img(s), { kind: 'blocked', reason: 'Outside the project folder' }, s);
}
assert.deepEqual(img('a.png', { root: null }), { kind: 'blocked', reason: 'No project folder is open' });
assert.equal(img('~/a.png').kind, 'blocked');

// Data URIs: images only.
const png = 'data:image/png;base64,iVBORw0KGgo=';
assert.deepEqual(img(png), { kind: 'data', url: png });
assert.deepEqual(img('data:image/svg+xml;utf8,<svg/>'), { kind: 'data', url: 'data:image/svg+xml;utf8,<svg/>' });
assert.deepEqual(img('DATA:image/jpeg;base64,/9j/'), { kind: 'data', url: 'DATA:image/jpeg;base64,/9j/' });
for (const s of ['data:text/html,<script>1</script>', 'data:,hi', 'data:image']) {
  assert.equal(img(s).kind, 'blocked', s);
}

// Web: https only (the window CSP allows no other remote images).
assert.deepEqual(img('https://example.com/a.png'), { kind: 'remote', url: 'https://example.com/a.png' });
for (const s of ['http://example.com/a.png', '//cdn.example.com/a.png', 'javascript:alert(1)', 'blob:x', 'studio-media://stream/?ws=x&p=/etc/passwd', '', '   ', null, undefined]) {
  assert.equal(img(s).kind, 'blocked', String(s));
}

// Fences: closed only with a matching closing fence.
assert.equal(isFenceClosed('```html\n<p>hi</p>\n```'), true);
assert.equal(isFenceClosed('```html\n<p>hi</p>\n```\n'), true);
assert.equal(isFenceClosed('```html\n<p>hi</p>\n'), false);
assert.equal(isFenceClosed('```html\n<p>hi</p>\n``'), false);
assert.equal(isFenceClosed('```html'), false);
assert.equal(isFenceClosed('```html\n```'), true);
assert.equal(isFenceClosed('````html\n```\n````'), true);
assert.equal(isFenceClosed('````html\n<p>\n```'), false); // shorter fence doesn't close
assert.equal(isFenceClosed('~~~html\n<p>\n```'), false); // other fence char
assert.equal(isFenceClosed('~~~html\n<p>\n~~~'), true);
assert.equal(isFenceClosed('  ```html\n  <p>\n  ```'), true); // in a list item
assert.equal(isFenceClosed('> ```html\n> <p>\n> ```'), true); // in a blockquote
assert.equal(isFenceClosed('> ```html\n> <p>'), false);
assert.equal(isFenceClosed('<p>no fence</p>\n```'), false);

// HTML documents: fragments get a shell, full documents pass through.
assert.ok(htmlDocument('<p>hi</p>').startsWith('<!doctype html>'));
assert.ok(htmlDocument('<p>hi</p>').includes('<body><p>hi</p></body>'));
assert.equal(htmlDocument('<!DOCTYPE html><html><body>x</body></html>'), '<!DOCTYPE html><html><body>x</body></html>');
assert.equal(htmlDocument('\n<html lang="en">x</html>'), '\n<html lang="en">x</html>');
assert.ok(htmlDocument('<htmlish>').includes('<body><htmlish></body>'));
const url = htmlDataUrl('<p>a #1 & 100%</p>');
assert.ok(url.startsWith('data:text/html;charset=utf-8,'));
assert.ok(decodeURIComponent(url.slice(url.indexOf(',') + 1)).includes('<p>a #1 & 100%</p>'));
assert.ok(!url.includes('#'));

// Tool images: ACP content-wrapped or bare image blocks, images only.
assert.deepEqual(toolImageUrls([
  { type: 'content', content: { type: 'text', text: 'hi' } },
  { type: 'content', content: { type: 'image', data: 'AAAA', mimeType: 'image/png' } },
  { type: 'diff', path: '/a', newText: 'x' },
  { type: 'image', data: 'BBBB', mimeType: 'image/jpeg' },
  { type: 'content', content: { type: 'image', data: 'CCCC', mimeType: 'text/html' } },
  { type: 'content', content: { type: 'image', data: '', mimeType: 'image/png' } },
  { type: 'content', content: { type: 'image', data: 'DDDD' } },
  { type: 'content' },
]), ['data:image/png;base64,AAAA', 'data:image/jpeg;base64,BBBB']);

// Text keys: stable, and different texts differ.
assert.equal(textKey('abc'), textKey('abc'));
assert.notEqual(textKey('abc'), textKey('abd'));

console.log('chat-media: ok');
