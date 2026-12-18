// Checks where HTML-preview links go (src/shared/previewLinks.ts).
// Run: npm run check:preview-links  (Node 22.18+, which strips TS types)

import assert from 'assert/strict';
import { classifyPreviewNav } from '../src/shared/previewLinks.ts';

const PAGE = 'studio-media://ws0123abcd4567ef89/docs/report.html';
const nav = (target, current = PAGE) => classifyPreviewNav(target, current);

// Web and mail links leave the app, normalized.
assert.deepEqual(nav('https://example.com/a?b=1#c'), { kind: 'external', url: 'https://example.com/a?b=1#c' });
assert.deepEqual(nav('http://example.com'), { kind: 'external', url: 'http://example.com/' });
assert.deepEqual(nav('HTTPS://Example.com/x'), { kind: 'external', url: 'https://example.com/x' });
assert.deepEqual(nav('mailto:someone@example.com'), { kind: 'external', url: 'mailto:someone@example.com' });
assert.deepEqual(nav('//cdn.example.com/x'), { kind: 'ignore' }); // scheme-relative on studio-media → other host

// Nothing else does.
for (const t of [
  'javascript:alert(1)', 'file:///etc/passwd', 'data:text/html,hi', 'ftp://example.com/',
  'vscode://file/x', 'about:blank', 'blob:studio-media://ws0123abcd4567ef89/x', 'http://[bad',
]) assert.deepEqual(nav(t), { kind: 'ignore' }, t);

// Same document: a fragment scrolls in place; a bare reload is dropped.
assert.deepEqual(nav('#section'), { kind: 'in-page' });
assert.deepEqual(nav(`${PAGE}#x`), { kind: 'in-page' });
assert.deepEqual(nav('#other', `${PAGE}#x`), { kind: 'in-page' });
assert.deepEqual(nav(''), { kind: 'ignore' });
assert.deepEqual(nav(PAGE), { kind: 'ignore' });

// Other files of the same project open in the viewer (main resolves the path).
assert.deepEqual(nav('other.html'), { kind: 'project', url: 'studio-media://ws0123abcd4567ef89/docs/other.html' });
assert.deepEqual(nav('../README.md#top'), { kind: 'project', url: 'studio-media://ws0123abcd4567ef89/README.md#top' });
assert.deepEqual(nav('/src/app.ts'), { kind: 'project', url: 'studio-media://ws0123abcd4567ef89/src/app.ts' });
assert.deepEqual(nav('report.html?x=1'), { kind: 'project', url: 'studio-media://ws0123abcd4567ef89/docs/report.html?x=1' });

// …but not another workspace's site, the stream host, or from a non-preview page.
assert.deepEqual(nav('studio-media://wsffffffffffffffff/a.html'), { kind: 'ignore' });
assert.deepEqual(nav('studio-media://stream/?ws=x&p=/etc/passwd'), { kind: 'ignore' });
assert.deepEqual(nav('other.html', 'https://example.com/'), { kind: 'external', url: 'https://example.com/other.html' });
assert.deepEqual(nav('studio-media://ws0123abcd4567ef89/a.html', 'about:blank'), { kind: 'ignore' });
assert.deepEqual(nav('a.html', ''), { kind: 'ignore' });
assert.deepEqual(nav('a.html', 'not a url'), { kind: 'ignore' });

// Chat html blocks are data: documents: web links leave, nothing reaches a project.
const SNIPPET = 'data:text/html;charset=utf-8,%3Cp%3Ehi%3C%2Fp%3E';
assert.deepEqual(nav('https://example.com/x', SNIPPET), { kind: 'external', url: 'https://example.com/x' });
assert.deepEqual(nav('mailto:a@example.com', SNIPPET), { kind: 'external', url: 'mailto:a@example.com' });
for (const t of ['other.html', '/etc/passwd', '#top', 'studio-media://ws0123abcd4567ef89/a.html', 'studio-media://stream/?ws=x&p=/a', 'file:///etc/hosts', 'data:text/html,x', 'javascript:1']) {
  assert.deepEqual(nav(t, SNIPPET), { kind: 'ignore' }, t);
}

console.log('preview-links: ok');
