// Inputs for the shared fixtures. `npm run fixtures` runs each case through the
// current code (tests/unit/subjects.mjs) and writes docs/rewrite/fixtures/*.json
// with the result as `expected` — pinning today's behaviour. `npm test` then
// checks the code still produces exactly those results. Only regenerate after
// a deliberate behaviour change, and review the fixture diff.

import { makeTaskNotice, noticesBlock, taskNoticeText } from '../../engine/src/acp/task-notice.ts';

export const NOW = Date.UTC(2026, 11, 25, 12, 0, 0); // 2026-12-25T12:00:00Z
const MIN = 60_000;
const HOUR = 60 * MIN;
const DAY = 24 * HOUR;
const iso = (ms) => new Date(ms).toISOString();

const meta = (id, extra = {}) => ({ id, name: id, mode: 'acp', status: 'running', cwd: '/w', createdAt: iso(NOW - DAY), ...extra });
const A0 = { done: {}, seenExited: {}, snoozed: {} };
const sched = { crons: [{ id: 'c1', schedule: '*/5 * * * *', recurring: true }] };

// ── needs-you ────────────────────────────────────────────────────────────────
const needsYou = {
  description: 'Needs-you lanes (src/renderer/src/needs-you.ts). Lanes: needs | running | scheduled | idle. A session needs you when it waits on a prompt, finished a turn you have not seen (done), or exited unseen — except agent task sessions (agentTask set), which only count while waiting. Snoozed applies only while waiting.',
  cases: [
    ['laneOf', 'waiting → needs', [meta('a', { claudeStatus: 'waiting' }), false, false]],
    ['laneOf', 'working → running', [meta('a', { claudeStatus: 'working' }), false, false]],
    ['laneOf', 'idle + done → needs', [meta('a', { claudeStatus: 'idle' }), true, false]],
    ['laneOf', 'exited unseen → needs', [meta('a', { status: 'exited' }), false, false]],
    ['laneOf', 'exited seen → idle', [meta('a', { status: 'exited' }), false, true]],
    ['laneOf', 'agent task done → idle (not needs)', [meta('t', { claudeStatus: 'idle', agentId: 'ag', agentTask: 'task1' }), true, false]],
    ['laneOf', 'agent task exited → idle', [meta('t', { status: 'exited', agentId: 'ag', agentTask: 'task1' }), false, false]],
    ['laneOf', 'agent task waiting → needs', [meta('t', { claudeStatus: 'waiting', agentId: 'ag', agentTask: 'task1' }), false, false]],
    ['laneOf', 'scheduled idle → scheduled', [meta('a', { schedule: sched }), false, false]],
    ['laneOf', 'working beats scheduled', [meta('a', { claudeStatus: 'working', schedule: sched }), false, false]],
    ['laneOf', 'plain idle → idle', [meta('a'), false, false]],
    ['needsYouList', 'filters, keeps order, honours snooze while waiting', [[
      meta('w', { claudeStatus: 'waiting' }), meta('s', { claudeStatus: 'waiting' }), meta('d', { claudeStatus: 'idle' }),
      meta('r', { claudeStatus: 'working' }), meta('x', { status: 'exited' }),
    ], { done: { d: NOW }, seenExited: {}, snoozed: { s: true, d: true } }]],
    ['markViewed', 'clears done; marks an exited session seen', [{ done: { a: 1, b: 2 }, seenExited: {}, snoozed: {} }, 'a', [meta('a', { status: 'exited' })]]],
    ['markViewed', 'unknown sid leaves it as is', [{ done: { a: 1 }, seenExited: {}, snoozed: {} }, 'zz', []]],
    ['pruneAttention', 'drops ids of sessions that are gone', [{ done: { a: 1, gone: 2 }, seenExited: { gone: true }, snoozed: { a: true } }, ['a']]],
    ['applySessions', 'finished while unwatched → done stamped once; new turn clears it', [[
      { sessions: [meta('a', { claudeStatus: 'working' })], viewing: { sid: null, focused: true }, now: NOW },
      { sessions: [meta('a', { claudeStatus: 'idle' })], viewing: { sid: null, focused: true }, now: NOW + 1 },
      { sessions: [meta('a', { claudeStatus: 'idle' })], viewing: { sid: null, focused: true }, now: NOW + 2 },
      { sessions: [meta('a', { claudeStatus: 'working' })], viewing: { sid: null, focused: true }, now: NOW + 3 },
    ]]],
    ['applySessions', 'finished while on screen and focused → never done', [[
      { sessions: [meta('a', { claudeStatus: 'working' })], viewing: { sid: 'a', focused: true }, now: NOW },
      { sessions: [meta('a', { claudeStatus: 'idle' })], viewing: { sid: 'a', focused: true }, now: NOW + 1 },
    ]]],
    ['applySessions', 'finished while on screen but window unfocused → done, cleared on focus', [[
      { sessions: [meta('a', { claudeStatus: 'working' })], viewing: { sid: 'a', focused: false }, now: NOW },
      { sessions: [meta('a', { claudeStatus: 'idle' })], viewing: { sid: 'a', focused: false }, now: NOW + 1 },
      { sessions: [meta('a', { claudeStatus: 'idle' })], viewing: { sid: 'a', focused: true }, now: NOW + 2 },
    ]]],
    ['applySessions', 'idle without a working → idle edge is not done', [[
      { sessions: [meta('a', { claudeStatus: 'idle' }), meta('b')], viewing: { sid: null, focused: true }, now: NOW },
    ]]],
  ],
};

// ── roster groups ────────────────────────────────────────────────────────────
const t = (h) => iso(NOW - h * HOUR);
const rosterSessions = [
  meta('mia-front', { agentId: 'mia', createdAt: t(10), lastAttachedAt: t(1) }),
  meta('mia-task1', { agentId: 'mia', agentTask: 'k1', createdAt: t(5) }),
  meta('mia-task2', { agentId: 'mia', agentTask: 'k2', createdAt: t(3) }),
  meta('bo-front', { agentId: 'bo', createdAt: t(2) }),
  meta('bo-task', { agentId: 'bo', agentTask: 'k3', createdAt: t(4) }),
  meta('cy-task', { agentId: 'cy', agentTask: 'k4', createdAt: t(6) }),
  meta('plain', { createdAt: t(0.5) }),
];
const rosterAssign = { 'mia-front': 'c-mia', 'mia-task1': 'c-mia', 'mia-task2': 'c-mia', 'bo-front': 'c-bo', 'bo-task': 'c-bo', 'cy-task': 'c-cy', plain: 'c-plain' };
const rosterChars = [{ id: 'c-mia', agent: { id: 'mia' } }, { id: 'c-bo', agent: { id: 'bo' } }, { id: 'c-cy', agent: null }, { id: 'c-dee', agent: { id: 'dee' } }, { id: 'c-plain' }, { id: 'c-empty' }];
const roster = {
  description: 'Team section grouping (src/renderer/src/roster-groups.ts). Input: sessions, active ([[sid, "needs"|"scheduled"]] — sessions shown in the active strip, not in Team), characters, assignments (sid → characterId). activity(s) = Date.parse(s.lastAttachedAt || s.createdAt). Output: groups newest first with head kind sessions | elsewhere | agent | label, plus teamCount.',
  cases: [
    ['buildTeamGroups', 'nothing active', [{ sessions: rosterSessions, active: [], characters: rosterChars, assignments: rosterAssign }]],
    ['buildTeamGroups', 'front chat in the active strip → elsewhere head over its tasks', [{ sessions: rosterSessions, active: [['mia-front', 'needs'], ['bo-front', 'scheduled']], characters: rosterChars, assignments: rosterAssign }]],
    ['buildTeamGroups', 'front active and no tasks → group omitted', [{ sessions: rosterSessions, active: [['bo-front', 'needs'], ['bo-task', 'needs']], characters: rosterChars, assignments: rosterAssign }]],
  ],
};

// ── recent sessions ──────────────────────────────────────────────────────────
const manyViewed = Object.fromEntries(Array.from({ length: 30 }, (_, i) => [`s${i}`, NOW - (i + 1) * MIN]));
const recent = {
  description: 'Top-bar recent sessions (src/renderer/src/recent-sessions.ts). stampViewed keeps the 30 most recent. pickRecent: viewed sessions by last viewed, then the rest by activity (Date.parse(lastAttachedAt || createdAt)), excluding given ids, up to limit (default 3).',
  cases: [
    ['stampViewed', 'adds a stamp', [{ a: 1 }, 'b', 2]],
    ['stampViewed', 'caps at 30, dropping the oldest', [manyViewed, 'new', NOW]],
    ['pickRecent', 'viewed first, then by activity, excluding current/running', [[
      meta('a', { createdAt: t(9) }), meta('b', { createdAt: t(1) }), meta('c', { createdAt: t(2) }), meta('d', { createdAt: t(3) }), meta('e', { createdAt: t(0) }),
    ], { a: NOW - 5 * MIN, d: NOW - MIN }, ['e'], 3]],
    ['pickRecent', 'limit 1', [[meta('a'), meta('b')], { b: NOW }, [], 1]],
  ],
};

// ── /resume ──────────────────────────────────────────────────────────────────
const convs = [
  { sessionId: '11111111-aaaa-4bbb-8ccc-000000000001', title: 'Fix login bug', mtime: NOW - 2 * HOUR, size: 2048, prompts: 3 },
  { sessionId: '22222222-aaaa-4bbb-8ccc-000000000002', title: 'Refactor roster', mtime: NOW - MIN * 5, size: 5 * 1024 * 1024, prompts: 1 },
  { sessionId: '23333333-aaaa-4bbb-8ccc-000000000003', title: null, mtime: NOW - 3 * DAY },
];
const resume = {
  description: '/resume command helpers (src/renderer/src/resume-command.ts).',
  cases: [
    ['parseResume', 'bare', ['/resume']],
    ['parseResume', 'with arg and spaces', ['  /resume  abc def ']],
    ['parseResume', 'not resume', ['/resumes']],
    ['parseResume', 'plain text', ['resume']],
    ['filterConversations', 'all words must match title or id; newest first', [convs, 'r']],
    ['filterConversations', 'multi-word', [convs, 'fix BUG']],
    ['filterConversations', 'by id fragment', [convs, '2333']],
    ['resolveResumeId', 'exact id', [convs, '11111111-AAAA-4bbb-8ccc-000000000001']],
    ['resolveResumeId', 'unique prefix', [convs, '22']],
    ['resolveResumeId', 'ambiguous prefix → null', [convs, '2']],
    ['resolveResumeId', 'empty → null', [convs, ' ']],
    ['isSessionId', 'uuid', ['11111111-aaaa-4bbb-8ccc-000000000001']],
    ['isSessionId', 'not uuid', ['abc']],
    ['timeAgo', 'just now', [NOW - 30_000, NOW]],
    ['timeAgo', 'minutes', [NOW - 5 * MIN, NOW]],
    ['timeAgo', 'hours', [NOW - 3 * HOUR, NOW]],
    ['timeAgo', 'days', [NOW - 3 * DAY, NOW]],
    ['timeAgo', 'future clamps to just now', [NOW + HOUR, NOW]],
    ['resumeDetail', 'all parts', [convs[0], NOW]],
    ['resumeDetail', 'one prompt, MB', [convs[1], NOW]],
    ['resumeDetail', 'time only', [convs[2], NOW]],
    ['formatSize', 'bytes', [512]],
    ['formatSize', 'KB', [1536]],
    ['formatSize', 'MB', [3.25 * 1024 * 1024]],
  ],
};

// ── login code ───────────────────────────────────────────────────────────────
const login = {
  description: 'Account sign-in code field (src/renderer/src/login-code.ts): strips bracketed-paste markers, whitespace and control chars; appends CR. A Claude login code looks like <code>#<state>.',
  cases: [
    ['loginCodeInput', 'plain', ['abc#def']],
    ['loginCodeInput', 'pasted with markers and newline', ['\u001b[200~ab c#d\nef\u001b[201~']],
    ['loginCodeInput', 'empty', ['  \n ']],
    ['looksLikeLoginCode', 'code#state', ['abc#def']],
    ['looksLikeLoginCode', 'no state', ['abc']],
    ['looksLikeLoginCode', 'two hashes', ['a#b#c']],
    ['looksLikeLoginCode', 'empty code', ['#b']],
  ],
};

// ── chat media ───────────────────────────────────────────────────────────────
const proj = { root: '/home/u/proj', cwd: '/home/u/proj/sub' };
const media = {
  description: 'Chat images and html blocks (src/renderer/src/acp/chat-media.ts). classifyImageSrc → data | remote (https only) | file (inside the project root or an extra root; longest root wins) | blocked with a reason. chatImageView / lightboxStep are ChatMedia.tsx inline logic transcribed in tests/unit/chat-image.mjs: args [src, alt, title, classify options, hasWs (a provider can read the file root), failed, failReason]; the subject classifies src with the options first.',
  cases: [
    ['classifyImageSrc', 'relative to cwd', ['img/a.png', proj]],
    ['classifyImageSrc', 'absolute inside root', ['/home/u/proj/a.png', proj]],
    ['classifyImageSrc', 'dot-dot escapes root', ['../../x.png', proj]],
    ['classifyImageSrc', 'file URL with encoding', ['file:///home/u/proj/my%20pic.png', proj]],
    ['classifyImageSrc', 'file://localhost', ['file://localhost/home/u/proj/a.png', proj]],
    ['classifyImageSrc', 'query/hash stripped', ['a.png?x=1#y', proj]],
    ['classifyImageSrc', 'https', ['https://example.com/a.png', proj]],
    ['classifyImageSrc', 'http blocked', ['http://example.com/a.png', proj]],
    ['classifyImageSrc', 'protocol-relative blocked', ['//example.com/a.png', proj]],
    ['classifyImageSrc', 'data image', ['data:image/png;base64,AAAA', proj]],
    ['classifyImageSrc', 'data non-image', ['data:text/html,hi', proj]],
    ['classifyImageSrc', 'other scheme', ['ftp://x/a.png', proj]],
    ['classifyImageSrc', 'home-relative', ['~/a.png', proj]],
    ['classifyImageSrc', 'no project open', ['a.png', { root: null, cwd: null }]],
    ['classifyImageSrc', 'empty', ['  ', proj]],
    ['classifyImageSrc', 'extra root (agent home) wins when longer', ['/home/u/.agent-studio/agents/x/state/a.png', { root: '/home/u', cwd: null, extraRoots: ['/home/u/.agent-studio/agents/x/'] }]],
    ['classifyImageSrc', 'the root itself is not a file', ['/home/u/proj', proj]],
    ['isFenceClosed', 'closed backticks', ['```html\n<p>x</p>\n```']],
    ['isFenceClosed', 'still streaming', ['```html\n<p>x</p>']],
    ['isFenceClosed', 'closing fence shorter than opening', ['````\nx\n```']],
    ['isFenceClosed', 'tilde vs backtick mismatch', ['~~~\nx\n```']],
    ['isFenceClosed', 'inside a blockquote', ['> ```\n> x\n> ```']],
    ['htmlDocument', 'fragment gets wrapped', ['<b>hi</b>']],
    ['htmlDocument', 'full document kept', ['<!DOCTYPE html><html><body>x</body></html>']],
    ['toolImageUrls', 'image blocks to data URLs, junk skipped', [[
      { type: 'content', content: { type: 'image', data: 'AAA', mimeType: 'image/png' } },
      { type: 'image', data: 'BBB', mimeType: 'image/jpeg' },
      { type: 'content', content: { type: 'text', text: 'x' } },
      { type: 'image', data: 'CCC', mimeType: 'text/plain' },
      { type: 'image', data: '', mimeType: 'image/png' },
    ]]],
    ['classifyImageSrc', 'file URL with a host', ['file://server/home/u/proj/a.png', proj]],
    ['classifyImageSrc', 'FILE URL upper-case, query stripped', ['FILE:///home/u/proj/a.png?v=2', proj]],
    ['classifyImageSrc', 'svg data URI with params', ['data:image/svg+xml;charset=utf-8,%3Csvg%3E', proj]],
    ['classifyImageSrc', 'HTTPS upper-case scheme', ['HTTPS://example.com/a.png', proj]],
    ['classifyImageSrc', 'stray percent kept as written', ['100%.png', proj]],
    ['classifyImageSrc', 'cwd outside the root, relative', ['a.png', { root: '/home/u/proj', cwd: '/tmp/x' }]],
    ['classifyImageSrc', 'no cwd: relative to the root', ['img/a.png', { root: '/home/u/proj/', cwd: null }]],
    ['classifyImageSrc', 'extra root outside the project', ['/srv/shared/a.png', { root: '/home/u/proj', cwd: null, extraRoots: ['', '/srv/shared'] }]],
    ['classifyImageSrc', 'root "/" allows any absolute path', ['/etc/x.png', { root: '/', cwd: null }]],
    ['classifyImageSrc', 'sibling folder with the root as prefix', ['/home/u/project2/a.png', proj]],
    ['classifyImageSrc', 'windows drive is a scheme', ['C:/x.png', proj]],
    ['classifyImageSrc', 'non-ASCII right after "file:/"', ['file:/ảnh.png', proj]],
    ['classifyImageSrc', 'file URL with a non-ASCII path', ['file:///home/u/proj/ảnh – ⌘.png', proj]],
    ['classifyImageSrc', 'non-ASCII relative path', ['hình/Tiếng Việt 👩‍💻.png?x=é', proj]],
    ['classifyImageSrc', 'non-ASCII before ":" is not a scheme', ['é:x.png', proj]],
    ['chatImageView', 'file, loading', ['docs/shot.png', 'shot', undefined, proj, true, false, null]],
    ['chatImageView', 'file, failed with the protocol answer', ['docs/missing.png', 'd', undefined, proj, true, true, '404 ENOENT: no such file or directory']],
    ['chatImageView', 'file, failed without a reason', ['a.png', '', 'T', proj, true, true, null]],
    ['chatImageView', 'file, no workspace for its root', ['a.png', 'a', undefined, proj, false, false, null]],
    ['chatImageView', 'blocked http', ['http://example.com/x.png', 'a', undefined, proj, true, false, null]],
    ['chatImageView', 'blocked outside the project', ['/etc/hosts.png', 'b', undefined, proj, true, false, null]],
    ['chatImageView', 'blocked home-relative', ['~/x.png', 'c', undefined, proj, true, false, null]],
    ['chatImageView', 'no project open', ['a.png', 'a', undefined, { root: null, cwd: null }, false, false, null]],
    ['chatImageView', 'data URI is never echoed', ['data:image/png;base64,AAAA', '', '', proj, true, true, null]],
    ['chatImageView', 'https failed, caption from title', ['https://example.com/a.png', undefined, 'Remote', proj, true, true, null]],
    ['chatImageView', 'empty src', ['', undefined, undefined, proj, true, false, null]],
    ['lightboxStep', 'next wraps to the first', [2, 3, true]],
    ['lightboxStep', 'previous wraps to the last', [0, 3, false]],
    ['lightboxStep', 'middle forward', [1, 3, true]],
    ['textKey', 'empty', ['']],
    ['textKey', 'ascii', ['<p>hello</p>']],
    ['textKey', 'non-ascii (UTF-16 code units)', ['héllo ✓']],
  ],
};

// ── file refs ────────────────────────────────────────────────────────────────
const files = ['src/main.ts', 'src/util/x.ts', 'README.md', 'docs/README.md', 'sub/only.go'];
const refs = {
  description: 'Clickable file paths in chat (src/renderer/src/acp/file-refs.ts). makeMatcher resolves a token relative to cwd, then root, absolute under root, or a unique basename; strips :line[:col]; an unindexed file-shaped path links only if exists() confirms it, else probe() is asked.',
  cases: [
    ['normalizePosix', 'dots', ['/a/./b/../c//d']],
    ['normalizePosix', 'above root', ['/../x']],
    ['pathTokens', 'mixed text', ['See src/main.ts:12, README.md and https://x.com/a/b.ts (or docs/README.md).']],
    ['pathTokens', 'no paths', ['and/or is fine? maybe 1/2']],
    ['pathTokens', 'non-ASCII text around paths (index in UTF-16 units)', ['Xem src/main.ts:12 – rồi “README.md” và ⌘K 👩‍💻 docs/README.md. Tiếng/Việt.md']],
    ['isFileShaped', 'relative file', ['src/a.ts']],
    ['isFileShaped', 'bare name', ['a.ts']],
    ['isFileShaped', 'and/or', ['and/or']],
    ['isFileShaped', 'home', ['~/a/b.ts']],
    ['isFileShaped', 'double slash', ['a//b.ts']],
    ['isFileShaped', 'dotfile', ['a/.env']],
    ['makeMatcher', 'resolution order', [{ files, root: '/p/', cwd: '/p/src', existing: ['/p/build/out.js'] }, [
      'main.ts', 'src/main.ts', 'util/x.ts', '/p/README.md', 'README.md', 'only.go', 'src/main.ts:10:2', 'build/out.js', 'gen/new.ts', '/elsewhere/a.ts', 'notes',
    ]]],
    ['makeMatcher', 'non-ASCII names, digit-only tokens', [{ files: ['src/tệp.ts', 'ảnh/a – b.png', 'README.md'], root: '/p', cwd: '/p', existing: [] }, [
      'tệp.ts', 'src/tệp.ts:3:4', 'ảnh/a – b.png', '12', ':12', '12:3', '⌘', 'README.md:⌘',
    ]]],
  ],
};

// ── app messages (task-update cards) ─────────────────────────────────────────
const turn = (reply, extra = {}) => ({ reply, steps: [], pending: [], ...extra });
const nA = makeTaskNotice({ taskId: 'team-rrss', title: 'Team: sort by recent', status: 'done', turn: turn('Done. **All checks pass.**\n\n- one\n- two', { steps: [{ title: 'Read a.ts', status: 'completed' }, { title: 'Run tests', status: 'failed' }] }) });
const nB = makeTaskNotice({ taskId: 'pub-1x2y', title: 'Publish', status: 'waiting', turn: turn('', { pending: ['Waiting for the user to approve: Bash npm publish'] }) });
const nC = makeTaskNotice({ taskId: 'bad-9', title: 'Bad', status: 'done', turn: turn('x'.repeat(5000), { error: 'Internal error', interrupted: true }) });
const block = noticesBlock([nA, nB, nC]);
// P2-M3: non-ASCII titles/replies/steps, more steps than listed, a cut reply,
// an exited task, and the legacy text format (header ending in " Latest:").
const longSteps = Array.from({ length: 11 }, (_, i) => ({ title: `Bước ${i + 1}: đọc tệp – ⌘K 🚀`, status: i === 10 ? 'in_progress' : i === 9 ? 'cancelled' : 'completed' }));
const nD = makeTaskNotice({ taskId: 'viet-7a', title: 'Sửa lỗi “Đăng nhập” – ⌘K 🚀', status: 'done', turn: turn(`## Kết quả\n\nĐã sửa xong. Tất cả kiểm thử đều qua ✅\n\n${'Dòng dài tiếng Việt có dấu – ổn định. '.repeat(160)}`, { steps: longSteps }) });
const nE = makeTaskNotice({ taskId: 'gone-3', title: 'Dọn dẹp', status: 'exited', turn: null });
const blockVi = noticesBlock([nD, nE]);
const legacy = [
  '[Agent Studio] Task old-1 ("Cũ – legacy 🧪") finished its turn. Latest:',
  'Assistant: First part',
  '  • Read src/app.ts (completed)',
  '  • Bash npm test (failed)',
  'Assistant: Kết quả: xong 🎉',
  'second line',
  '… [120 characters omitted] …',
  'the tail of the reply – còn lại',
  'Waiting for the user to approve: Bash rm -rf build',
  'Error: boom',
  '(turn interrupted)',
].join('\n');
const tasksMeta = [
  meta('front', { agentId: 'mia-1' }),
  meta('t-a', { agentId: 'mia-1', agentTask: 'team-rrss' }),
  meta('t-other', { agentId: 'bob-2', agentTask: 'pub-1x2y' }),
  meta('t-b', { agentId: 'mia-1', agentTask: 'pub-1x2y' }),
  meta('plain'),
];
const app = {
  description: 'Prompts the app/engine sends into a chat (src/renderer/src/acp/app-messages.ts). Text starting "[Agent Studio]" is an app message: task notices parse into task-update cards (from _meta.agentStudio.notices when present, else from the text), anything else is a system note. Inputs were produced by engine/src/acp/task-notice.ts. appMessageView = what AppMessageCard.tsx draws for parseAppMessage(text, meta) (transcribed in tests/unit/task-cards.mjs; numbers formatted en-US); taskSession = its useTaskSession(sessions, chatSid, taskId) → the sid "Open task" opens, or null (no button).',
  cases: [
    ['parseAppMessage', 'a user prompt', ['Please sort the team section']],
    ['parseAppMessage', 'system note', ['[Agent Studio] This conversation is getting long, so it will be restarted after this turn.']],
    ['parseAppMessage', 'notices via _meta', [block.text, block._meta]],
    ['parseAppMessage', 'notices via text only', [block.text]],
    ['parseAppMessage', 'single notice text (wait_for_task result form)', [`[Agent Studio] ${taskNoticeText(nA)}`]],
    ['parseAppMessage', 'non-ASCII notices via _meta (cut reply, 11 steps, exited)', [blockVi.text, blockVi._meta]],
    ['parseAppMessage', 'non-ASCII notices via text only', [blockVi.text]],
    ['parseAppMessage', 'legacy text format', [legacy]],
    ['parseAppMessage', 'header not at the start → system note', ['[Agent Studio] Note first.\n\nTask x-1 ("X") finished its turn.']],
    ['parseAppMessage', 'bad _meta notice → parsed from the text', [`[Agent Studio] ${taskNoticeText(nA)}`, { agentStudio: { notices: [{ kind: 'task', taskId: 7 }] } }]],
    ['parseAppMessage', '_meta notices win even without the prefix', ['Nothing to see', block._meta]],
    ['parseAppMessage', 'empty _meta notices → text', ['[Agent Studio] Xin chào – tiếng Việt 👋', { agentStudio: { notices: [] } }]],
    ['appMessageView', 'cards via _meta', [block.text, block._meta]],
    ['appMessageView', 'non-ASCII cards via _meta', [blockVi.text, blockVi._meta]],
    ['appMessageView', 'non-ASCII cards via text', [blockVi.text]],
    ['appMessageView', 'legacy cards', [legacy]],
    ['appMessageView', 'system line', ['[Agent Studio] Phiên này sẽ khởi động lại – ⌘R']],
    ['appMessageView', 'a user prompt', ['Hello']],
    ['taskSession', 'same agent as the chat', [tasksMeta, 'front', 'pub-1x2y']],
    ['taskSession', 'first task of that id when the chat has no agent', [tasksMeta, 'plain', 'pub-1x2y']],
    ['taskSession', 'unknown chat: any agent', [tasksMeta, 'nope', 'team-rrss']],
    ['taskSession', 'unknown task → no button', [tasksMeta, 'front', 'zzz-0']],
    ['taskSession', 'task of another agent only → no button', [[meta('front', { agentId: 'mia-1' }), meta('t-other', { agentId: 'bob-2', agentTask: 'pub-1x2y' })], 'front', 'pub-1x2y']],
  ],
};

// ── agent-studio MCP tools (studio relay) ────────────────────────────────────
// World and result shapes: tests/unit/studio-tools.mjs.
const sm = (id, extra = {}) => meta(id, { name: `Phiên ${id}`, cwd: `/Users/me/dự-án/${id}`, claudeStatus: 'idle', ...extra });
const studioSessions = [
  sm('ctrl', { controller: true, name: 'Điều phối – ⌘' }),
  sm('busy', { claudeStatus: 'working' }),
  sm('wait', { claudeStatus: 'waiting' }),
  sm('gone', { status: 'exited' }),
  sm('sched', { schedule: sched }),
  sm('idle'),
  sm('remote', { host: 'me@vm1', name: 'Remote 🚀' }),
  sm('rctl', { host: 'me@vm1', controller: true }),
];
const userEv = (seq, text) => ({ type: 'acp_user', seq, blocks: [{ type: 'text', text }] });
const chunk = (seq, text) => ({ type: 'acp_update', seq, update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text } } });
const toolEv = (seq, toolCallId, title, status, upd = false) => ({ type: 'acp_update', seq, update: { sessionUpdate: upd ? 'tool_call_update' : 'tool_call', toolCallId, ...(title ? { title } : {}), ...(status ? { status } : {}) } });
const longVi = 'Một đoạn rất dài – tiếng Việt có dấu. '.repeat(150);
const history = [
  userEv(1, 'Sửa lỗi đăng nhập ⌘K'),
  chunk(2, 'Tôi sẽ đọc '),
  chunk(3, 'mã trước.'),
  toolEv(4, 'tc1', 'Read src/login.ts', 'pending'),
  toolEv(5, 'tc1', null, 'completed', true),
  chunk(6, 'Đã sửa ✅'),
  toolEv(7, 'tc2', 'Bash npm test', 'in_progress'),
  toolEv(8, 'tc2', 'Bash npm test -- --run', 'failed', true),
  { type: 'acp_error', seq: 9, message: 'Internal error' },
  { type: 'acp_stop', seq: 10, stopReason: 'end_turn' },
  userEv(11, longVi),
  chunk(12, longVi),
  { type: 'acp_stop', seq: 13, stopReason: 'cancelled' },
  userEv(14, 'Xoá thư mục build?'),
  { type: 'acp_permission', seq: 15, requestId: 'p1', request: { toolCall: { title: 'Bash rm -rf build' }, options: [{ optionId: 'allow', name: 'Allow' }, { optionId: 'reject', name: 'Reject' }] } },
  { type: 'acp_permission', seq: 16, requestId: 'p0', resolved: 'allow', request: { toolCall: { title: 'old' } } },
  { type: 'acp_elicitation', seq: 17, requestId: 'e1', request: { message: 'Chọn môi trường?' } },
  { type: 'acp_elicitation', seq: 18, requestId: 'e2', request: {} },
];
const W = (extra = {}) => ({ sessions: studioSessions, hostKeys: ['local', 'ssh:me@vm1'], snapshots: { idle: history }, ...extra });
const R = (tool, args = {}, callerSid = 'ctrl') => ({ id: 'r1', callerSid, tool, args });
const stat = (claudeStatus) => ({ type: 'acp_status', claudeStatus });
const studio = {
  description: 'The agent-studio MCP tools the app answers for the controller session (src/main/studio-tools.ts createStudioTools), run against a fake world: see tests/unit/studio-tools.mjs for the world (sessions, hostKeys, snapshots, onPrompt, onWatch, created, fail) and result ({result: {text, isError?}, calls}) shapes. args = [world, request]. Text lengths and clipping count UTF-16 code units, as JS does.',
  cases: [
    ['runStudio', 'unknown tool', [W(), R('rm_rf')]],
    ['runStudio', 'caller is not the controller', [W(), R('list_sessions', {}, 'idle')]],
    ['runStudio', 'caller unknown', [W(), R('list_sessions', {}, 'nope')]],
    ['runStudio', 'a remote controller is refused', [W(), R('list_sessions', {}, 'rctl')]],
    ['runStudio', 'list_sessions: everything', [W(), R('list_sessions')]],
    ['runStudio', 'list_sessions: lanes', [W(), R('list_sessions', { status: ['needs_you', 'running'] })]],
    ['runStudio', 'list_sessions: one host', [W(), R('list_sessions', { host: 'me@vm1' })]],
    ['runStudio', 'list_sessions: local, scheduled', [W(), R('list_sessions', { host: 'local', status: ['scheduled'] })]],
    ['runStudio', 'list_sessions: none match', [W({ hostKeys: ['local'] }), R('list_sessions', { host: 'ssh:other@x' })]],
    ['runStudio', 'list_sessions: the list fails', [W({ fail: { list: 'socket closed' } }), R('list_sessions')]],
    ['runStudio', 'read_session: unknown', [W(), R('read_session', { session_id: 'zzz' })]],
    ['runStudio', 'read_session: default 3 turns', [W(), R('read_session', { session_id: 'idle' })]],
    ['runStudio', 'read_session: 1 turn', [W(), R('read_session', { session_id: 'idle', turns: 1 })]],
    ['runStudio', 'read_session: 2.5 turns rounds to 3', [W(), R('read_session', { session_id: 'idle', turns: 2.5 })]],
    ['runStudio', 'read_session: no conversation (50 turns caps at 20)', [W(), R('read_session', { session_id: 'busy', turns: 50 })]],
    ['runStudio', 'read_session: snapshot fails', [W({ fail: { snapshot: 'boom – lỗi' } }), R('read_session', { session_id: 'idle' })]],
    ['runStudio', 'send_prompt: unknown', [W(), R('send_prompt', { session_id: 'zzz', message: 'hi' })]],
    ['runStudio', 'send_prompt: own session', [W(), R('send_prompt', { session_id: 'ctrl', message: 'hi' })]],
    ['runStudio', 'send_prompt: empty message', [W(), R('send_prompt', { session_id: 'idle', message: '  ' })]],
    ['runStudio', 'send_prompt: mid-turn', [W(), R('send_prompt', { session_id: 'busy', message: 'hi' })]],
    ['runStudio', 'send_prompt: waiting on the user', [W(), R('send_prompt', { session_id: 'wait', message: 'hi' })]],
    ['runStudio', 'send_prompt: sent', [W(), R('send_prompt', { session_id: 'idle', message: 'Chào bạn – say hi 👋' })]],
    ['runStudio', 'send_prompt: wait → finished', [W({ onPrompt: { idle: [stat('working'), chunk(30, 'Xin chào 👋'), stat('idle')] } }), R('send_prompt', { session_id: 'idle', message: 'say hi', wait: true })]],
    ['runStudio', 'send_prompt: wait → needs approval', [W({ onPrompt: { idle: [stat('working'), { type: 'acp_permission', seq: 31, requestId: 'p9', request: { toolCall: { title: 'Bash ls' }, options: [] } }] } }), R('send_prompt', { session_id: 'idle', message: 'ls', wait: true })]],
    ['runStudio', 'send_prompt: wait → status waiting', [W({ onPrompt: { idle: [stat('working'), stat('waiting')] } }), R('send_prompt', { session_id: 'idle', message: 'ls', wait: true })]],
    ['runStudio', 'send_prompt: wait → exited', [W({ onPrompt: { idle: [stat('working'), { type: 'exit', code: 1 }] } }), R('send_prompt', { session_id: 'idle', message: 'crash', wait: true })]],
    ['runStudio', 'send_prompt: wait → stop then idle', [W({ onPrompt: { idle: [chunk(30, 'ok'), { type: 'acp_stop', seq: 31, stopReason: 'end_turn' }, stat('idle')] } }), R('send_prompt', { session_id: 'idle', message: 'go', wait: true })]],
    ['runStudio', 'send_prompt: wait → still working after 1s', [W({ onPrompt: { idle: [stat('working'), chunk(30, 'đang làm…')] } }), R('send_prompt', { session_id: 'idle', message: 'long', wait: true, timeout_seconds: 0.6 })]],
    ['runStudio', 'send_prompt: prompt fails', [W({ fail: { prompt: 'Unknown session' } }), R('send_prompt', { session_id: 'idle', message: 'hi' })]],
    ['runStudio', 'wait_for_session: unknown', [W(), R('wait_for_session', { session_id: 'zzz' })]],
    ['runStudio', 'wait_for_session: own session', [W(), R('wait_for_session', { session_id: 'ctrl' })]],
    ['runStudio', 'wait_for_session: idle → finished at once', [W(), R('wait_for_session', { session_id: 'idle' })]],
    ['runStudio', 'wait_for_session: waiting → at once', [W(), R('wait_for_session', { session_id: 'wait' })]],
    ['runStudio', 'wait_for_session: exited session (not working) → finished', [W(), R('wait_for_session', { session_id: 'gone' })]],
    ['runStudio', 'wait_for_session: working → finishes', [W({ onWatch: { busy: [chunk(40, 'Xong rồi 🎉'), stat('idle')] } }), R('wait_for_session', { session_id: 'busy', timeout_seconds: 30 })]],
    ['runStudio', 'wait_for_session: working → timeout', [W(), R('wait_for_session', { session_id: 'busy', timeout_seconds: 1 })]],
    ['runStudio', 'create_session: relative cwd', [W(), R('create_session', { cwd: 'relative/path' })]],
    ['runStudio', 'create_session: no cwd', [W(), R('create_session', {})]],
    ['runStudio', 'create_session: host not connected', [W(), R('create_session', { cwd: '/tmp', host: 'other@x' })]],
    ['runStudio', 'create_session: started', [W({ created: sm('new-1', { name: 'tmp' }) }), R('create_session', { cwd: '/tmp' })]],
    ['runStudio', 'create_session: named on a host, ~ path', [W({ created: sm('new-2', { host: 'me@vm1' }) }), R('create_session', { cwd: '~/dự-án', host: 'me@vm1', name: 'Thăm dò 🔍' })]],
    ['runStudio', 'create_session: drive-letter path, message sent', [W({ created: sm('new-3', { name: 'w' }) }), R('create_session', { cwd: 'C:\\work', message: 'pwd' })]],
    ['runStudio', 'create_session: message and wait', [W({ created: sm('new-4', { name: 'probe' }), onPrompt: { 'new-4': [stat('working'), chunk(2, '/tmp'), stat('idle')] } }), R('create_session', { cwd: '/tmp', name: 'probe', message: 'pwd', wait: true })]],
    ['runStudio', 'create_session: create fails', [W({ fail: { create: 'cwd does not exist' } }), R('create_session', { cwd: '/nope' })]],
    ['runStudio', 'cancel_turn: unknown', [W(), R('cancel_turn', { session_id: 'zzz' })]],
    ['runStudio', 'cancel_turn: own session', [W(), R('cancel_turn', { session_id: 'ctrl' })]],
    ['runStudio', 'cancel_turn: not running', [W(), R('cancel_turn', { session_id: 'idle' })]],
    ['runStudio', 'cancel_turn: working', [W(), R('cancel_turn', { session_id: 'busy' })]],
    ['runStudio', 'cancel_turn: waiting', [W(), R('cancel_turn', { session_id: 'wait' })]],
  ],
};

// ── buildThread ──────────────────────────────────────────────────────────────
const up = (seq, update, extra = {}) => ({ type: 'acp_update', seq, update, ...extra });
const threadEvents = [
  { type: 'acp_user', seq: 0, blocks: [{ type: 'text', text: 'Fix the ' }, { type: 'text', text: 'bug' }, { type: 'image', mimeType: 'image/png', data: 'AAAA' }] },
  up(3, { sessionUpdate: 'agent_thought_chunk', content: { type: 'text', text: 'Thinking…' } }, { rxAt: 1000 }),
  up(4, { sessionUpdate: 'agent_thought_chunk', content: { type: 'text', text: ' more' } }, { rxAt: 1500 }),
  up(6, { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: 'Looking at it.' } }, { firstSeq: 5 }),
  up(7, { sessionUpdate: 'plan', entries: [{ content: 'Read code', status: 'in_progress', priority: 'high' }] }),
  up(8, { sessionUpdate: 'tool_call', toolCallId: 't1', title: 'Read src/a.ts', kind: 'read', status: 'pending' }),
  up(9, { sessionUpdate: 'tool_call_update', toolCallId: 't1', status: 'completed', content: [{ type: 'content', content: { type: 'text', text: 'file body' } }] }),
  up(10, { sessionUpdate: 'plan', entries: [{ content: 'Read code', status: 'completed', priority: 'high' }, { content: 'Edit', status: 'pending', priority: 'medium' }] }),
  up(11, { sessionUpdate: 'tool_call', toolCallId: 't2', title: 'Edit src/a.ts', kind: 'edit', status: 'in_progress', content: [{ type: 'diff', path: '/p/src/a.ts', oldText: 'a', newText: 'b' }] }),
  { type: 'acp_permission', seq: 12, requestId: 'r1', request: { toolCall: { toolCallId: 't2', title: 'Edit src/a.ts' }, options: [{ optionId: 'allow', name: 'Allow', kind: 'allow_once' }] }, resolved: 'allow' },
  up(13, { sessionUpdate: 'tool_call_update', toolCallId: 'orphan', title: 'Bash', status: 'failed' }),
  { type: 'acp_stop', seq: 14, stopReason: 'cancelled' },
  { type: 'acp_notice', seq: 15, notice: 'model', text: 'Switched to Opus' },
  up(16, { sessionUpdate: 'user_message_chunk', content: { type: 'text', text: 'replayed ' } }),
  up(17, { sessionUpdate: 'user_message_chunk', content: { type: 'text', text: 'prompt' } }),
  { type: 'acp_elicitation', seq: 18, requestId: 'e1', request: { mode: 'form', message: 'Pick one', requestedSchema: { type: 'object', properties: {} } } },
  up(19, { sessionUpdate: 'tool_call', toolCallId: 't3', title: 'Bash', kind: 'execute', status: 'in_progress' }),
  { type: 'acp_error', seq: 20, message: 'Internal error' },
  { type: 'acp_stop', seq: 21, stopReason: 'end_turn' },
  up(undefined, { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: 'no seq' } }),
];
const thread = {
  description: 'Thread model built from engine events (src/renderer/src/acp/buildThread.ts). Item ids derive from firstSeq ?? seq (else the array index). Consecutive chunks of one kind merge; tool_call_update patches its tool card; plan is one card updated in place; a cancelled stop or an error marks still-running tools cancelled.',
  cases: [
    ['buildThread', 'a full turn with tools, plan, permission, cancel, notice, replay, form, error', [threadEvents]],
    ['buildThread', 'empty', [[]]],
    ['recapOf', 'first human text, collapsed', [[{ type: 'acp_user', blocks: [{ type: 'text', text: '<system-reminder>x</system-reminder>' }, { type: 'text', text: '  Fix\n the   bug ' }] }]]],
    ['recapOf', 'none', [[{ type: 'acp_stop', stopReason: 'end_turn' }]]],
    ['modelLabel', 'opus', ['claude-opus-4-5-20251101']],
    ['modelLabel', 'sonnet no version', ['sonnet']],
    ['modelLabel', 'unknown kept', ['fake-model']],
    ['modelLabel', 'null', [null]],
  ],
};

// ── preview links ────────────────────────────────────────────────────────────
const cur = 'studio-media://ws0123456789abcdef/docs/index.html';
const preview = {
  description: 'Where a click inside an HTML preview goes (src/shared/previewLinks.ts): external (http/https/mailto → system browser), in-page (#anchor on the same page), project (another file of the same workspace → file viewer), ignore.',
  cases: [
    ['classifyPreviewNav', 'https', ['https://example.com/x', cur]],
    ['classifyPreviewNav', 'mailto', ['mailto:a@b.c', cur]],
    ['classifyPreviewNav', 'anchor', ['#part', cur]],
    ['classifyPreviewNav', 'same page, no hash', ['index.html', cur]],
    ['classifyPreviewNav', 'relative sibling', ['other.html?x=1', cur]],
    ['classifyPreviewNav', 'other workspace host', ['studio-media://wsffff/x.html', cur]],
    ['classifyPreviewNav', 'javascript', ['javascript:alert(1)', cur]],
    ['classifyPreviewNav', 'file URL', ['file:///etc/passwd', cur]],
    ['classifyPreviewNav', 'from a non-studio page', ['other.html', 'data:text/html,x']],
    ['classifyPreviewNav', 'garbage', ['http://[', '']],
  ],
};

// ── media URLs ───────────────────────────────────────────────────────────────
const mediaUrl = {
  description: 'studio-media: URLs (src/shared/mediaUrl.ts). Workspace ids are `kind:host:/root`. wsHostId = "ws" + two FNV-1a-32 hashes (seeds 0x811c9dc5 and 0x01000193) in hex.',
  cases: [
    ['wsHostId', 'local', ['local:local:/home/u/proj']],
    ['wsHostId', 'ssh', ['ssh:me@box:/srv/app']],
    ['mediaStreamUrl', 'encodes ws and path', ['ssh:me@box:/srv/app', '/srv/app/a b.png']],
    ['mediaSiteUrl', 'encodes segments', ['local:local:/home/u/proj', 'docs/my page.html']],
  ],
};

// ── fuzzy ────────────────────────────────────────────────────────────────────
const fuzzy = {
  description: 'Quick Open fuzzy matching (src/renderer/src/fuzzy.ts). A slash-free query is tried on the basename first (+1000); positions index into the full path (lower-cased).',
  cases: [
    ['fuzzyMatch', 'basename hit', ['app', 'src/renderer/src/App.tsx']],
    ['fuzzyMatch', 'path query', ['rend/app', 'src/renderer/src/App.tsx']],
    ['fuzzyMatch', 'no match', ['xyz', 'src/App.tsx']],
    ['fuzzyMatch', 'empty query', ['', 'a.ts']],
    ['fuzzyMatch', 'subsequence across dirs', ['srcmain', 'src/main/index.ts']],
    ['fuzzyMatch', 'non-ASCII (BMP) path', ['tiếng', 'docs/Tiếng Việt – ghi chú.md']],
    ['rank', 'basename hits first', ['index', ['src/main/index.ts', 'docs/inde-x.md', 'index.html', 'src/renderer/index.html', 'lib/indexer/a.ts']]],
  ],
};

// ── git parsing ──────────────────────────────────────────────────────────────
const NUL = '\0';
const statusOut = [
  '# branch.oid 1234567890abcdef', '# branch.head main', '# branch.upstream origin/main', '# branch.ab +2 -1',
  '1 .M N... 100644 100644 100644 aaa bbb src/a.ts',
  '1 M. N... 100644 100644 100644 aaa bbb src/staged.ts',
  '1 A. N... 000000 100644 100644 000 bbb new.ts',
  '1 .D N... 100644 100644 000000 aaa aaa gone.ts',
  '2 R. N... 100644 100644 100644 aaa bbb R100 renamed.ts', 'old name.ts',
  'u UU N... 100644 100644 100644 100644 aaa bbb ccc conflict.ts',
  '? untracked file.txt',
  '! ignored.log',
].join(NUL) + NUL;
const US = '\x1f', RS = '\x1e';
const logOut = [
  ['a1', 'b1', 'Ann', 'ann@x', '1766000000', 'HEAD -> main, origin/main, tag: v1.0', 'Fix: subject | with pipes'],
  ['b1', 'c1 d1', 'Bob', 'bob@x', '1765000000', '', 'Merge branch \'feat\''],
  ['c1', '', 'Cy', 'cy@x', 'x', '', 'root'],
].map((f) => f.join(US)).join(`${RS}\n`) + RS + '\n';
const git = {
  description: 'git output parsers (src/main/git/parseStatus.ts for `git status --porcelain=v2 --branch -z --untracked-files=all`, parseLog.ts for `git log --format=%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%D%x1f%s%x1e`). Strings hold the real NUL / \\x1f / \\x1e separators.',
  cases: [
    ['parseGitStatus', 'branch, ahead/behind, all change kinds', [statusOut]],
    ['parseGitStatus', 'detached, nothing changed', [`# branch.oid abc${NUL}# branch.head (detached)${NUL}`]],
    ['parseGitLog', 'three commits', [logOut]],
    ['parseGitLog', 'empty', ['']],
    // GIT-011 (P2-M7): worktree.ts parseWorktreeInfo(revParse, shortSha) — the
    // output of `rev-parse --path-format=absolute --show-toplevel --git-common-dir
    // --git-dir --abbrev-ref HEAD` and `rev-parse --short HEAD`.
    ['parseWorktreeInfo', 'main checkout on a branch', ['/Users/me/dự-án/app\n/Users/me/dự-án/app/.git\n/Users/me/dự-án/app/.git\nmain\n', 'a1b2c3d\n']],
    ['parseWorktreeInfo', 'linked worktree (agent task)', ['/Users/me/.agent-studio/agents/mia/work/fix-readme-ab12\n/Users/me/dự-án/app/.git\n/Users/me/dự-án/app/.git/worktrees/fix-readme-ab12\nfeat/sửa-lỗi–🚀\n', 'deadbee']],
    ['parseWorktreeInfo', 'detached HEAD', ['/r\n/r/.git\n/r/.git\nHEAD\n', '0123abc\n']],
    ['parseWorktreeInfo', 'no commits yet (no short sha)', ['/r\n/r/.git\n/r/.git\nmain\n', '']],
    ['parseWorktreeInfo', 'bare repo common dir', ['/srv/wt\n/srv/repo.git\n/srv/repo.git/worktrees/wt\ntopic\n', 'fff0000']],
    ['parseWorktreeInfo', 'trailing slashes and CRLF', ['C:/w/x\r\nC:\\w\\x\\.git\\\r\nC:\\w\\x\\.git\\\r\nmain\r\n', 'abc\r\n']],
    ['parseWorktreeInfo', 'not a repo (empty)', ['', '']],
    ['parseWorktreeInfo', 'missing git dir line', ['/r\n/r/.git\n', 'abc']],
  ],
};

// ── session links, ticket patterns, capture badges (P2-M7) ──────────────────
const lu = (seq, text) => ({ type: 'acp_update', seq, update: { sessionUpdate: 'user_message_chunk', content: { type: 'text', text } } });
const thought = (seq, text) => ({ type: 'acp_update', seq, update: { sessionUpdate: 'agent_thought_chunk', content: { type: 'text', text } } });
const JIRA = { id: 'user:jira', name: 'Jira', kind: 'ticket', urlRegex: 'atlassian\\.net/browse/([A-Z][A-Z0-9]+-\\d+)', label: '$1' };
const CLACHAN = { id: 'user:clachan', name: 'Clachan', kind: 'ticket', urlRegex: '^https://clachan\\.example/w/(\\d+)', label: 'W-$1' };
const NO_GROUP = { id: 'user:nogroup', name: 'Whole match', kind: 'ticket', urlRegex: 'linear\\.app/[a-z]+/issue/[A-Z]+-\\d+', label: '[$1]' };
const BAD = { id: 'user:bad', name: 'Broken', kind: 'pr', urlRegex: 'gitlab\\.com/(', label: '!$1' };
const PR = { id: 'builtin:github-pr', name: 'GitHub PR', kind: 'pr', urlRegex: '^https?://github\\.com/[^/]+/[^/]+/pull/(\\d+)', label: '#$1', builtin: true };
const linkThread = [
  userEv(1, 'Xem https://vi.wikipedia.org/wiki/Việt_Nam nhé – và PR https://github.com/tiep/agent-studio/pull/104.'),
  chunk(2, 'Mình đã mở https://github.com/o'),
  chunk(3, 'wner/repo/pull/'),
  chunk(4, '42 🚀 và ticket https://acme.atlassian.net/browse/AB-7#comment-9, xong!'),
  toolEv(5, 't1', 'Fetch https://tool.example/should-not-count', 'completed'),
  chunk(6, 'Lặp lại: https://github.com/owner/repo/pull/42#issuecomment-1 và **https://docs.example.com/guide**.'),
  thought(7, 'thinking about https://thought.example/x'),
  lu(8, 'replayed prompt https://replay.example/a'),
  lu(9, '/b ⌘'),
];
const linkCases = {
  description: 'Session links (LINK-001…005), ticket patterns and capture badges (TAG-005/006): src/renderer/src/session-links.ts (extractLinks, extractCaptures, classifyUrl, isValidRegex, hasCaptureGroup, repoWebUrl) and capture-store.ts driven directly, plus the inline logic of SessionLinksButton.tsx, SessionsPanel.tsx (CaptureBadges with max 2, WorktreeChip), CapturePatternsDialog.tsx and App.tsx useCaptureSync, transcribed in tests/unit/session-links.mjs. Events are raw engine events (acp_user / acp_update …). Patterns are { id, name, kind: pr|ticket, urlRegex (JS regex source), label ($1 template), builtin? }. captureStoreOps(persisted JSON or null, ops) returns the store state after loading and after each op; ids made by addPattern read "new:<n>". linksView(events, remote): remote = `git remote get-url` output or null.',
  cases: [
    ['extractLinks', 'a URL split across streamed chunks is joined; sources; tool calls and thoughts end a run', [linkThread]],
    ['extractLinks', 'a prompt is scanned whole, never spliced with the next chunk', [[userEv(1, 'see https://a.example'), chunk(2, '/x and https://b.example/y')]]],
    ['extractLinks', 'trailing punctuation, markdown and wrappers', [[chunk(1, 'One **https://x.example/a**. Two (https://y.example/b), [link](https://z.example/c) `https://code.example/d` "https://q.example/e" end https://t.example/f?!… and https://u.example/g;:')]]],
    ['extractLinks', 'fragments dropped except hash routes', [[chunk(1, 'https://d.example/page#L42. https://d.example/page https://app.example/#/settings https://app.example/#!/x https://app.example/#top')]]],
    ['extractLinks', 'only real hosts count', [[chunk(1, 'https://… https://example http://localhost:3000/x http://127.0.0.1:8080/y https://例え.jp/パス https://sub.domain.co.uk/z ftp://f.example https://user:pw@auth.example/p https://a.b http://[::1]:80/ https://999.1.1.1/ https://x.123')]]],
    ['extractLinks', 'case, word boundaries and non-ASCII around links', [[userEv(1, 'HTTPS://UPPER.EXAMPLE/X xhttps://glued.example éhttps://accent.example/a ⌘https://cmd.example/b –https://dash.example/c 🚀https://emoji.example/d https://e.example/x–y'), chunk(2, '\u00a0https://nbsp.example/a\u00a0b https://bom.example/q\ufeffz https://nel.example/r\u0085s')]]],
    ['extractLinks', 'duplicates keep the first source', [[chunk(1, 'https://same.example/p'), userEv(2, 'https://same.example/p again'), chunk(3, 'https://same.example/p')]]],
    ['extractLinks', 'nothing', [[]]],
    ['classifyUrl', 'GitHub PR', ['https://github.com/o/r/pull/42/files', [PR, JIRA]]],
    ['classifyUrl', 'first matching pattern wins; invalid regex skipped', ['https://acme.atlassian.net/browse/AB-7', [BAD, JIRA, { ...JIRA, id: 'user:jira2', label: 'J:$1' }]]],
    ['classifyUrl', 'no capture group → the whole match; $1 replaced every time', ['https://linear.app/team/issue/ENG-12/x', [{ ...NO_GROUP, label: '$1 / $1' }]]],
    ['classifyUrl', 'an optional group that did not take part → the whole match', ['https://x.example/t/abc', [{ id: 'user:opt', name: 'Opt', kind: 'ticket', urlRegex: 'x\\.example/t/(\\d+)?', label: '$1' }]]],
    ['classifyUrl', 'no match', ['https://gitlab.com/o/r/-/merge_requests/3', [PR, JIRA]]],
    ['classifyUrl', 'non-ASCII label and id', ['https://clachan.example/w/123', [{ ...CLACHAN, label: 'Việc – $1 🚀' }]]],
    ['extractCaptures', 'deduped by pattern + id, in first-seen order', [linkThread, [PR, JIRA]]],
    ['extractCaptures', 'no patterns → none', [linkThread, []]],
    ['extractCaptures', 'one URL, two patterns: the first wins', [[chunk(1, 'https://github.com/o/r/pull/7 https://github.com/o/r/pull/7/files https://github.com/x/y/pull/7')], [PR, { ...PR, id: 'user:dup', builtin: undefined, label: 'PR $1' }]]],
    ['isValidRegex', 'valid, invalid, empty', [['^https?://a\\.example/(\\d+)', 'gitlab\\.com/(', '', '(?:a|b)+', '[unclosed', 'x{2,1}', '(?<id>\\d+)']]],
    ['hasCaptureGroup', 'groups, escaped and non-capturing parens', [['a/(\\d+)', 'a/\\(\\d+\\)', 'a/(?:\\d+)', '(?<id>\\d+)', 'a/[(]x', '(', '', 'x(?=y)', '((a)b)']]],
    ['patternHint', 'the regex field hints', [['', '   ', 'gitlab\\.com/(', 'atlassian\\.net/browse/[A-Z]+-\\d+', 'atlassian\\.net/browse/([A-Z]+-\\d+)']]],
    ['repoWebUrl', 'remotes → browsable https', [[
      'git@github.com:tiepduong7c9/agent-studio.git',
      'https://github.com/tiepduong7c9/agent-studio.git',
      'https://user:tok@gitlab.example.com:8443/grp/sub/proj.git/',
      'ssh://git@github.com:22/o/r.git',
      'git://git.example.org/o/r',
      'http://forge.local:3000/o/r',
      '  git@bitbucket.org:team/repo.git\n',
      '/srv/git/repo.git',
      'file:///srv/git/repo.git',
      'git@localhost:o/r.git',
      'git@nodot:o/r.git',
      '',
      'https://github.com/o/dự-án.git',
      'ssh://git@[::1]/o/r',
    ]]],
    ['linksView', 'repo first; the chat copy of it dropped; host / rest', [[chunk(1, 'PR https://github.com/tiepduong7c9/agent-studio/pull/104 and https://github.com/tiepduong7c9/agent-studio and https://www.example.com/ and https://www.example.com/a?b=1#/r')], 'git@github.com:tiepduong7c9/agent-studio.git']],
    ['linksView', 'no remote, no links', [[], null]],
    ['linksView', 'a remote that is not a web URL', [[userEv(1, 'https://vi.wikipedia.org/wiki/Việt_Nam')], '/srv/git/repo.git']],
    ['targetMenu', 'default only, then detected browsers', [[{ id: 'default', name: 'System default' }, { id: 'firefox', name: 'Firefox' }, { id: 'google-chrome', name: 'Google Chrome' }]]],
    ['pillBadges', 'two shown, the rest in +N', [[{ patternId: 'builtin:github-pr', kind: 'pr', id: '1', label: '#1', url: 'https://github.com/o/r/pull/1' }, { patternId: 'user:jira', kind: 'ticket', id: 'AB-7', label: 'AB-7', url: 'https://a.atlassian.net/browse/AB-7' }, { patternId: 'builtin:github-pr', kind: 'pr', id: '3', label: '#3', url: 'https://github.com/o/r/pull/3' }, { patternId: 'user:c', kind: 'ticket', id: '9', label: 'Việc – 9', url: 'https://clachan.example/w/9' }]]],
    ['pillBadges', 'two or fewer', [[{ patternId: 'builtin:github-pr', kind: 'pr', id: '1', label: '#1', url: 'https://github.com/o/r/pull/1' }]]],
    ['pillBadges', 'none', [[]]],
    ['worktreeChip', 'linked worktree on a branch', [{ root: '/h/agents/mia/work/fix-ab12', repo: 'dự-án', repoRoot: '/Users/me/dự-án', branch: 'feat/sửa-lỗi', head: 'deadbee', linked: true }]],
    ['worktreeChip', 'linked, detached', [{ root: '/w/x', repo: 'repo.git', repoRoot: '/srv/repo.git', branch: null, head: '0123abc', linked: true }]],
    ['worktreeChip', 'main checkout → none', [{ root: '/r', repo: 'r', repoRoot: '/r', branch: 'main', head: 'abc', linked: false }]],
    ['worktreeChip', 'not a repo → none', [null]],
    ['syncCaptures', 'working → not scanned', [linkThread, 'working', [PR]]],
    ['syncCaptures', 'idle → scanned', [linkThread, 'idle', [PR]]],
    ['syncCaptures', 'waiting → scanned', [linkThread, 'waiting', [PR, JIRA]]],
    ['captureStoreOps', 'fresh store: the built-in only', [null, []]],
    ['captureStoreOps', 'load puts the built-in first and drops a saved copy of it', [JSON.stringify({ state: { patterns: [JIRA, { ...PR, label: 'old' }], capturesBySid: { s1: [{ patternId: 'builtin:github-pr', kind: 'pr', id: '5', label: '#5', url: 'https://github.com/o/r/pull/5' }] } }, version: 0 }), []]],
    ['captureStoreOps', 'garbage and missing keys', ['{"state":{"patterns":"x"},"version":0}', []]],
    ['captureStoreOps', 'add / edit / remove patterns; the built-in is locked', [null, [
      ['addPattern', { name: '', kind: 'ticket', urlRegex: '', label: '$1' }],
      ['updatePattern', 'new:1', { name: 'Jira – Việt 🚀', urlRegex: 'atlassian\\.net/browse/([A-Z]+-\\d+)' }],
      ['addPattern', { name: 'Second', kind: 'pr', urlRegex: 'x/(\\d+)', label: '!$1' }],
      ['updatePattern', 'builtin:github-pr', { label: 'hacked' }],
      ['removePattern', 'builtin:github-pr'],
      ['removePattern', 'new:1'],
    ]]],
    ['captureStoreOps', 'setCaptures: unchanged is a no-op, empty drops the key; prune', [null, [
      ['setCaptures', 's1', [{ patternId: 'builtin:github-pr', kind: 'pr', id: '1', label: '#1', url: 'https://github.com/o/r/pull/1' }]],
      ['setCaptures', 's2', [{ patternId: 'user:jira', kind: 'ticket', id: 'AB-7', label: 'AB-7', url: 'https://a.atlassian.net/browse/AB-7' }]],
      ['setCaptures', 's1', [{ patternId: 'builtin:github-pr', kind: 'pr', id: '1', label: 'PR 1', url: 'https://github.com/o/r/pull/1' }]],
      ['setCaptures', 's3', []],
      ['setCaptures', 's2', []],
      ['pruneCaptures', ['s2', 's3']],
    ]]],
  ],
};

// ── session format ───────────────────────────────────────────────────────────
const format = {
  description: 'Session labels (src/renderer/src/session-format.ts). Cases with `now` run with the clock pinned to it.',
  cases: [
    ['sessionActivity', 'lastAttachedAt wins', [meta('a', { createdAt: iso(NOW - DAY), lastAttachedAt: iso(NOW - HOUR) })]],
    ['sessionActivity', 'falls back to createdAt', [meta('a', { createdAt: iso(NOW - DAY), lastAttachedAt: null })]],
    ['relTime', 'now', [NOW - 10_000], NOW],
    ['relTime', 'minutes', [NOW - 7 * MIN], NOW],
    ['relTime', 'hours', [NOW - 5 * HOUR], NOW],
    ['relTime', 'days', [NOW - 3 * DAY], NOW],
    ['relTime', 'zero → empty', [0], NOW],
    ['projectLabel', 'basename', ['/home/u/proj/']],
    ['projectLabel', 'root', ['/']],
    ['hostLabel', 'user@host → host', ['me@box.example']],
    ['hostLabel', 'null → local', [null]],
    ['scheduleLabel', 'loop + recurring + reminder', [{ loop: { at: NOW + 10 * MIN, reason: 'check CI' }, crons: [{ id: 'c1', schedule: '0 9 * * 1', recurring: true, prompt: 'standup' }, { id: 'c2', schedule: '30 15 25 12 *', recurring: false, at: NOW + 3 * HOUR }] }], NOW],
    ['scheduleLabel', 'loop without time', [{ loop: {}, crons: [] }], NOW],
    ['scheduleShort', 'earliest time', [{ crons: [{ id: 'c', schedule: 'x', recurring: false, at: NOW + 2 * DAY }, { id: 'd', schedule: 'y', recurring: false, at: NOW + 90 * MIN }] }], NOW],
    ['scheduleShort', 'loop no time', [{ loop: {}, crons: [] }], NOW],
  ],
};

// ── display title ────────────────────────────────────────────────────────────
const display = {
  description: "Session title next to its character's name (src/renderer/src/characters/display-title.ts). offset = where the shown part starts in the full title.",
  cases: [
    ['displayTitle', 'title is the name', [{ name: 'Mia' }, 'mia ']],
    ['displayTitle', 'name · task', [{ name: 'Mia' }, 'Mia · Fix the build']],
    ['displayTitle', 'name - task', [{ name: 'Mia' }, 'Mia - Fix']],
    ['displayTitle', 'name — task', [{ name: 'Mia' }, 'Mia — Fix']],
    ['displayTitle', 'name: task', [{ name: 'Mia' }, 'Mia: Fix']],
    ['displayTitle', 'multi-word name, flexible spaces', [{ name: 'Agent  Studio' }, 'agent studio · Feature spec']],
    ['displayTitle', 'name without separator stays', [{ name: 'Mia' }, 'Miami trip']],
    ['displayTitle', 'separator but nothing after', [{ name: 'Mia' }, 'Mia · ']],
    ['displayTitle', 'other title', [{ name: 'Mia' }, 'Fix the build']],
    ['displayTitle', 'no name', [{ name: ' ' }, 'Fix']],
    ['displayTitle', 'regex chars in name', [{ name: 'C++ (dev)' }, 'C++ (dev) · build']],
  ],
};

// ── agent import / copy dialog ───────────────────────────────────────────────
const rowsIn = [{ path: '/home/u/app', exists: true }, { path: '/Users/me/site', exists: false }];
const row = (source, target, exists, removed = false) => ({ source, target, exists, removed });
const transfer = {
  description: 'Agent import / copy dialog (src/renderer/src/agent-transfer.ts). folderRows: same path, kept. A kept row is flagged when its target is empty, or still the source path that does not exist on the target host. importBlockers: name (case-insensitive clash with agent names on the target host), flagged folders. importOptions: kept targets trimmed, trailing slashes removed, de-duplicated. copyTargets: every host but the source, this computer (null) first. busyReason: a running session of the agent (same id and host) that is working or waiting. Trimming / case are JavaScript\'s (String.prototype.trim: NBSP and BOM count, U+0085 does not; toLowerCase). The rest is the dialogs\' inline logic (tests/unit/agent-transfer.mjs: AgentTransferDialog.tsx, acp-ipc.ts): hostName (null = this computer), exportFileName (the save dialog\'s default), sizeLabel (toFixed(1): a tie rounds up), transferError (an engine without the transfer commands → "too old"), skippedRow ("<path> — <why>"), the dialogs\' texts, importedCharacter (look null = pick a random face) and previewLook (toAnimal of the saved look, else of the name), appData.',
  cases: [
    ['folderRows', 'same path, kept', [rowsIn]],
    ['folderRows', 'none', [[]]],
    ['rowFlagged', 'exists on target', [row('/a', '/a', true)]],
    ['rowFlagged', 'missing, unchanged', [row('/a', '/a', false)]],
    ['rowFlagged', 'missing, edited', [row('/a', '/b', false)]],
    ['rowFlagged', 'missing, removed', [row('/a', '/a', false, true)]],
    ['rowFlagged', 'empty target', [row('/a', '  ', true)]],
    ['importBlockers', 'ready', ['Mover', ['Other'], [row('/a', '/a', true)]]],
    ['importBlockers', 'empty name', ['  ', [], []]],
    ['importBlockers', 'name taken, other case', ['mover ', ['Mover'], []]],
    ['importBlockers', 'one missing folder', ['Mover', [], [row('/a', '/a', false), row('/b', '/b', true)]]],
    ['importBlockers', 'two missing folders', ['Mover', [], [row('/a', '/a', false), row('/b', '', true)]]],
    ['importOptions', 'kept targets, trimmed, deduped', [' Mover ', 'acct-1', true, [row('/a', ' /x/ ', false), row('/b', '/b', true, true), row('/c', '/x', true)]]],
    ['importOptions', 'own login, no folders', ['Mover', null, false, []]],
    ['copyTargets', 'from this computer', [null, ['me@vm1', 'me@vm2']]],
    ['copyTargets', 'from a remote', ['me@vm1', ['me@vm1', 'me@vm2']]],
    ['busyReason', 'idle', [{ id: 'a1', name: 'Mover', host: null }, [{ agentId: 'a1', host: null, status: 'running', claudeStatus: 'idle' }]]],
    ['busyReason', 'front chat working', [{ id: 'a1', name: 'Mover', host: null }, [{ agentId: 'a1', host: null, status: 'running', claudeStatus: 'working' }]]],
    ['busyReason', 'a task waiting', [{ id: 'a1', name: 'Mover', host: null }, [{ agentId: 'a1', agentTask: 't1', host: null, status: 'running', claudeStatus: 'waiting' }]]],
    ['busyReason', 'two tasks', [{ id: 'a1', name: 'Mover', host: null }, [{ agentId: 'a1', agentTask: 't1', status: 'running', claudeStatus: 'working' }, { agentId: 'a1', agentTask: 't2', status: 'running', claudeStatus: 'working' }]]],
    ['busyReason', 'chat and a task', [{ id: 'a1', name: 'Mover', host: null }, [{ agentId: 'a1', status: 'running', claudeStatus: 'working' }, { agentId: 'a1', agentTask: 't2', status: 'running', claudeStatus: 'working' }]]],
    ['busyReason', 'same id on another host', [{ id: 'a1', name: 'Mover', host: 'me@vm1' }, [{ agentId: 'a1', host: null, status: 'running', claudeStatus: 'working' }]]],
    ['busyReason', 'suspended session', [{ id: 'a1', name: 'Mover', host: null }, [{ agentId: 'a1', status: 'suspended', claudeStatus: 'working' }]]],
    // P2-M8 (the Rust port): non-ASCII names and folders, JS whitespace.
    ['rowFlagged', 'NBSP / BOM only target', [row('/a', ' ﻿', true)]],
    ['importBlockers', 'Vietnamese name taken, other case', ['TRỢ LÝ – ⌘ 🚀', ['trợ lý – ⌘ 🚀'], []]],
    ['importBlockers', 'name of only BOM / NBSP', ['﻿ ', [], []]],
    ['importOptions', 'non-ASCII folders, root kept', ['Trợ lý 🚀', null, false, [row('/Users/tiếp/dự-án/', '/Users/tiếp/dự-án///', true), row('/', ' / ', true), row('/x', '/Users/tiếp/dự-án', true)]]],
    ['busyReason', 'Vietnamese name, a task working', [{ id: 'a1', name: 'Trợ lý – ⌘', host: null }, [{ agentId: 'a1', agentTask: 't1', status: 'running', claudeStatus: 'working' }]]],
    // The dialogs' inline logic (tests/unit/agent-transfer.mjs).
    ['hostName', 'this computer / a host', [[null, 'me@vm1', 'vm2']]],
    ['exportFileName', 'names', [['Mover', ' Trợ lý: a/b – ⌘ 🚀 ', '...hidden', '  ', 'a\u0001b|c?', '"*<>"']]],
    ['sizeLabel', 'sizes', [[0, 1023, 1024, 1280, 1331, 1048575, 1048576, 1572864, 5347737]]],
    ['transferError', 'messages', [["sessionManager channel: unknown command 'exportAgent'", "Error invoking remote method 'agents:export': Error: Mover is busy. Wait until its chat and tasks are idle, then try again.", 'Not an Agent Studio agent file (not gzip).', 'Unknown agent a1']]],
    ['skippedRow', 'rows', [['repos — cloned again on the first task', 'state/.env — looks like a credential — left out', 'dự-án/ghi chú.md']]],
    ['exportTexts', 'before', ['Trợ lý 🚀', null, null]],
    ['exportTexts', 'saved', ['Mover', null, { path: '/Users/tiếp/Tải xuống/Mover.agent-studio-agent', size: 1572864 }]],
    ['exportTexts', 'unknown agent, remote', [null, 'me@vm1', null]],
    ['flagText', 'missing', [row('/a', '/a', false), null, true]],
    ['flagText', 'empty', [row('/a', '  ', true), 'me@vm1', true]],
    ['flagText', 'not flagged', [row('/a', '/b', false), null, false]],
    ['importChrome', 'import, form', [null, false, 'form']],
    ['importChrome', 'import, importing', [null, false, 'importing']],
    ['importChrome', 'copy, importing', ['Trợ lý 🚀', true, 'importing']],
    ['importChrome', 'copy, name not loaded', [null, true, 'source']],
    ['importNotes', 'name taken, account missing', ['Mover', 'Công việc – ⌘', null, true, null]],
    ['importNotes', 'account matched', ['Mover', 'Work', 'work-ab12', false, 'me@vm1']],
    ['importNotes', 'own login', ['Mover', null, null, false, null]],
    ['doneText', 'set up', [{ name: 'Trợ lý 🚀', home: '/Users/tiếp/.agent-studio/agents/tro-ly-ab12cd', setupDone: true }, null]],
    ['doneText', 'no ROLE.md', [{ name: 'Mover', home: '/h/agents/mover-x1', setupDone: false }, 'me@vm1']],
    ['importedCharacter', 'face and role from the archive', [{ id: 'tro-ly-ab12cd', name: 'Trợ lý (2)', role: 'engine role', host: null }, { character: { name: 'Trợ lý', role: 'Phát hành 🚀', look: 'panda' } }]],
    ['importedCharacter', 'legacy look object', [{ id: 'm1', name: 'Mia', role: '', host: null }, { character: { name: 'Mia', role: 7, look: { body: 'character-a', head: 'head-b' } } }]],
    ['importedCharacter', 'no app data', [{ id: 'm1', name: 'Mia', role: 'Release', host: 'me@vm1' }, null]],
    ['importedCharacter', 'character without a look', [{ id: 'm1', name: 'Mia', role: 'Release' }, { character: { name: 'Mia' } }]],
    ['previewLook', 'saved look, else from the name', [[[{ character: { look: 'owl' } }, 'X'], [null, 'Trợ lý 🚀'], [{ character: {} }, 'Mover'], [{ character: { look: 'not-an-animal' } }, 'Mover']]]],
    ['appData', 'a character / none', [[{ id: 'c1', name: 'Trợ lý', role: '🚀', look: 'panda', agent: { id: 'a', host: null } }, null]]],
  ],
};

// ── composer ─────────────────────────────────────────────────────────────────
const agentCmds = [
  { name: 'compact', description: 'Compact the conversation' },
  { name: 'review', description: 'Review a PR', input: { hint: 'PR number' } },
  { name: 'init', description: 'Init CLAUDE.md' },
  { name: 'new', description: 'agent duplicate of a built-in' },
  { name: 'plugin:do-thing', description: 'A plugin skill' },
  { name: 'Context', description: 'Upper-case name' },
  { name: 'cost', description: 'Show cost' },
  { name: 'code-review', description: 'Review code' },
  { name: 'co2', description: 'digits' },
  { name: 'mcp', description: 'MCP servers' },
  { name: 'memory', description: 'Edit memory' },
];
const skill = (name, description, scope) => ({ id: `${scope}:${name}`, name, description, scope, dir: `/s/${name}` });
const skills = [
  skill('pdf', 'Read and write PDF files', 'host'),
  skill('deploy', 'Deploy the app', 'project'),
  skill('docx', 'Word documents', 'host'),
  skill('db-migrate', 'Run database migrations', 'project'),
  skill('a1', 'one', 'host'), skill('a2', 'two', 'host'), skill('a3', 'three', 'host'),
  skill('a4', 'four', 'host'), skill('a5', 'five', 'host'), skill('a6', 'six', 'host'),
];
const noPopup = { shift: false, working: false, popup: null, caretFirst: false, caretLast: false };
const composerCases = {
  description: 'Composer logic (COMP-001…COMP-007, CMD-001…CMD-004, CHAT-021 Mention): drafts-store.ts and command-history.ts driven directly; the rest is inline in AcpThread.tsx and transcribed in tests/unit/composer.mjs. Offsets are UTF-16 code units in JS — cases stay ASCII so they equal byte offsets.',
  cases: [
    ['drafts', 'set, overwrite, clear on empty, prune', [[
      ['set', 's1', 'draft A'], ['set', 's2', 'draft B'], ['set', 's1', 'draft A2'], ['set', 's2', ''], ['set', 's3', 'x'], ['prune', ['s1']],
    ]]],
    ['drafts', 'clearing an unknown sid is a no-op', [[['set', 'zz', ''], ['set', 'a', ' '], ['prune', []]]]],
    ['recordCommands', 'most recent first, deduped', [['compact', 'review', 'compact', 'init']]],
    ['recordCommands', 'capped at 12', [['c1', 'c2', 'c3', 'c4', 'c5', 'c6', 'c7', 'c8', 'c9', 'c10', 'c11', 'c12', 'c13', 'c14']]],
    ['cmdQuery', 'bare slash', ['/']],
    ['cmdQuery', 'token, lower-cased', ['/CoMp']],
    ['cmdQuery', 'after a space: closed', ['/review ']],
    ['cmdQuery', 'not at the start', [' /x']],
    ['cmdQuery', 'two lines', ['/a\nb']],
    ['cmdQuery', 'plain text', ['hello']],
    ['cmdSuggestions', 'bare slash: built-ins and agent commands, max 8, alphabetical', ['/', agentCmds, []]],
    ['cmdSuggestions', 'filter "co", recent first', ['/co', agentCmds, ['cost', 'zzz', 'compact']]],
    ['cmdSuggestions', 'built-in kept over agent duplicate', ['/ne', agentCmds, []]],
    ['cmdSuggestions', 'case-insensitive and punctuation', ['/C', agentCmds, []]],
    ['cmdSuggestions', 'plugin name', ['/plugin:', agentCmds, []]],
    ['cmdSuggestions', 'no match', ['/xyz', agentCmds, []]],
    ['cmdSuggestions', 'closed after a space', ['/co ', agentCmds, []]],
    ['mentionQuery', 'at start', ['@']],
    ['mentionQuery', 'after a word', ['use @Pd']],
    ['mentionQuery', 'after a newline', ['line\n@do']],
    ['mentionQuery', 'inside a word: no', ['mail@x']],
    ['mentionQuery', 'finished token: no', ['@pdf ']],
    ['mentionQuery', 'double @', ['@@x']],
    ['mentionQuery', 'non-ASCII token', ['hỏi “⌘” – @Kỹ-Năng']],
    ['mentionQuery', 'after a multi-byte char: no', ['👩‍💻@x']],
    ['mentionSuggestions', 'bare @: project first, then by name, max 8', ['@', skills]],
    ['mentionSuggestions', 'matches description', ['use @migr', skills]],
    ['mentionSuggestions', 'matches name, case-insensitive', ['@D', skills]],
    ['mentionSuggestions', 'not mentioning', ['hello', skills]],
    ['applyMention', 'replaces the token', ['please use @pd', 'pdf']],
    ['applyMention', 'bare @', ['@', 'deploy']],
    ['applyMention', 'non-ASCII draft and token', ['Tiếng Việt – @kỹ', 'kỹ-năng']],
    ['quoteSelection', 'empty draft', ['', 'line one\nline two']],
    ['quoteSelection', 'draft without newline', ['hi', 'quote']],
    ['quoteSelection', 'draft ending with one newline', ['hi\n', 'quote']],
    ['quoteSelection', 'draft ending with a blank line', ['hi\n\n', 'quote']],
    ['promptHistory', 'user items only, trimmed, no "<", "[Agent Studio]" or blank', [[
      { kind: 'user', id: 'u0', text: '  one ' }, { kind: 'assistant', id: 'a1', text: 'x' }, { kind: 'user', id: 'u2', text: '<system>x' },
      { kind: 'user', id: 'u3', text: '   ' }, { kind: 'user', id: 'u4', text: 'two\nlines' }, { kind: 'user', id: 'u5', text: '[Agent Studio] Task t1 finished its turn' },
    ]]],
    ['caretOnFirstLine', 'single line', ['abc', 1, 1]],
    ['caretOnFirstLine', 'second line', ['ab\ncd', 4, 4]],
    ['caretOnFirstLine', 'end of first line', ['ab\ncd', 2, 2]],
    ['caretOnFirstLine', 'selection', ['abc', 0, 2]],
    ['caretOnLastLine', 'first of two lines', ['ab\ncd', 1, 1]],
    ['caretOnLastLine', 'start of last line', ['ab\ncd', 3, 3]],
    ['caretOnLastLine', 'empty', ['', 0, 0]],
    ['historyWalk', 'up, up, up stays, down, down restores', [['one', 'two'], [{ key: 'up' }, { key: 'up' }, { key: 'up' }, { key: 'down' }, { key: 'down' }, { key: 'down' }]]],
    ['historyWalk', 'partial draft restored', [['one', 'two'], [{ type: 'partial' }, { key: 'up' }, { key: 'down' }]]],
    ['historyWalk', 'typing resets the position', [['one', 'two'], [{ key: 'up' }, { key: 'up' }, { type: 'one!' }, { key: 'up' }, { key: 'down' }]]],
    ['historyWalk', 'no history: never consumed', [[], [{ key: 'up' }, { key: 'down' }]]],
    ['submitAction', 'trimmed prompt', ['  hello \n', 0]],
    ['submitAction', 'blank, no attachments', ['  \n ', 0]],
    ['submitAction', 'blank with an image', ['  ', 1]],
    ['submitAction', '/new', ['/new', 0]],
    ['submitAction', '/clear with spaces', [' /clear ', 0]],
    ['submitAction', '/new with an image is a prompt', ['/new', 1]],
    ['submitAction', '/resume bare', ['/resume', 0]],
    ['submitAction', '/resume with id', ['/resume  abc123 ', 0]],
    ['submitAction', '/resumes is an agent command', ['/resumes', 0]],
    ['submitAction', 'agent command records its name', ['/review 42 now', 0]],
    ['submitAction', 'multi-line command', ['/compact\nkeep the plan', 0]],
    ['applyCommand', 'takes input', [{ name: 'review', description: '', input: { hint: 'PR' } }]],
    ['applyCommand', 'runs at once', [{ name: 'new', description: '' }]],
    ['completeCommand', 'always completes', [{ name: 'new', description: '' }]],
    ['keyAction', 'enter sends', ['enter', noPopup]],
    ['keyAction', 'shift+enter newline', ['enter', { ...noPopup, shift: true }]],
    ['keyAction', 'esc while working cancels', ['escape', { ...noPopup, working: true }]],
    ['keyAction', 'esc idle does nothing special', ['escape', noPopup]],
    ['keyAction', 'up on first line recalls', ['up', { ...noPopup, caretFirst: true }]],
    ['keyAction', 'up elsewhere moves the caret', ['up', noPopup]],
    ['keyAction', 'down on last line', ['down', { ...noPopup, caretLast: true }]],
    ['keyAction', 'tab without popup', ['tab', noPopup]],
    ['keyAction', 'cmd popup: down', ['down', { ...noPopup, popup: 'cmd', caretLast: true }]],
    ['keyAction', 'cmd popup: enter applies', ['enter', { ...noPopup, popup: 'cmd' }]],
    ['keyAction', 'cmd popup: tab completes', ['tab', { ...noPopup, popup: 'cmd' }]],
    ['keyAction', 'cmd popup: esc closes even while working', ['escape', { ...noPopup, popup: 'cmd', working: true }]],
    ['keyAction', 'mention popup: enter picks', ['enter', { ...noPopup, popup: 'mention' }]],
    ['keyAction', 'mention popup: tab picks', ['tab', { ...noPopup, popup: 'mention' }]],
    ['keyAction', 'mention popup: up', ['up', { ...noPopup, popup: 'mention', caretFirst: true }]],
    ['keyAction', 'mention popup: esc', ['escape', { ...noPopup, popup: 'mention' }]],
    ['keyAction', 'resume picker: enter sends', ['enter', { ...noPopup, popup: 'resume' }]],
    ['keyAction', 'resume picker: esc clears', ['escape', { ...noPopup, popup: 'resume' }]],
    ['keyAction', 'resume picker: tab', ['tab', { ...noPopup, popup: 'resume' }]],
  ],
};

const askOpt = (c, description) => ({ const: c, title: c, _meta: { '_claude/askUserQuestionOption': { description } } });
const permReq = (options, content) => ({ toolCall: { toolCallId: 't1', title: 'Edit src/a.ts', ...(content ? { content } : {}) }, options });
const toolCardCases = {
  description: 'Tool, thinking, plan, permission and question cards (CHAT-013/014, TOOL-001…TOOL-006, PERM-001/002/003/005): inline in AcpThread.tsx, transcribed in tests/unit/tool-cards.mjs. Strings stay ASCII except the arrows/ellipsis the app itself writes.',
  cases: [
    ['toolMeta', 'known kinds', [['read', 'edit', 'delete', 'move', 'search', 'execute', 'fetch', 'think']]],
    ['toolMeta', 'unknown or missing kind', [['other', null, '']]],
    ['displayTitle', 'edit collapses paths', ['edit', 'Edit src/renderer/src/components/AcpThread.tsx']],
    ['displayTitle', 'read keeps plain words, collapses each path', ['read', 'Read docs/a.md and /abs/path/b.txt (lines 1-20)']],
    ['displayTitle', 'move with quotes', ['move', 'Move "src/old name.ts" to \'lib/new.ts\'']],
    ['displayTitle', 'execute is left intact', ['execute', 'cat src/a/b.ts | grep x']],
    ['displayTitle', 'no kind', [null, 'Edit src/a.ts']],
    ['displayTitle', 'trailing slash keeps the token', ['read', 'Read src/dir/']],
    ['diffLines', 'replace one line', ['a\nb\nc', 'a\nB\nc']],
    ['diffLines', 'insert and delete', ['one\ntwo\nthree\nfour', 'zero\none\nthree\nfour\nfive']],
    ['diffLines', 'no old text: all added', ['', 'x\ny']],
    ['diffLines', 'no new text: all removed', ['x\ny', '']],
    ['diffLines', 'identical', ['same\ntext', 'same\ntext']],
    ['diffLines', 'trailing newline', ['a\n', 'a\nb\n']],
    ['diffLines', 'tie-breaking prefers deletions first', ['x\ny', 'y\nx']],
    ['diffLines', 'repeated lines', ['a\nb\na\nb', 'b\na\nb\na']],
    ['diffStat', 'two diffs summed, text ignored', [[
      { type: 'diff', path: '/p/a.ts', oldText: 'a\nb', newText: 'a\nc\nd' },
      { type: 'content', content: { type: 'text', text: 'ok' } },
      { type: 'diff', path: '/p/b.ts', oldText: null, newText: 'new' },
    ]]],
    ['diffStat', 'no diff → null', [[{ type: 'content', content: { type: 'text', text: 'x' } }]]],
    ['hasContent', 'empty text only', [[{ type: 'content', content: { type: 'text', text: '' } }, { type: 'terminal', terminalId: 't' }]]],
    ['hasContent', 'text', [[{ type: 'content', content: { type: 'text', text: 'out' } }]]],
    ['hasContent', 'diff', [[{ type: 'diff', path: 'a', oldText: '', newText: '' }]]],
    ['hasContent', 'nothing', [[]]],
    ['toolSections', 'diff, text, empty text skipped, image skipped', [[
      { type: 'diff', path: '/p/a.ts', oldText: 'x', newText: 'y' },
      { type: 'content', content: { type: 'text', text: 'done' } },
      { type: 'content', content: { type: 'text', text: '' } },
      { type: 'content', content: { type: 'image', data: 'AAA', mimeType: 'image/png' } },
      { type: 'diff', oldText: 'a' },
    ]]],
    ['toolStatus', 'all statuses', [['completed', 'failed', 'cancelled', 'pending', 'in_progress', '']]],
    ['toolOutput', 'plain text', ['line 1\nline 2']],
    ['toolOutput', 'single fence with language', ['```bash\nls -la\ntotal 0\n```']],
    ['toolOutput', 'fence without language, surrounding whitespace', ['\n```\nplain\n```\n  ']],
    ['toolOutput', 'two fences: only the outer markers go (lazy regex quirk, kept)', ['```\na\n```\n\n```\nb\n```']],
    ['toolOutput', 'system reminders split out', ['result\n<system-reminder>\nbe careful\n</system-reminder>\nmore<system-reminder>x</system-reminder>']],
    ['toolOutput', 'reminder inside a fence', ['```text\nok\n<system-reminder>r</system-reminder>\n```']],
    ['thoughtLabel', 'live', [true, 1000, 5000]],
    ['thoughtLabel', 'settled 4 s', [false, 1000, 5200]],
    ['thoughtLabel', 'settled under a second → 1 s', [false, 1000, 1100]],
    ['thoughtLabel', 'from history (no timing)', [false, null, null]],
    ['workingRow', 'working, last item is the thought', [[{ kind: 'user', id: 'u0' }, { kind: 'thought', id: 't1' }], true]],
    ['workingRow', 'working, thought then text', [[{ kind: 'thought', id: 't1' }, { kind: 'assistant', id: 'a2' }], true]],
    ['workingRow', 'idle', [[{ kind: 'thought', id: 't1' }], false]],
    ['workingRow', 'two thoughts: only the last is live', [[{ kind: 'thought', id: 't1' }, { kind: 'tool', id: 'x' }, { kind: 'thought', id: 't3' }], true]],
    ['planEntries', 'statuses', [[
      { content: 'Read the code', status: 'completed', priority: 'high' },
      { content: 'Write tests', status: 'in_progress', priority: 'medium' },
      { content: 'Ship', status: 'pending', priority: 'low' },
    ]]],
    ['planText', 'joined text blocks', [permReq([], [
      { type: 'content', content: { type: 'text', text: '# Plan\n\n1. a' } },
      { type: 'diff', path: 'x', oldText: '', newText: 'y' },
      { type: 'content', content: { type: 'text', text: '2. b' } },
    ])]],
    ['planText', 'no content', [permReq([])]],
    ['permissionActions', 'with a reject option', [permReq([
      { optionId: 'allow', name: 'Allow', kind: 'allow_once' },
      { optionId: 'always', name: 'Always allow', kind: 'allow_always' },
      { optionId: 'no', name: 'Reject', kind: 'reject_once' },
    ])]],
    ['permissionActions', 'no reject option → extra Reject', [permReq([
      { optionId: 'yes', name: 'Yes, and auto-accept', kind: 'allow_always' },
      { optionId: 'plan', name: 'No, keep planning', kind: 'other' },
    ])]],
    ['permissionResolved', 'answered', [permReq([{ optionId: 'allow', name: 'Allow', kind: 'allow_once' }]), 'allow']],
    ['permissionResolved', 'unknown option id', [permReq([{ optionId: 'allow', name: 'Allow', kind: 'allow_once' }]), 'gone']],
    ['permissionResolved', 'cancelled', [permReq([]), '__cancelled__']],
    ['optionDescription', 'from _meta', [askOpt('Rust', 'Fast and safe')]],
    ['optionDescription', 'from "label — description" title', [{ const: 'Go', title: 'Go — Simple' }]],
    ['optionDescription', 'none', [{ const: 'C', title: 'C' }]],
    ['formFields', 'AskUserQuestion: single, multi, other text', [{
      mode: 'form',
      message: 'A few questions',
      requestedSchema: {
        type: 'object',
        properties: {
          question_0: { type: 'string', title: 'Which language?', oneOf: [askOpt('Rust', 'Fast and safe'), { const: 'Go', title: 'Go — Simple' }] },
          question_0_other: { type: 'string', title: 'Other', description: 'Something else' },
          question_1: { type: 'array', title: 'Which platforms?', description: 'Pick any', items: { anyOf: [{ const: 'macOS', title: 'macOS' }, { const: 'Linux', title: 'Linux' }] } },
          note: { type: 'string', description: 'Anything to add?' },
          bare: { type: 'string' },
        },
      },
    }]],
    ['formFields', 'no schema', [{ mode: 'form', message: 'x' }]],
    ['formValues', 'set, toggle on/off, overwrite', [[
      { set: ['question_0', 'Rust'] },
      { toggle: ['question_1', 'macOS'] },
      { toggle: ['question_1', 'Linux'] },
      { toggle: ['question_1', 'macOS'] },
      { set: ['note', 'hi'] },
      { set: ['question_0', 'Go'] },
    ]]],
    ['formValues', 'toggle over a string value starts fresh', [[{ set: ['k', 'x'] }, { toggle: ['k', 'a'] }]]],
    ['formValues', 'nothing', [[]]],
    // The text input's onChange sets the value on every keystroke, so a field
    // typed in and then cleared is sent as "" (one never typed in is absent).
    ['formValues', 'text typed then cleared is sent as an empty string', [[{ set: ['note', 'h'] }, { set: ['note', 'hi'] }, { set: ['note', ''] }]]],
    ['formValues', 'key order = first edit (text before a pick)', [[{ set: ['note', 'x'] }, { set: ['question_0', 'Rust'] }, { set: ['note', 'xy'] }]]],
    ['elicitationResolved', 'all actions', [['accept', 'decline', 'cancel']]],
  ],
};

// ── M5: pickers, bookmarks, New Session, title bar ───────────────────────────
const modes = {
  currentModeId: 'default',
  availableModes: [
    { id: 'default', name: 'Default', description: 'Ask before edits' },
    { id: 'acceptEdits', name: 'Accept Edits', description: 'Auto-accept edits' },
    { id: 'plan', name: 'Plan' },
  ],
};
const models = {
  currentModelId: 'default',
  availableModels: [
    { id: 'default', name: 'Default (recommended)', description: 'Opus 4.7 with 1M context' },
    { id: 'sonnet', name: 'Sonnet', description: 'Everyday tasks' },
    { id: 'opus[1m]', name: 'Opus (1M context)' },
    { id: 'claude-opus-4-6', name: 'Opus 4.6', description: 'Legacy' },
    { id: 'claude-sonnet-4-5-20250929', name: 'Sonnet 4.5' },
    { id: 'claude-opus-4-1[1m]', name: 'Opus 4.1 (1M)' },
  ],
};
const efforts = { currentEffortId: 'high', availableEfforts: [{ id: 'low', name: 'Low', description: 'Fastest' }, { id: 'high', name: 'High' }] };
const pickerCases = {
  description: 'Mode / model / effort pickers (MODEL-001…MODEL-005): the toolbar and menus are inline in AcpThread.tsx, transcribed in tests/unit/pickers.mjs; pickerState drives the real acp/store.ts (setHistory, appendEvent, set*Local) for one session.',
  cases: [
    ['isLegacyModel', 'pinned ids vs aliases', [['claude-opus-4-6', 'claude-sonnet-4-5-20250929', 'Claude-Haiku-4-5', 'claude-opus-4-1[1m]', 'opus', 'sonnet[1m]', 'default', 'claude-opus', 'claude-3-opus']]],
    ['toolbar', 'nothing reported yet: placeholders', [{}]],
    ['toolbar', 'model id only: read-only pill (MODEL-003)', [{ model: 'claude-opus-4-6-20260101' }]],
    ['toolbar', 'unknown family pill shows the raw id', [{ model: 'gpt-x' }]],
    ['toolbar', 'family without version', [{ model: 'sonnet' }]],
    ['toolbar', 'all three pickers', [{ modeState: modes, modelState: models, effortState: efforts, model: 'default' }]],
    ['toolbar', 'current model is legacy: More models starts open', [{ modelState: { ...models, currentModelId: 'claude-opus-4-6' }, model: 'claude-opus-4-6' }]],
    ['toolbar', 'unknown current mode id → label is the id', [{ modeState: { ...modes, currentModeId: 'bypass' } }]],
    ['toolbar', 'unknown current model → modelLabel, else "Model"', [{ modelState: { ...models, currentModelId: 'claude-haiku-9-9' }, model: 'claude-haiku-9-9' }]],
    ['toolbar', 'unknown current model, no model → "Model"', [{ modelState: { ...models, currentModelId: 'x' } }]],
    ['toolbar', 'empty model list falls back to the pill', [{ modelState: { currentModelId: 'm', availableModels: [] }, model: 'claude-sonnet-4-5' }]],
    ['toolbar', 'effort: null or empty hides it; unknown current → "Effort"', [{ modeState: modes, effortState: { currentEffortId: 'max', availableEfforts: efforts.availableEfforts } }]],
    ['toolbar', 'empty efforts hide the picker', [{ modeState: modes, effortState: { currentEffortId: 'low', availableEfforts: [] } }]],
    ['pickerState', 'snapshot, optimistic mode, model confirm, effort, reset', [[
      { snapshot: { events: [], acpSessionId: 'a1', modeState: modes, model: 'default', modelState: models, effortState: efforts } },
      { local: ['mode', 'plan'] },
      { event: { type: 'acp_mode', modeState: { ...modes, currentModeId: 'acceptEdits' } } },
      { local: ['model', 'sonnet'] },
      { event: { type: 'acp_model', model: 'sonnet', modelState: { ...models, currentModelId: 'sonnet' } } },
      { event: { type: 'acp_effort', effortState: null } },
      { local: ['effort', 'low'] },
      { event: { type: 'acp_effort', effortState: efforts } },
      { event: { type: 'acp_model', model: 'opus[1m]' } },
      { event: { type: 'acp_reset', acpSessionId: 'a2' } },
    ]]],
    ['pickerState', 'no mode state: optimistic mode is a no-op; snapshot without pickers', [[
      { snapshot: { events: [], acpSessionId: null } },
      { local: ['mode', 'plan'] },
      { local: ['model', 'x'] },
      { snapshot: { events: [], acpSessionId: null, model: 'claude-opus-4-6' } },
    ]]],
  ],
};

const bmItems = [
  { kind: 'user', id: 'u1', text: '## Please **fix** the `login` bug\n\nand   add tests' },
  { kind: 'assistant', id: 'a1', text: '' },
  { kind: 'assistant', id: 'a2', text: 'x'.repeat(30) + ' ' + 'y'.repeat(50) },
  { kind: 'thought', id: 't1', text: 'hmm' },
  { kind: 'tool', id: 'k1', title: 'Read `src/main.rs`' },
  { kind: 'tool', id: 'k2', title: '' },
  { kind: 'plan', id: 'p1' },
  { kind: 'permission', id: 'q1' },
  { kind: 'elicitation', id: 'e1' },
  { kind: 'notice', id: 'n1', text: 'Switched to Opus' },
  { kind: 'interrupted', id: 'i1' },
  { kind: 'error', id: 'r1', message: '' },
  { kind: 'user', id: 'u2', text: '   ' },
  { kind: 'error', id: 'r2', message: 'Failed to set model: *boom*' },
];
const bm = (itemId, label, offset = 0, createdAt = NOW) => ({ itemId, offset, label, createdAt });
const bmOrder = ['u1', 'a2', 'k1', 'n1', 'r2'];
const bookmarkCases = {
  description: 'Reading bookmarks (CHAT-020): bookmarkLabel / visibleBookmarks / readingSpot / previousBookmark are inline in AcpThread.tsx (tests/unit/bookmarks.mjs); store drives the real acp/bookmarks-store.ts (persisted as agent-studio.bookmarks).',
  cases: [
    ['bookmarkLabel', 'every item kind', [bmItems]],
    ['visibleBookmarks', 'missing items and changed labels are hidden; clipped labels match by prefix', [[
      bm('u1', 'Please fix the login bug and add tests'),
      bm('gone', 'whatever'),
      bm('a2', `${'x'.repeat(30)} ${'y'.repeat(38)}…`),
      bm('k1', 'Read something else'),
      bm('n1', 'Switched'),
    ], bmItems]],
    ['readingSpot', 'first row reaching 24 px below the top', [[{ id: 'a', top: -300, bottom: -10 }, { id: 'b', top: -10, bottom: 20 }, { id: 'c', top: 20, bottom: 400 }], 0]],
    ['readingSpot', 'offset into a tall row', [[{ id: 'a', top: -120.4, bottom: 300 }], 0]],
    ['readingSpot', 'row starting below the top: offset 0', [[{ id: 'a', top: 30, bottom: 90 }], 0]],
    ['readingSpot', 'nothing', [[], 0]],
    ['previousBookmark', 'nearest above the reading spot', [[bm('u1', 'a'), bm('k1', 'b'), bm('r2', 'c')], bmOrder, { itemId: 'n1', offset: 0 }]],
    ['previousBookmark', 'same item, more than 4 px above', [[bm('u1', 'a'), bm('k1', 'b', 10)], bmOrder, { itemId: 'k1', offset: 20 }]],
    ['previousBookmark', 'same item within 4 px is not "above"', [[bm('u1', 'a'), bm('k1', 'b', 10)], bmOrder, { itemId: 'k1', offset: 13 }]],
    ['previousBookmark', 'above the first: wrap to the last', [[bm('k1', 'b'), bm('r2', 'c')], bmOrder, { itemId: 'u1', offset: 0 }]],
    ['previousBookmark', 'no spot: the last', [[bm('u1', 'a'), bm('k1', 'b')], bmOrder, null]],
    ['previousBookmark', 'none', [[], bmOrder, null]],
    ['store', 'add keeps thread order, re-add moves, remove, prune', [[
      ['add', 's1', bm('k1', 'b', 5, NOW), bmOrder],
      ['add', 's1', bm('u1', 'a', 0, NOW + 1), bmOrder],
      ['add', 's2', bm('r2', 'c', 0, NOW + 2), bmOrder],
      ['add', 's1', bm('k1', 'b', 40, NOW + 3), bmOrder],
      ['remove', 's1', 'u1'],
      ['remove', 's2', 'r2'],
      ['add', 's3', bm('n1', 'd', 0, NOW + 4), bmOrder],
      ['prune', ['s1']],
    ]]],
  ],
};

const nsInput = {
  workspaces: [{ id: 'w1', name: 'agent-studio', rootPath: '/u/agent-studio/', host: null }],
  projects: [
    { cwd: '/u/agent-studio', name: 'agent-studio', conversations: [] },
    { cwd: '/u/blog', name: 'blog', conversations: [] },
    { cwd: '/srv/api', name: 'api', host: 'me@vm1', conversations: [] },
  ],
  sessions: [
    meta('s1', { cwd: '/u/blog' }),
    meta('s2', { cwd: '/u/scratch/notes' }),
    meta('s3', { cwd: '/srv/api/', host: 'me@vm1' }),
    meta('s4', { cwd: '/srv/worker', host: 'me@vm1' }),
    meta('s5', { cwd: '/u/scratch/notes/' }),
  ],
  remoteHosts: ['me@vm1'],
};
const newSessionCases = {
  description: 'New Session picker targets (SESS-001/002): inline in CommandPalette.tsx, transcribed in tests/unit/new-session.mjs (open folders, then discovered projects, then live-session folders, deduped by host + normRoot(path); "Browse folder…" per host; optional host scope). `action` stands for each row\'s run().',
  cases: [
    ['newSessionTargets', 'all sources, deduped, browse rows last', [nsInput]],
    ['newSessionTargets', 'scoped to the local machine', [{ ...nsInput, scope: { host: null } }]],
    ['newSessionTargets', 'scoped to a remote host', [{ ...nsInput, scope: { host: 'me@vm1' } }]],
    ['newSessionTargets', 'nothing known: just Browse (local)', [{}]],
    ['rankTargets', 'empty query keeps the order', ['', nsInput]],
    ['rankTargets', 'label hits first (highlighted), then path/host hits', ['api', nsInput]],
    ['rankTargets', 'host name finds remote rows', ['vm1', nsInput]],
    ['rankTargets', 'path segment', ['scratch', nsInput]],
    ['rankTargets', 'no match', ['zzz', nsInput]],
    ['keepsPaletteOpen', 'navigation vs leaf rows', [['new-session', 'browse:local', 'browse:me@vm1', 'proj:local:/u/blog', 'ws:w1']]],
  ],
};

// ── roster, running strip, characters (P2-M1) ────────────────────────────────
const rChars = {
  characters: [
    { id: 'c-mia', name: 'Mia', role: 'Release', look: 'fox', agent: { id: 'mia', host: null } },
    { id: 'c-bo', name: 'Bo Builder', role: '', look: 'bear', agent: { id: 'bo', host: null } },
    { id: 'c-cy', name: 'Cy', role: 'Docs', look: 'otter', agent: { id: 'cy', host: 'me@vm1' } },
    { id: 'c-dot', name: 'Dot', role: '', look: 'duck' },
    { id: 'c-unused', name: '', role: '', look: 'cow' },
  ],
  assignments: { 'mia-front': 'c-mia', 'mia-t1': 'c-mia', 'mia-t2': 'c-mia', 'mia-t3': 'c-mia', 'bo-front': 'c-bo', 'bo-t1': 'c-bo', dotted: 'c-dot' },
};
const loopSoon = { loop: { at: NOW + 5 * MIN, reason: 'watch CI' }, crons: [] };
const rSessions = [
  meta('mia-front', { name: 'Mia', agentId: 'mia', claudeStatus: 'waiting', createdAt: t(30), lastAttachedAt: t(1) }),
  meta('mia-t1', { name: 'Mia · Fix the build #42', agentId: 'mia', agentTask: 'k1', claudeStatus: 'waiting', createdAt: t(3) }),
  meta('mia-t2', { name: 'Mia - Release notes', agentId: 'mia', agentTask: 'k2', claudeStatus: 'idle', createdAt: t(4) }),
  meta('mia-t3', { name: 'Mia: tidy', agentId: 'mia', agentTask: 'k3', status: 'exited', createdAt: t(5) }),
  meta('bo-front', { name: 'Bo Builder', agentId: 'bo', claudeStatus: 'working', createdAt: t(20), lastAttachedAt: t(2) }),
  meta('bo-t1', { name: 'Bo Builder · Port the roster', agentId: 'bo', agentTask: 'k4', claudeStatus: 'working', createdAt: t(1.5) }),
  meta('dotted', { name: 'Sửa lỗi đăng nhập', claudeStatus: 'idle', createdAt: t(8), host: 'me@vm1', cwd: '/home/me/app/' }),
  meta('plain-x', { name: 'exited one', status: 'exited', createdAt: t(6) }),
  meta('sched', { name: 'nightly', claudeStatus: 'idle', schedule: loopSoon, createdAt: t(7) }),
  meta('snz', { name: 'snoozed prompt', claudeStatus: 'waiting', createdAt: t(9) }),
  meta('done-plain', { name: 'finished while away', claudeStatus: 'idle', createdAt: t(10) }),
  ...Array.from({ length: 13 }, (_, i) =>
    meta(`old${i}`, { name: `old session ${i}`, claudeStatus: 'idle', status: i % 4 === 0 ? 'suspended' : 'running', createdAt: t(11 + i * 5) })),
];
const rAttention = { done: { 'mia-t2': NOW - HOUR, 'done-plain': NOW - 2 * HOUR }, seenExited: {}, snoozed: { snz: true } };
const rosterCases = {
  description: 'The roster (SessionRoster.tsx: useActiveSessions, statusOf, rows, sections), the running strip (RunningBar.tsx: reasonOf, cards, lanes; RunningBar.css: Recent cards by width), the roster toggle (TitleBar.tsx ActiveBarToggle), clampRosterWidth (App.tsx) and characterTitle (CharacterAvatar.tsx). Inline logic transcribed in tests/unit/roster.mjs; the modules it calls are the real ones. chars = { characters, assignments } as the characters store holds them. Cases with `now` pin the clock.',
  cases: [
    ['activeSessions', 'lanes in list order; snoozed skipped; task waiting counts, task done does not', [rSessions, rAttention, null]],
    ['activeSessions', 'the excluded (on-screen) session left out', [rSessions, rAttention, 'mia-front']],
    ['statusOf', 'waiting', [meta('a', { claudeStatus: 'waiting' }), false, true]],
    ['statusOf', 'exited', [meta('a', { status: 'exited' }), false, true]],
    ['statusOf', 'done', [meta('a', { claudeStatus: 'idle' }), true, true]],
    ['statusOf', 'scheduled', [meta('a', { claudeStatus: 'idle', schedule: loopSoon }), false, true], NOW],
    ['statusOf', 'scheduled but working → running', [meta('a', { claudeStatus: 'working', schedule: loopSoon }), false, true], NOW],
    ['statusOf', 'running', [meta('a', { claudeStatus: 'working' }), false, true]],
    ['statusOf', 'inactive done → quiet marker', [meta('a'), true, false]],
    ['statusOf', 'inactive idle', [meta('a', { lastAttachedAt: iso(NOW - 5 * MIN) }), false, false], NOW],
    ['statusOf', 'inactive suspended', [meta('a', { status: 'suspended', createdAt: iso(NOW - 2 * HOUR) }), false, false], NOW],
    ['statusOf', 'inactive, unparseable time', [meta('a', { createdAt: 'nope' }), false, false], NOW],
    ['rosterModel', 'every section', [rSessions, rAttention, rChars, 'mia-front'], NOW],
    ['rosterModel', 'nothing active → empty note; agent rows for agents without a front chat', [[meta('p', { createdAt: t(1) })], { done: {}, seenExited: {}, snoozed: {} }, rChars, null], NOW],
    ['rosterModel', 'no characters', [rSessions.slice(6, 12), rAttention, { characters: [], assignments: {} }, 'sched'], NOW],
    ['reasonOf', 'waiting', [meta('a', { claudeStatus: 'waiting' }), true]],
    ['reasonOf', 'exited', [meta('a', { status: 'exited' }), false]],
    ['reasonOf', 'done', [meta('a'), true]],
    ['reasonOf', 'other', [meta('a'), false]],
    ['runningBar', 'needs, running and recent; tasks left out of needs', [rSessions, rAttention, rChars, { old3: NOW - 30 * MIN, 'bo-front': NOW - MIN, dotted: NOW - 3 * MIN }, 'mia-front', false], NOW],
    ['runningBar', 'only recent → quiet tone; never-viewed fill by activity', [rSessions.slice(10), A0, rChars, { old5: NOW - 10_000 }, 'old0', false], NOW],
    ['runningBar', 'on the board: needs only, no recent', [rSessions, rAttention, rChars, { old3: NOW }, null, true], NOW],
    ['runningBar', 'on the board with nothing needing you → hidden', [rSessions.slice(4, 6), A0, rChars, {}, null, true], NOW],
    ['runningBar', 'nothing at all → hidden', [[], A0, rChars, {}, null, false], NOW],
    ['recentCardsShown', 'width thresholds 432 / 306 / 180, capped by count', [[[500, 3], [432, 3], [431, 3], [306, 3], [305, 3], [180, 3], [179, 3], [500, 1], [0, 0]]]],
    ['rosterToggle', 'visible: no badge', [rSessions, rAttention, 'mia-front', true]],
    ['rosterToggle', 'hidden: badge counts the others', [rSessions, rAttention, 'mia-front', false]],
    ['rosterToggle', 'hidden: one needs you', [[meta('a', { claudeStatus: 'waiting' }), meta('b')], A0, 'b', false]],
    ['rosterToggle', 'hidden: none', [[meta('a')], A0, null, false]],
    ['clampRosterWidth', 'min 160, max a third of the window', [[[220, 1200], [100, 1200], [500, 1200], [500, 300], [233.6, 1200]]]],
    ['characterTitle', 'generic, named + role, unnamed', [[{ id: 'generic', name: '', role: '', look: 'owl' }, { id: 'c1', name: 'Mia', role: ' Release ', look: 'fox' }, { id: 'c2', name: ' ', role: '', look: 'cow' }]]],
  ],
};
// ── board, pins, unread, palette, switcher (P2-M4) ──────────────────────────
const bSessions = [
  ...rSessions,
  meta('ctl', { name: 'Controller – điều phối ⌘', claudeStatus: 'idle', controller: true, createdAt: t(0.5) }),
  meta('vm-run', { name: 'deploy on vm 🚀', claudeStatus: 'working', host: 'me@vm1', cwd: '/srv/api', createdAt: t(2) }),
  meta('vm2-idle', { name: 'logs', claudeStatus: 'idle', host: 'ops@alpha', cwd: '/var/log', createdAt: t(12) }),
];
const bCaptures = {
  'old1': [{ patternId: 'gh-pr', kind: 'pr', id: '4002', label: '#4002', url: 'https://github.com/o/r/pull/4002' }],
  'old2': [{ patternId: 'gh-pr', kind: 'pr', id: '4102', label: '#4102', url: 'https://github.com/o/r/pull/4102' }, { patternId: 'jira', kind: 'ticket', id: 'WOLF-45', label: 'WOLF-45', url: 'https://x/WOLF-45' }],
};
const bInput = (extra = {}) => ({
  sessions: bSessions,
  attention: rAttention,
  chars: rChars,
  pinned: { 'mia-front': true, ctl: true, 'vm-run': true, 'gone-remote': true, 'gone-local': true, 'off-host': true },
  pinnedMeta: {
    'vm-run': { name: 'deploy on vm 🚀', cwd: '/srv/api', host: 'me@vm1' },
    'gone-remote': { name: 'Phiên cũ – máy chủ', cwd: '/srv/old', host: 'ops@beta' },
    'off-host': { name: 'unknown host pin', cwd: '/x', host: 'nobody@nowhere' },
    'gone-local': { name: 'gone local', cwd: '/w', host: null },
  },
  unread: { old3: true, 'mia-front': true },
  remoteHosts: ['ops@beta', 'me@vm1', 'ops@alpha'],
  engineStatus: { 'ssh:me@vm1': 'connected', 'ssh:ops@beta': 'lost', 'ssh:ops@alpha': 'reconnecting' },
  filter: 'all',
  query: '',
  captures: bCaptures,
  current: 'mia-front',
  busy: { old0: 'restarting' },
  ...extra,
});
const boardCases = {
  description: 'The sessions board (SessionsBoard.tsx: countsLabel, cardStatus, pinStatus, byUrgency, the columns / pins / offline pins memo, BoardCard / PinTile texts, BoardColumn idle collapse, empty text and host menu, PinnedStrip fit, BoardFilters), the activity bar board button tooltip (ActivityBar.tsx), the rememberPinned effect (App.tsx) and the view-prefs store itself (togglePin, toggleUnread, rememberPinned, pruneSessions). Inline logic transcribed in tests/unit/board.mjs. input = { sessions, attention, chars, pinned, pinnedMeta, unread, remoteHosts, engineStatus, filter, query, captures, current, busy }. Tags are dropped from the rewrite (PLAN D21, 2026-12-29): no tag on cards, no search by tag name, the view-prefs ops leave sessionTag out.',
  cases: [
    ['countsLabel', 'non-zero lanes, running first; none', [[{ needs: 1, running: 1, scheduled: 0, idle: 5 }, { needs: 0, running: 0, scheduled: 2, idle: 0 }, { needs: 0, running: 0, scheduled: 0, idle: 0 }]]],
    ['boardModel', 'all: host columns, ordering, cards, pins, offline pins', [bInput()], NOW],
    ['boardModel', 'Active only', [bInput({ filter: 'active' })], NOW],
    ['boardModel', 'Needs me (snoozed left out; offline pins hidden)', [bInput({ filter: 'needs' })], NOW],
    ['boardModel', 'search by PR number', [bInput({ query: ' 4002 ' })], NOW],
    ['boardModel', 'search by host label (cards and offline pins)', [bInput({ query: 'beta' })], NOW],
    ['boardModel', 'search by folder fragment, Vietnamese title', [bInput({ query: 'đăng' })], NOW],
    ['boardModel', 'search with no matches', [bInput({ query: 'zzzz' })], NOW],
    ['boardModel', 'no sessions, no hosts, no pins', [bInput({ sessions: [], remoteHosts: [], pinned: {}, pinnedMeta: {}, engineStatus: {} })], NOW],
    ['idleSplit', 'cap 5, floor 3, searching / show all', [[[0, 8, false, false], [1, 8, false, false], [3, 8, false, false], [1, 8, false, true], [1, 8, true, false], [1, 3, false, true], [0, 0, false, false], [6, 2, false, false]]]],
    ['pinsLimit', 'tiles of 212 + 8 gap, "+N more" 98', [[[1000, 3, false], [1000, 5, false], [1000, 4, false], [1000, 5, true], [100, 3, false], [0, 0, false], [652, 3, false], [651, 3, false]]]],
    ['fitCount', 'all fit; some fit with "+N"; none fit; empty', [[[[40, 50, 60], 4, 28, 200], [[40, 50, 60], 4, 28, 158], [[40, 50, 60], 4, 28, 157], [[40, 50, 60], 4, 28, 120], [[40, 50, 60], 4, 28, 30], [[], 4, 28, 10], [[80], 4, 28, 79.5]]]],
    ['boardFilters', 'live counts', [bSessions, rAttention]],
    ['boardFilters', 'nothing active → no counts', [[meta('a')], A0]],
    ['boardButtonTitle', 'open / closed, 0 / 1 / 3', [[[false, 0], [true, 0], [false, 1], [true, 3]]]],
    ['pinnedMetas', 'pinned live sessions only', [bSessions, { 'vm-run': true, ctl: true, nope: true }]],
    ['viewPrefsOps', 'pin / unpin drops the cache; unread toggles; prune keeps live', [
      { pinnedSessions: { a: true }, pinnedMeta: { a: { name: 'A', cwd: '/a', host: null } }, unreadSessions: {}, lastViewed: { a: 1, z: 2 } },
      [['togglePin', 'b'], ['rememberPinned', [{ id: 'b', name: 'Bé – ⌘', cwd: '/b', host: 'me@vm1' }]], ['togglePin', 'a'], ['toggleUnread', 'b'], ['toggleUnread', 'c'], ['toggleUnread', 'c'], ['pruneSessions', ['b', 'a']]],
    ]],
    ['viewPrefsOps', 'rememberPinned: unchanged metadata is a no-op; prune drops gone pins and their cache', [
      { pinnedSessions: { a: true, g: true }, pinnedMeta: { a: { name: 'A', cwd: '/a', host: null }, g: { name: 'G', cwd: '/g', host: 'x@y' } }, unreadSessions: { g: true } },
      [['rememberPinned', [{ id: 'a', name: 'A', cwd: '/a', host: null }]], ['rememberPinned', [{ id: 'a', name: 'A2', cwd: '/a', host: null }]], ['pruneSessions', ['a']]],
    ]],
  ],
};
const nCmds = [
  { key: 'new-session', icon: 'add', label: 'New Session', detail: 'Create a Claude Code session' },
  { key: 'goto-session', icon: 'robot', label: 'Go to Session', detail: 'Jump to an open session (Ctrl/Cmd+E)' },
  { key: 'open-board', icon: 'editor-layout', label: 'Open Sessions Board', detail: 'Every host and session side by side (Ctrl/Cmd+Space)' },
];
const nSessions = [
  meta('s1', { name: 'Fix login', cwd: '/w/app', lastAttachedAt: t(2) }),
  meta('s2', { name: 'Release notes ✅ 🚀 tidy', cwd: '/w/docs', createdAt: t(1) }),
  meta('s3', { name: 'Sửa lỗi đăng nhập', cwd: '/srv/api', host: 'me@vm1', createdAt: t(5) }),
  meta('s4', { name: 'café / naïve / Zürich', cwd: '/w/intl', createdAt: t(3) }),
  meta('s5', { name: 'login page', cwd: '/w/web', createdAt: t(4) }),
  meta('s6', { name: 'review', cwd: '/w/web', createdAt: t(6) }),
];
const nCaptures = {
  s5: [{ patternId: 'gh-pr', kind: 'pr', id: '4002', label: '#4002', url: 'u1' }],
  s6: [{ patternId: 'gh-pr', kind: 'pr', id: '40021', label: '#40021', url: 'u2' }, { patternId: 'jira', kind: 'ticket', id: 'WOLF-45', label: 'WOLF-45', url: 'u3' }],
};
const navigationCases = {
  description: 'The command palette (CommandPalette.tsx: commands, results ranking, choose, Escape / Backspace, placeholder and crumb) and the session switcher (SessionSwitcher.tsx: most recently active first, captures then title then project/host, status texts). Inline logic transcribed in tests/unit/navigation.mjs; fuzzyMatch and session-format are the real modules. Positions are code-point indices (JS UTF-16 offsets mapped).',
  cases: [
    ['paletteCommands', 'with sessions', [true]],
    ['paletteCommands', 'without sessions: no Go to Session', [false]],
    ['rankPalette', 'empty query keeps the order', ['', nCmds]],
    ['rankPalette', '"board" → Open Sessions Board', ['board', nCmds]],
    ['rankPalette', '"sess" → label hits, shorter label first on ties', ['sess', nCmds]],
    ['rankPalette', 'detail-only hit ranks below label hits, no highlight', ['claude', nCmds]],
    ['rankPalette', 'no match', ['zzzz', nCmds]],
    ['keepsOpen', 'navigation vs leaf rows', [['new-session', 'goto-session', 'open-board', 'browse:local', 'browse:me@vm1']]],
    ['paletteKey', 'Escape / Backspace per step', [[['commands', 'Escape', ''], ['targets', 'Escape', 'x'], ['targets', 'Backspace', ''], ['targets', 'Backspace', 'a'], ['commands', 'Backspace', ''], ['targets', 'Enter', '']]]],
    ['paletteChrome', 'placeholder and crumb', [[['commands', null], ['targets', null], ['targets', { host: null }], ['targets', { host: 'me@vm1' }]]]],
    ['switcher', 'empty query: most recently active first', [nSessions, nCaptures, '']],
    ['switcher', 'exact capture first, then partial, then title', [nSessions, nCaptures, '4002']],
    ['switcher', '"#4002" exact label', [nSessions, nCaptures, '#4002']],
    ['switcher', 'ticket id, case-insensitive', [nSessions, nCaptures, 'wolf-45']],
    ['switcher', 'title fuzzy hits rank above project / host hits', [nSessions, nCaptures, 'login']],
    ['switcher', 'project folder only', [nSessions, nCaptures, 'docs']],
    ['switcher', 'host only', [nSessions, nCaptures, 'vm1']],
    ['switcher', 'after an emoji: code-point positions', [nSessions, nCaptures, 'tidy']],
    ['switcher', 'a title with "/" ranks by its last segment (fuzzyMatch basename rule)', [nSessions, nCaptures, 'zür']],
    ['switcher', 'Vietnamese', [nSessions, nCaptures, 'đăng']],
    ['switcher', 'no matching sessions', [nSessions, nCaptures, 'qqqq']],
    ['switcher', 'no open sessions', [[], {}, '']],
  ],
};
const charactersCases = {
  description: 'Characters (src/renderer/src/characters-store.ts, characters/animals.ts): toAnimal maps any stored look to one of the 54 animals (an animal id as is; a 3D look {body, head} and anything else by FNV-1a over UTF-16 code units of "body|head" / JSON.stringify(look)); characterLabel; the persisted store { state: { characters, assignments }, version } migrated to version 3 by the store itself (accent dropped, looks mapped); adoptAgentSessions gives an agent session without a character its agent\'s character (matched by agent id and host).',
  cases: [
    ['toAnimal', 'animals, 3D looks, other values', [['owl', 'polar-bear', { body: 'character-a', head: 'head-b' }, { body: 'x', head: 'y' }, { body: 1, head: null }, 'unicorn', 'tiếng ⌘', 42, null, { look: 'odd' }, ['fox']]]],
    ['characterLabel', 'named, generic, unnamed', [[{ id: 'c', name: ' Mia ', role: '' }, { id: 'generic', name: '', role: '' }, { id: 'c2', name: '', role: '' }]]],
    ['migrate', 'v1: 3D looks and accent colours', [{ state: { characters: [{ id: 'c1', name: 'Mia', role: 'Release', look: { body: 'character-a', head: 'head-b' }, accent: '#f00', agent: { id: 'mia', host: null } }, { id: 'c2', name: 'Bo', role: '', look: 'fox' }], assignments: { s1: 'c1' } }, version: 1 }]],
    ['migrate', 'v2: accent dropped, animal kept', [{ state: { characters: [{ id: 'c1', name: 'Mia', role: '', look: 'panda', accent: 'blue' }], assignments: {} }, version: 2 }]],
    ['migrate', 'v3 as is', [{ state: { characters: [{ id: 'c1', name: 'Mia', role: '', look: 'panda' }], assignments: { s: 'c1' } }, version: 3 }]],
    ['adoptAgentSessions', 'by agent id and host; assigned sessions untouched; no character → none', [
      { characters: [{ id: 'c-mia', name: 'Mia', role: '', look: 'fox', agent: { id: 'mia', host: null } }, { id: 'c-mia-vm', name: 'Mia', role: '', look: 'fox', agent: { id: 'mia', host: 'me@vm1' } }], assignments: { s0: 'c-other' } },
      [{ id: 's0', agentId: 'mia' }, { id: 's1', agentId: 'mia' }, { id: 's2', agentId: 'mia', host: 'me@vm1' }, { id: 's3', agentId: 'ghost' }, { id: 's4' }],
    ]],
    ['storeOps', 'CHAR-004: new, edit, duplicate ("Mia 2"), delete reverts its sessions', [
      { characters: [{ id: 'c-bo', name: 'Bo', role: '', look: 'bear' }], assignments: { s9: 'c-bo' } },
      [['add'], ['update', 'new-1', { name: 'Mia', role: 'Release', look: 'panda' }], ['assign', 's1', 'new-1'], ['assign', 's2', 'new-1'], ['duplicate', 'new-1'], ['remove', 'new-1']],
    ]],
    ['storeOps', 'CHAR-003: New character… (random face, assigned), then Generic', [
      { characters: [], assignments: {} },
      [['add'], ['assign', 's1', 'new-1'], ['assign', 's2', 'new-1'], ['assign', 's1', null]],
    ]],
    ['storeOps', 'duplicate a nameless character → nameless copy', [
      { characters: [{ id: 'c1', name: '', role: 'x', look: 'cow' }], assignments: {} },
      [['duplicate', 'c1']],
    ]],
    ['storeOps', 'AGENT-001 creates a character linked to the agent; AGENT-005 removes it (by agent id and host)', [
      { characters: [{ id: 'c-vm', name: 'Mia', role: '', look: 'fox', agent: { id: 'mia-1', host: 'me@vm1' } }], assignments: { s0: 'c-vm' } },
      [['add', { name: 'Mia', role: 'Release', look: 'panda', agent: { id: 'mia-1', host: null } }], ['assign', 'front', 'new-1'], ['assign', 'task', 'new-1'], ['removeAgent', 'mia-1', null]],
    ]],
  ],
};

const AGENT = { id: 'mia-x1', name: 'Mia', role: 'Release', home: '/Users/me/.agent-studio/agents/mia-x1', createdAt: '2026-12-01T00:00:00Z', frontSid: 's1', setupDone: true, allowedFolders: ['/Users/me/proj'], allowGh: false, accountId: null, openTasks: 2 };
const agentsCases = {
  description: 'Agent dialogs, account picker, characters dialog and menus — inline TSX logic transcribed in tests/unit/agents.mjs (AgentSettingsDialog.tsx, NewAgentDialog.tsx, AccountPicker.tsx, CharactersDialog.tsx, session-actions.tsx, ActivityBar.tsx, Dialogs.tsx); hostLabel and characterLabel are the real ones. host null = this computer. sessionMenu returns every Electron item; the Rust app checks the ones its milestone has.',
  cases: [
    ['addFolder', 'trim and trailing slashes', [['/a'], '  /home/me/project/// ']],
    ['addFolder', 'duplicate ignored', [['/home/me/project'], '/home/me/project/']],
    ['addFolder', 'empty and "/" ignored', [['/a'], ' / ']],
    ['addFolder', 'non-ASCII path', [[], '/Users/me/Dự án ⌘/']],
    ['settingsChanged', 'unchanged', [AGENT, { folders: ['/Users/me/proj'], allowGh: false, accountId: null }]],
    ['settingsChanged', 'a folder added', [AGENT, { folders: ['/Users/me/proj', '/tmp/x'], allowGh: false, accountId: null }]],
    ['settingsChanged', 'folder order matters', [{ ...AGENT, allowedFolders: ['/a', '/b'] }, { folders: ['/b', '/a'], allowGh: false, accountId: null }]],
    ['settingsChanged', 'gh ticked', [AGENT, { folders: ['/Users/me/proj'], allowGh: true, accountId: null }]],
    ['settingsChanged', 'account picked', [AGENT, { folders: ['/Users/me/proj'], allowGh: false, accountId: 'work-1a2b' }]],
    ['settingsChanged', 'older engine: fields missing', [{ id: 'a', name: 'A', home: '/h' }, { folders: [], allowGh: false, accountId: null }]],
    ['settingsChanged', 'no agent', [null, { folders: [], allowGh: false, accountId: null }]],
    ['settingsTexts', 'local, unchanged', [AGENT, null, false]],
    ['settingsTexts', 'remote, changed', [AGENT, 'me@agent-vm1', true]],
    ['settingsTexts', 'not found', [null, 'me@agent-vm1', false]],
    ['trashOf', 'homes', [['/Users/me/.agent-studio/agents/mia-x1', '/home/me/.agent-studio/agents/bo-2/', 'C:\\Users\\me\\.agent-studio\\agents\\x']]],
    ['deleteTexts', 'local with 2 open tasks', [AGENT, null, false]],
    ['deleteTexts', 'remote with 1 open task', [{ ...AGENT, openTasks: 1 }, 'me@agent-vm1', false]],
    ['deleteTexts', 'no open tasks (older engine)', [{ ...AGENT, openTasks: undefined }, null, false]],
    ['deleteTexts', 'gone from its host', [null, 'me@agent-vm1', true]],
    ['deleteTexts', 'gone (local)', [null, null, true]],
    ['ipcError', 'wrapped and plain', [["Error invoking remote method 'agents:update': Error: /tmp is too broad: pick a project folder.", "Error invoking remote method 'agents:create': An agent needs a name.", 'Unknown agent x']]],
    ['newAgent', 'empty name', [{ name: '  ', role: '', host: '', folders: [], allowGh: false, accountId: null, look: 'fox', busy: false }]],
    ['newAgent', 'local, role trimmed', [{ name: ' Ticket Assistant ', role: ' works tickets ', host: '', folders: ['/p'], allowGh: true, accountId: 'work-1', look: 'fox', busy: false }]],
    ['newAgent', 'remote, creating', [{ name: 'Mia', role: '', host: 'me@vm1', folders: [], allowGh: false, accountId: null, look: 'panda', busy: true }]],
    ['accountPicker', 'no accounts', [[], null, null]],
    ['accountPicker', 'signed in / not / no email; one selected', [[{ id: 'w', name: 'Work', configDir: '/c/w', createdAt: '', loggedIn: true, email: 'me@work.example' }, { id: 'p', name: 'Personal', configDir: '/c/p', createdAt: '', loggedIn: false }, { id: 'n', name: 'NoMail', configDir: '/c/n', createdAt: '', loggedIn: true, email: null }], 'p', null]],
    ['accountPicker', 'signed in without email', [[{ id: 'n', name: 'NoMail', configDir: '/c/n', createdAt: '', loggedIn: true }], 'n', 'me@vm1']],
    ['accountPicker', 'saved account missing', [[{ id: 'w', name: 'Work', configDir: '/c/w', createdAt: '', loggedIn: true, email: 'a@b' }], 'gone-1', null]],
    ['accountPicker', 'saved account missing, empty list (older engine)', [[], 'gone-1', 'me@vm1']],
    ['charactersDialog', 'generic selected', [{ characters: [{ id: 'c1', name: 'Mia', role: 'Release', look: 'fox' }, { id: 'c2', name: '', role: '', look: 'cow' }], assignments: { a: 'c1', b: 'c1' } }, 'generic']],
    ['charactersDialog', 'Mia: 2 sessions', [{ characters: [{ id: 'c1', name: 'Mia', role: 'Release', look: 'fox' }], assignments: { a: 'c1', b: 'c1' } }, 'c1']],
    ['charactersDialog', 'one session', [{ characters: [{ id: 'c1', name: 'Mia', role: '', look: 'fox' }], assignments: { a: 'c1' } }, 'c1']],
    ['charactersDialog', 'not assigned, nameless', [{ characters: [{ id: 'c2', name: '', role: '', look: 'cow' }], assignments: {} }, 'c2']],
    ['charactersDialog', 'unknown id → generic', [{ characters: [], assignments: {} }, 'nope']],
    ['characterMenu', 'characters, current checked', [[{ id: 'c1', name: 'Mia', role: ' Release ', look: 'fox' }, { id: 'c2', name: '', role: '', look: 'cow' }], 'c1']],
    ['characterMenu', 'no characters → Generic checked', [[], undefined]],
    ['sessionMenu', 'plain local session', [{ id: 's', name: 'x', cwd: '/p' }, {}]],
    ['sessionMenu', 'agent front chat, pinned, unread, busy', [{ id: 's', name: 'Mia', cwd: '/h', agentId: 'mia' }, { pinned: true, unread: true, busy: true }]],
    ['sessionMenu', 'agent task', [{ id: 's', name: 'Mia · Fix', cwd: '/h', agentId: 'mia', agentTask: 't1' }, {}]],
    ['sessionMenu', 'remote controller-less', [{ id: 's', name: 'x', cwd: '/p', host: 'me@vm1' }, {}]],
    ['sessionMenu', 'local controller', [{ id: 's', name: 'x', cwd: '/p', controller: true }, {}]],
    ['gearMenu', 'items', []],
    ['agentRowMenu', 'not-running agent', []],
    ['teamMenu', 'Team header …', []],
    ['about', 'with a version', ['0.6.6']],
    ['about', 'unknown version', [null]],
  ],
};

const electronExportCases = {
  description: 'The Electron app\'s export for the Rust app (src/renderer/src/electron-export.ts; docs/rewrite/ELECTRON-DATA.md): buildElectronExport(getItem, appVersion, now) over a localStorage map (a key not in the map is null), and exportKey (what decides a rewrite). The Rust import (app-rs/crates/core/src/electron_data.rs) reads every `expected` export.',
  cases: [
    ['buildElectronExport', 'every key set', [{
      'studio.colorTheme': 'dark-modern',
      'agent-studio.view-prefs': JSON.stringify({ state: { pinnedSessions: { s1: true }, unreadSessions: {}, sessionTag: { s1: 'bug' }, activeBarVisible: false, rosterWidth: 260, lastViewed: { s1: 1766880000000 } }, version: 2 }),
      'agent-studio.tags': JSON.stringify({ state: { tags: [{ id: 'bug', label: 'Bug', color: 'red' }] }, version: 1 }),
      'agent-studio.characters': JSON.stringify({ state: { characters: [{ id: 'c1', name: 'Mia', role: 'Release', look: 'panda', agent: { id: 'mia-x1', host: null } }, { id: 'c2', name: 'Bo', role: '', look: { body: 'character-a', head: 'head-b' } }], assignments: { s1: 'c1', s2: 'c2' } }, version: 2 }),
      'agent-studio.captures': JSON.stringify({ state: { patterns: [], captures: {} }, version: 0 }),
      'agent-studio.recent-commands': JSON.stringify({ state: { recent: ['review', 'compact'] }, version: 0 }),
      'agent-studio.bookmarks': JSON.stringify({ state: { bySession: { s1: [{ itemId: 'm-3', offset: 120, label: 'Here', createdAt: 1766870000000 }] } }, version: 1 }),
      'unrelated.key': 'not exported',
    }, '0.6.6', 1766880000000]],
    ['buildElectronExport', 'fresh profile: only the theme', [{ 'studio.colorTheme': 'light-modern' }, '', 0]],
    ['buildElectronExport', 'non-ASCII values kept as stored', [{ 'agent-studio.characters': JSON.stringify({ state: { characters: [{ id: 'c1', name: 'Tiếng Việt ⌘ 日本', role: '🚀', look: 'owl' }], assignments: {} }, version: 3 }) }, '0.6.6', 1766880000000]],
    ['exportKey', 'only the values count', [{ 'studio.colorTheme': 'dark-modern' }]],
  ],
};

const titleBarCases = {
  description: 'Title-bar session pill status (WIN-005; TitleBar.tsx sessionStatus, inline) with laneOf (needs-you.ts) for its dot, and the connection banner (CHAT-005; acp-ipc.ts backoff, App.tsx onEngineStatus, AcpThread.tsx banner). Transcribed in tests/unit/title-bar.mjs. Cases with `now` pin the clock.',
  cases: [
    ['sessionStatus', 'exited', [meta('a', { status: 'exited', claudeStatus: 'waiting' }), false]],
    ['sessionStatus', 'needs you', [meta('a', { claudeStatus: 'waiting' }), true]],
    ['sessionStatus', 'running', [meta('a', { claudeStatus: 'working' }), true]],
    ['sessionStatus', 'done', [meta('a', { claudeStatus: 'idle' }), true]],
    ['sessionStatus', 'scheduled', [meta('a', { claudeStatus: 'idle', schedule: sched }), false]],
    ['sessionStatus', 'idle · rel time', [meta('a', { claudeStatus: 'idle', lastAttachedAt: iso(NOW - 7 * MIN) }), false], NOW],
    ['sessionStatus', 'suspended · rel time', [meta('a', { status: 'suspended', createdAt: iso(NOW - 3 * DAY) }), false], NOW],
    ['sessionStatus', 'idle, unparseable time', [meta('a', { createdAt: 'nope' }), false], NOW],
    ['pillStatus', 'a running session action wins', [meta('a', { claudeStatus: 'working' }), false, 'restarting']],
    ['pillStatus', 'no action', [meta('a', { claudeStatus: 'working' }), false, null]],
    ['laneOf', 'waiting', [meta('a', { claudeStatus: 'waiting' }), false, false]],
    ['laneOf', 'done', [meta('a', { claudeStatus: 'idle' }), true, false]],
    ['laneOf', 'exited, not seen', [meta('a', { status: 'exited' }), false, false]],
    ['laneOf', 'exited, seen', [meta('a', { status: 'exited' }), false, true]],
    ['laneOf', 'agent task done is not needs-you', [meta('a', { agentId: 'x', agentTask: 't1', claudeStatus: 'idle' }), true, false]],
    ['laneOf', 'working', [meta('a', { claudeStatus: 'working' }), false, false]],
    ['laneOf', 'scheduled', [meta('a', { schedule: sched }), false, false]],
    ['laneOf', 'idle', [meta('a'), false, false]],
    ['engineStatus', 'pushes → status', [[{ connected: true }, { connected: false }, { connected: false, permanent: true }, { connected: true, permanent: true }]]],
    ['connectionBanner', 'status → banner', [['connected', 'reconnecting', 'lost']]],
    ['reconnectPlan', 'backoff before each of the 10 attempts', []],
  ],
};

// ── accounts, sign-in, usage (P2-M5) ─────────────────────────────────────────
const win = (utilization, inMs) => ({ utilization, resets_at: inMs == null ? undefined : iso(NOW + inMs) });
const usageOf = (five, seven, extra = {}) => ({ five_hour: five == null ? null : win(five, 3 * HOUR), seven_day: seven == null ? null : win(seven, 4 * DAY), ...extra });
const detailOf = (email, usage, subscriptionType = 'max') => ({ account: email == null ? null : { email, subscriptionType, authMethod: 'claude.ai' }, usage });
const LONG_VN = 'nguyễn.thị.thanh.hương@ví-dụ.example';
const accountsCases = {
  description:
    'Accounts, sign-in and usage (tests/unit/accounts.mjs: usage-store.ts, login-code.ts, and transcriptions of StatusBar.tsx, usage-warnings.ts, App.tsx usageTargets, AccountPicker.tsx LoginDialog / add field, acp-ipc.ts accounts errors). usageButton / usagePopover arg "unfetched" = undefined (never fetched), null = first fetch in flight. usageWarnings args: steps of [[usageKey, detail|null]] fed in order to one warned map; returns {toasts, warned} after each step. Rounding is JS Math.round (half up).',
  cases: [
    ['usageKey', 'local own login', [null, null]],
    ['usageKey', 'local account', [null, 'work-ab12']],
    ['usageKey', 'remote own login', ['me@box', null]],
    ['usageKey', 'remote account', ['me@box', 'work-ab12']],
    ['usageTargetOf', 'no session → fallback host, own login', [null, 'me@box']],
    ['usageTargetOf', 'session with an account', [{ id: 's', host: 'me@box', accountId: 'work-ab12' }, null]],
    ['usageTargetOf', 'local session, no account (fallback ignored)', [{ id: 's' }, 'me@box']],
    ['shortEmail', 'short stays', ['me@example.com', null]],
    ['shortEmail', 'exactly 24', ['abcdefghijkl@example.com', null]],
    ['shortEmail', 'long keeps the domain', ['averylongname@example.com', null]],
    ['shortEmail', 'non-ASCII local part and domain', [LONG_VN, null]],
    ['shortEmail', 'domain too long → cut from the end', ['ab@an-extremely-long-domain-name.example', null]],
    ['shortEmail', 'no @', ['a-very-long-login-name-without-domain', null]],
    ['shortEmail', 'custom max', ['averylongname@example.com', 18]],
    ['peakUtil', 'none', [null]],
    ['peakUtil', 'highest window', [usageOf(12, 80, { seven_day_opus: win(91.4, DAY) })]],
    ['peakWindowLabel', 'none', [{}]],
    ['peakWindowLabel', '7-day Opus at peak', [usageOf(12, 80, { seven_day_opus: win(91.4, DAY) })]],
    ['peakWindowLabel', 'tie keeps the first', [usageOf(50, 50)]],
    ['level', '74', [74]],
    ['level', '75', [75]],
    ['level', '89.9', [89.9]],
    ['level', '90', [90]],
    ['fmtResets', 'missing', [null], NOW],
    ['fmtResets', 'past → now', [iso(NOW - MIN)], NOW],
    ['fmtResets', 'minutes', [iso(NOW + 59 * MIN + 30_000)], NOW],
    ['fmtResets', 'hours', [iso(NOW + 3 * HOUR + 5 * MIN)], NOW],
    ['fmtResets', 'days', [iso(NOW + 6 * DAY + 23 * HOUR)], NOW],
    ['planLabel', 'max', ['max']],
    ['planLabel', 'pro', ['pro']],
    ['planLabel', 'none', [null]],
    ['usageButton', 'never fetched', ['unfetched']],
    ['usageButton', 'first fetch in flight', [null]],
    ['usageButton', 'no data (host unreachable)', [{ account: null, usage: null }]],
    ['usageButton', 'email only', [detailOf('me@example.com', null, 'pro')]],
    ['usageButton', 'numbers, green', [detailOf('me@example.com', usageOf(12.4, 30.5))]],
    ['usageButton', 'warn by an Opus window', [detailOf(LONG_VN, usageOf(10, 20, { seven_day_opus: win(76, DAY) }))]],
    ['usageButton', 'danger, 5h missing reads 0', [detailOf('me@example.com', usageOf(null, 95))]],
    ['usagePopover', 'no data', [{ account: { email: 'me@example.com' }, usage: null }]],
    ['usagePopover', 'all four windows, clamped, extra usage', [detailOf('me@example.com', usageOf(-3, 104.6, { seven_day_opus: win(75, 20 * MIN), seven_day_sonnet: win(90, -MIN), extra_usage: { is_enabled: true, monthly_limit: 50, used_credits: 12.5, utilization: 25, currency: 'USD', disabled_reason: null } }))], NOW],
    ['usagePopover', 'extra usage at 0 hidden', [detailOf('me@example.com', usageOf(5, 6, { extra_usage: { is_enabled: true, monthly_limit: 50, used_credits: 0, utilization: 0, currency: 'USD', disabled_reason: null } }))], NOW],
    ['usagePopover', 'never fetched', ['unfetched']],
    [
      'usageWarnings',
      'bands, once each, re-armed below; email only for accounts, host only for remotes',
      [[
        [['', detailOf('me@example.com', usageOf(49.4, 10))], ['me@box#work-ab12', detailOf('wörk@example.com', usageOf(10, 10))]],
        [['', detailOf('me@example.com', usageOf(49.6, 10))], ['me@box#work-ab12', detailOf('wörk@example.com', usageOf(10, 80))]],
        [['', detailOf('me@example.com', usageOf(60, 10))], ['me@box#work-ab12', null]],
        [['', detailOf('me@example.com', usageOf(80, 10))], ['#work-ab12', detailOf('local@example.com', usageOf(51, 0))]],
        [['', detailOf('me@example.com', usageOf(5, 10))]],
        [['', detailOf('me@example.com', usageOf(99, 10))], ['me@box', detailOf('remote@example.com', usageOf(null, null, { seven_day_sonnet: win(50, DAY) }))]],
      ]],
    ],
    ['pollTargets', 'local, remotes, each session account once', [['me@box', 'you@other'], [
      { id: 'a', accountId: 'work-ab12' },
      { id: 'b' },
      { id: 'c', host: 'me@box', accountId: 'work-ab12' },
      { id: 'd', accountId: 'work-ab12' },
      { id: 'e', host: 'me@box', accountId: null },
    ]]],
    ['pollTargets', 'nothing but the local login', [[], []]],
    ['loginDialog', 'local', [null, { id: 'work-ab12', name: 'Công việc – ⌘ 🚀', configDir: '/h/.agent-studio/accounts/work-ab12', createdAt: '', loggedIn: false }]],
    ['loginDialog', 'remote', ['me@box', { id: 'work-ab12', name: 'Work', configDir: '/home/me/.agent-studio/accounts/work-ab12', createdAt: '', loggedIn: true, email: 'me@example.com' }]],
    ['loginCodeState', 'empty, not started', ['', false, false]],
    ['loginCodeState', 'whole code, started', ['  abc#def \n', false, true]],
    ['loginCodeState', 'whole code, terminal not started', ['abc#def', false, false]],
    ['loginCodeState', 'no # warns (Send still enabled)', ['abcdef', false, true]],
    ['loginCodeState', 'two # warns', ['a#b#c', false, true]],
    ['loginCodeState', 'sent', ['', true, true]],
    ['loginCodeState', 'blank after send keeps "Sent."', ['   ', true, true]],
    ['loginCodeState', 'nbsp, BOM, tabs and paste markers dropped', ['\u001b[200~ ab\tc#d﻿ef\u001b[201~', false, true]],
    ['loginCodeState', 'non-ASCII kept', ['mã#tiếng-việt-✅', false, true]],
    ['addAccount', 'blank', ['   ']],
    ['addAccount', 'trimmed', ['  Công việc – ⌘ 🚀 ']],
    ['accountError', 'old engine', ['Unknown command: createAccount']],
    ['accountError', 'Electron wrapper', ["Error invoking remote method 'accounts:create': Error: An account needs a name."]],
    ['accountError', 'plain', ['Unknown account nope-0000']],
  ],
};

// ── theme (P2-M6) ────────────────────────────────────────────────────────────
const themeCases = {
  description: "Colour themes (THEME-001…003): src/renderer/src/theme/{resolve,tokens,index}.ts via tests/unit/theme.mjs. resolveThemeVariables(id) resolves every registered VS Code colour (monaco-editor's registry + theme/extra-colors.ts + theme/tag-colors.ts) for a built-in theme → { '--vscode-<id with . as ->': Color.toString() } (\"#rrggbb\" when opaque, else \"rgba(r, g, b, a)\" with a to ≤2 decimals). The registry and the themes the Rust app resolves are app-rs/crates/core/data/themes.json (written by the same generator). toMonacoRules(id): the theme's tokenColors mapped to Monaco token names (undefined fontStyle omitted). themeFor(stored): the theme a stored `studio.colorTheme` opens with (null = nothing stored → light-modern; unknown → the first theme). color([op, hex, arg, arg2]): one color.js operation, results as \"#rrggbb[aa]\" (formatHexA compact) — lighten/darken/transparent(factor), opaque(background), mix(other, ratio), lighter/darker(relative, factor) = getLighterColor/getDarkerColor, toString, isDarker(other), luminance (rounded to 6 places).",
  cases: [
    ['resolveThemeVariables', 'Light Modern', ['light-modern']],
    ['resolveThemeVariables', 'Dark Modern', ['dark-modern']],
    ['toMonacoRules', 'Light Modern', ['light-modern']],
    ['toMonacoRules', 'Dark Modern', ['dark-modern']],
    ['availableThemes', 'the picker lists both, light first', []],
    ['themeFor', 'nothing stored → light-modern', [null]],
    ['themeFor', 'empty string → light-modern', ['']],
    ['themeFor', 'dark-modern', ['dark-modern']],
    ['themeFor', 'light-modern', ['light-modern']],
    ['themeFor', 'unknown id → the first theme', ['solarized-dark']],
    ['themeFor', 'a label is not an id', ['Dark Modern']],
    ['themeFor', 'non-ASCII junk', ['chủ đề – ⌘ 🌙']],
    ['color', 'lighten', ['lighten', '#3794ff', 0.2]],
    ['color', 'lighten black stays black', ['lighten', '#000000', 0.5]],
    ['color', 'darken', ['darken', '#cccccc', 0.3]],
    ['color', 'darken with alpha', ['darken', '#0078d480', 0.1]],
    ['color', 'transparent', ['transparent', '#cccccc', 0.7]],
    ['color', 'transparent of a transparent', ['transparent', '#ffffff66', 0.5]],
    ['color', 'opaque over white', ['opaque', '#0078d433', '#ffffff']],
    ['color', 'opaque over a transparent background is unchanged', ['opaque', '#0078d433', '#ffffff80']],
    ['color', 'mix', ['mix', '#ff0000', '#0000ff', 0.25]],
    ['color', 'mix with alpha', ['mix', '#ff000080', '#00ff00', 0.6]],
    ['color', 'lighter', ['lighter', '#1f1f1f', '#3c3c3c', 0.4]],
    ['color', 'lighter already lighter', ['lighter', '#ffffff', '#3c3c3c', 0.4]],
    ['color', 'darker already darker', ['darker', '#cccccc', '#f8f8f8', 0.4]],
    ['color', 'darker', ['darker', '#f8f8f8', '#cccccc', 0.4]],
    ['color', 'toString opaque', ['toString', '#ABCDEF']],
    ['color', 'toString alpha', ['toString', '#11223380']],
    ['color', 'toString short hex', ['toString', '#abc']],
    ['color', 'toString short hex with alpha', ['toString', '#abc8']],
    ['color', 'invalid hex → red', ['toString', '#12']],
    ['color', 'isDarker', ['isDarker', '#1f1f1f', '#ffffff']],
    ['color', 'luminance', ['luminance', '#3794ff']],
  ],
};

// ── notifications, badge, prune guard (P2-M6) ────────────────────────────────
const VI = 'Sửa lỗi đăng nhập – ⌘K 🚀';
const st = (id, claudeStatus, extra = {}) => meta(id, { name: id === 'v' ? VI : id === 'n' ? '' : id, ...(claudeStatus ? { claudeStatus } : {}), ...extra });
const notificationCases = {
  description: "OS notifications, badge and the prune gate (NOTIF-001…005, SESS-014, ROSTER-014, PREF-004): inline logic of src/renderer/src/App.tsx, notify.ts and src/main/ipc.ts transcribed in tests/unit/notify.mjs. watchStatuses([steps]): each step { sessions, focused } is one new session list; the previous claudeStatus per session is remembered between steps (absent until a list showed the session; sessions gone from a list are forgotten). A step returns the notifications sent: working → idle unfocused = 'done' (\"Finished responding.\"); a known non-waiting status → waiting unfocused = 'waiting' (\"Waiting for your input.\"); title = the session name, or \"Claude Code\" when empty. Nothing while focused. outstanding([[op, id]…]): op post | close (the OS closed it) | click (dismiss all, open that session) | focus (dismiss all). badgeCount(sessions, attention) = needsYouList length (snoozed waiting excluded). mayPrune(gate): the engine reported once, saved hosts resolved, every remembered host connected.",
  cases: [
    ['notificationText', 'done', [VI, 'done']],
    ['notificationText', 'waiting', [VI, 'waiting']],
    ['notificationText', 'empty name → Claude Code', ['', 'done']],
    ['watchStatuses', 'finished while unfocused, the same while focused', [[
      { sessions: [st('a', 'working'), st('v', 'working')], focused: false },
      { sessions: [st('a', 'idle'), st('v', 'idle')], focused: false },
      { sessions: [st('a', 'working'), st('v', 'working')], focused: true },
      { sessions: [st('a', 'idle'), st('v', 'idle')], focused: true },
    ]]],
    ['watchStatuses', 'waiting from a known status; already waiting at start does not fire', [[
      { sessions: [st('a', 'waiting'), st('b', 'working'), st('n', 'idle')], focused: false },
      { sessions: [st('a', 'waiting'), st('b', 'waiting'), st('n', 'waiting')], focused: false },
      { sessions: [st('a', 'working'), st('b', 'waiting'), st('n', 'waiting')], focused: false },
      { sessions: [st('a', 'waiting'), st('b', 'idle'), st('n', 'idle')], focused: false },
    ]]],
    ['watchStatuses', 'a status-less session, then working → idle', [[
      { sessions: [st('a', null)], focused: false },
      { sessions: [st('a', 'waiting')], focused: false },
      { sessions: [st('a', 'working')], focused: false },
      { sessions: [st('a', 'idle')], focused: false },
    ]]],
    ['watchStatuses', 'a session that leaves the list is forgotten', [[
      { sessions: [st('a', 'working')], focused: false },
      { sessions: [], focused: false },
      { sessions: [st('a', 'idle')], focused: false },
      { sessions: [st('a', 'waiting')], focused: false },
    ]]],
    ['watchStatuses', 'working → waiting → idle, background, idle → idle again', [[
      { sessions: [st('v', 'working')], focused: false },
      { sessions: [st('v', 'waiting')], focused: false },
      { sessions: [st('v', 'working')], focused: false },
      { sessions: [st('v', 'idle')], focused: false },
      { sessions: [st('v', 'idle')], focused: false },
    ]]],
    ['watchStatuses', 'exited sessions and agent tasks notify like any other', [[
      { sessions: [st('t', 'working', { agentId: 'ag', agentTask: 'x' }), st('e', 'working')], focused: false },
      { sessions: [st('t', 'idle', { agentId: 'ag', agentTask: 'x' }), st('e', 'idle', { status: 'exited' })], focused: false },
    ]]],
    ['outstanding', 'click dismisses all and opens one; focus dismisses the rest', [[
      ['post', 'n1'], ['post', 'n2'], ['close', 'n1'], ['post', 'n3'], ['click', 'n2'], ['post', 'n4'], ['post', 'n5'], ['focus', null], ['focus', null],
    ]]],
    ['badgeCount', 'waiting + done + exited unseen, snoozed excluded', [[
      st('w', 'waiting'), st('d', 'idle'), st('x', 'idle', { status: 'exited' }), st('z', 'waiting'), st('r', 'working'),
    ], { done: { d: NOW }, seenExited: {}, snoozed: { z: true } }]],
    ['badgeCount', 'nothing needs you → 0 (clears)', [[st('r', 'working')], A0]],
    ['badgeCount', 'agent task only while waiting', [[
      st('t', 'idle', { agentId: 'ag', agentTask: 'x' }), st('u', 'waiting', { agentId: 'ag', agentTask: 'y' }),
    ], { done: { t: NOW }, seenExited: {}, snoozed: {} }]],
    ['mayPrune', 'before the first list', [{ sessionsLoaded: false, savedHostsResolved: true, remoteHosts: [], engineStatus: {} }]],
    ['mayPrune', 'saved hosts still reconnecting', [{ sessionsLoaded: true, savedHostsResolved: false, remoteHosts: [], engineStatus: {} }]],
    ['mayPrune', 'local only', [{ sessionsLoaded: true, savedHostsResolved: true, remoteHosts: [], engineStatus: {} }]],
    ['mayPrune', 'a remembered host not connected', [{ sessionsLoaded: true, savedHostsResolved: true, remoteHosts: ['me@box', 'tôi@máy'], engineStatus: { 'ssh:me@box': 'connected', 'ssh:tôi@máy': 'reconnecting' } }]],
    ['mayPrune', 'a remembered host with no status yet', [{ sessionsLoaded: true, savedHostsResolved: true, remoteHosts: ['me@box'], engineStatus: {} }]],
    ['mayPrune', 'every host connected', [{ sessionsLoaded: true, savedHostsResolved: true, remoteHosts: ['me@box', 'tôi@máy'], engineStatus: { 'ssh:me@box': 'connected', 'ssh:tôi@máy': 'connected', local: 'reconnecting' } }]],
  ],
};

// ── sign-in without a terminal, expired logins (PLAN D19) ────────────────────
const FAKE_URL = 'https://claude.ai/oauth/authorize?code=true&client_id=sandbox-fake&state=sandbox-state';
const screen = (extra) => `sh-3.2$ CLAUDE_CONFIG_DIR='/h/.agent-studio/accounts/x' 'claude' auth login --claudeai\nClaude Code sign-in (sandbox fake)\nOpening browser to sign in…\nBrowser didn't open? Use the url below to sign in:\n\n${FAKE_URL}\n\nPaste code here if prompted > ${extra}`;
const signInCases = {
  description: "Sign-in without a visible terminal and expired logins (PLAN D19; reference rules in tests/unit/sign-in.mjs — Electron has none). loginProblem(text): the short reason when an error or reply says the login is gone (the ACP adapter's 'Authentication required[: …]' (-32000), the CLI's 'run /login' texts minus usage-limit banners, HTTP 401 / authentication_error, 'OAuth token has expired', 'Invalid API key'), else null. turnLoginProblem(items): the same for the last turn, items {kind: user|assistant|error|other, text} walked back to the last user prompt — at most the last 64 items, replies over 400 characters skipped. signInView(state): {phase: starting|waiting|codeSent|signedIn|failed, line, url, canOpen} from the hidden terminal's text and links, started, exited ('running' = not exited, null = exited without a code, else the code), sent, error. signedOutCard(account|null, reason, signedIn). ownLoginCommand(binary): this machine's own login (accountLoginCommand without CLAUDE_CONFIG_DIR).",
  cases: [
    ['loginProblem', 'ACP authRequired, bare', ['Authentication required']],
    ['loginProblem', 'ACP authRequired with the CLI text', ['Authentication required: Login expired · Run /login to sign in again, or re-authenticate your Anthropic profile']],
    ['loginProblem', 'session start refused', ['Failed to start Claude (ACP): Authentication required: Not logged in · Please run /login']],
    ['loginProblem', 'CLI text as a reply (older adapter)', ['Not logged in · Please run /login']],
    ['loginProblem', 'session expired sentence', ['Session expired. Please run /login to sign in again.']],
    ['loginProblem', 'invalid API key', ['Invalid API key · Please run /login']],
    ['loginProblem', 'HTTP 401 with JSON', ['API Error: 401 {"type":"error","error":{"type":"authentication_error","message":"OAuth token has expired. Please obtain a new token or refresh your existing token."}}']],
    ['loginProblem', 'OAuth token expired', ['OAuth token has expired. Please obtain a new token or refresh your existing token.']],
    ['loginProblem', 'usage-limit banner mentioning /login is not a login problem', ["You've hit your limit · resets 3pm (Europe/London). Run /login to switch accounts"]],
    ['loginProblem', 'ordinary error', ['fake adapter failure']],
    ['loginProblem', '401 in an unrelated number', ['Processed 401 files']],
    ['loginProblem', 'empty', ['']],
    ['loginProblem', 'Vietnamese around the CLI text', ['Lỗi – ⌘: Login expired · Run /login to sign in again 🚀']],
    ['turnLoginProblem', 'the last turn ended with the auth error', [[{ kind: 'user', text: 'sửa lỗi' }, { kind: 'assistant', text: 'Đang xem…' }, { kind: 'error', text: 'Authentication required' }]]],
    ['turnLoginProblem', 'an older turn had it, the last one is fine', [[{ kind: 'error', text: 'Authentication required' }, { kind: 'user', text: 'retry' }, { kind: 'assistant', text: 'Done.' }]]],
    ['turnLoginProblem', 'reply text from an older adapter', [[{ kind: 'user', text: 'hi' }, { kind: 'assistant', text: 'Not logged in · Please run /login' }]]],
    ['turnLoginProblem', 'tool output mentioning /login is not checked', [[{ kind: 'user', text: 'hi' }, { kind: 'other', text: 'grep: run /login' }, { kind: 'assistant', text: 'ok' }]]],
    ['turnLoginProblem', 'nothing', [[]]],
    ['turnLoginProblem', 'a long reply that mentions /login is not checked', [[{ kind: 'user', text: 'how do I sign in?' }, { kind: 'assistant', text: 'Not logged in · Please run /login. ' + 'Then follow the steps — bước tiếp theo. '.repeat(12) }]]],
    ['turnLoginProblem', 'looks back 64 items at most', [[{ kind: 'error', text: 'Authentication required' }, ...Array.from({ length: 64 }, (_, i) => ({ kind: 'other', text: `tool ${i}` }))]]],
    ['turnLoginProblem', 'the error within the last 64 items', [[{ kind: 'user', text: 'hi' }, { kind: 'error', text: 'Authentication required' }, ...Array.from({ length: 63 }, (_, i) => ({ kind: 'other', text: `tool ${i}` }))]]],
    ['signInView', 'before the command is known', [{ text: '', links: [], started: false, exited: 'running', sent: false, error: null }]],
    ['signInView', 'shell started, no link yet', [{ text: 'sh-3.2$ ', links: [], started: true, exited: 'running', sent: false, error: null }]],
    ['signInView', 'the link is on screen', [{ text: screen(''), links: [FAKE_URL], started: true, exited: 'running', sent: false, error: null }]],
    ['signInView', 'code sent', [{ text: screen(''), links: [FAKE_URL], started: true, exited: 'running', sent: true, error: null }]],
    ['signInView', 'signed in, with the email', [{ text: screen('\nLogin successful. Logged in as nguyễn.thảo@ví-dụ.example\nsh-3.2$ '), links: [FAKE_URL], started: true, exited: 'running', sent: true, error: null }]],
    ['signInView', 'wrong code', [{ text: screen('\nOAuth error: Invalid code\nsh-3.2$ '), links: [FAKE_URL], started: true, exited: 'running', sent: true, error: null }]],
    ['signInView', 'the shell exited', [{ text: screen(''), links: [FAKE_URL], started: false, exited: 1, sent: false, error: null }]],
    ['signInView', 'exited without a code', [{ text: '', links: [], started: false, exited: null, sent: false, error: null }]],
    ['signInView', 'engine refused the command', [{ text: '', links: [], started: false, exited: 'running', sent: false, error: 'Unknown account x' }]],
    ['signInView', 'an unrelated link only', [{ text: 'see https://example.com/help', links: ['https://example.com/help'], started: true, exited: 'running', sent: false, error: null }]],
    ['signedOutCard', 'an account, signed out', ['Công việc – ⌘ 🚀', 'Login expired', false]],
    ['signedOutCard', 'own login, signed out', [null, 'Authentication required', false]],
    ['signedOutCard', 'signed in again', ['Công việc – ⌘ 🚀', 'Login expired', true]],
    ['ownLoginCommand', 'bundled binary, spaces in the path', ["/Applications/Agent Studio.app/Contents/Resources/engine/node_modules/@anthropic-ai/claude-agent-sdk-darwin-arm64/claude"]],
    ['ownLoginCommand', 'on PATH', ["claude"]],
    ['ownLoginCommand', 'path with an apostrophe', ["/Users/o'neil/claude"]],
  ],
};

const ELECTRON_HOSTS = JSON.stringify([
  { host: 'agent-vm1.example.net', port: 22, username: 'tiep', privateKeyPath: '~/.ssh/id_ed25519' },
  { host: '10.0.0.7', port: 2222, username: 'build', passwordEnc: 'djEwAAAA+c2VjcmV0' },
  { host: 'máy-chủ.local', username: 'người-dùng' },
  { host: 'no-user.example' },
  { host: '', username: 'x' },
  { host: 'bad-port.example', port: 'abc', username: 'u', privateKeyPath: '' },
  { host: 'big-port.example', port: 70000, username: 'u' },
  null,
], null, 2);

const sshCases = {
  description: "P3-M1 SSH rules (reference: tests/unit/ssh.mjs, from src/main/ssh-exec.ts, SshDialog.tsx, remote-hosts.ts, ipc.ts, providers/ssh.ts). shellQuote(s): POSIX single quotes with ' → '\\''. portOf(text): parseInt(text, 10) || 22, and outside 1…65535 → 22. keyFor({username, host}): 'user@host'. expandRemote(home, p): '~' / '~/…' against the remote home. joinPosix(dir, name). folderNameOk(name): one path segment (SSH-010's New folder). savedHosts(text): Electron's remote-hosts.json → [{host, port?, username, privateKeyPath?}] — not an array → []; records without a host or username dropped; a port that isn't an integer 1…65535 dropped; passwordEnc never carried (D27).",
  cases: [
    ['shellQuote', 'plain', ['ls -la']],
    ['shellQuote', 'empty', ['']],
    ['shellQuote', 'single quotes', ["it's a 'test'"]],
    ['shellQuote', 'shell metacharacters', ['$(rm -rf ~) `x` "y" ; & | > *']],
    ['shellQuote', 'non-ASCII and newline', ['Việt Nam 🎉 ⌘ –\nline 2']],
    ['portOf', 'default', ['22']],
    ['portOf', 'custom', ['2222']],
    ['portOf', 'empty', ['']],
    ['portOf', 'letters', ['abc']],
    ['portOf', 'digits then letters', ['2222abc']],
    ['portOf', 'surrounding spaces', ['  8022 ']],
    ['portOf', 'zero', ['0']],
    ['portOf', 'negative', ['-5']],
    ['portOf', 'too big', ['70000']],
    ['portOf', 'max', ['65535']],
    ['portOf', 'decimal', ['22.9']],
    ['keyFor', 'plain', [{ username: 'tiep', host: 'agent-vm1' }]],
    ['keyFor', 'ip', [{ username: 'root', host: '10.0.0.7' }]],
    ['keyFor', 'non-ASCII', [{ username: 'người-dùng', host: 'máy-chủ.local' }]],
    ['expandRemote', 'tilde', ['/home/tiep', '~']],
    ['expandRemote', 'tilde slash', ['/home/tiep', '~/projects/app']],
    ['expandRemote', 'home with trailing slash', ['/home/tiep/', '~/x']],
    ['expandRemote', 'absolute', ['/home/tiep', '/srv/www']],
    ['expandRemote', 'tilde user is left alone', ['/home/tiep', '~other/x']],
    ['expandRemote', 'relative', ['/home/tiep', 'projects']],
    ['expandRemote', 'non-ASCII', ['/home/người', '~/Dự án 🎉']],
    ['joinPosix', 'root', ['/', 'etc']],
    ['joinPosix', 'plain', ['/home/tiep', 'app']],
    ['joinPosix', 'trailing slashes', ['/home/tiep//', 'app']],
    ['joinPosix', 'non-ASCII', ['/srv/Dự án', 'thư mục ⌘']],
    ['folderNameOk', 'plain', ['new-folder']],
    ['folderNameOk', 'empty', ['']],
    ['folderNameOk', 'slash', ['a/b']],
    ['folderNameOk', 'dot', ['.']],
    ['folderNameOk', 'dot dot', ['..']],
    ['folderNameOk', 'dotfile', ['.config']],
    ['folderNameOk', 'non-ASCII', ['Thư mục 🎉 – ⌘']],
    ['savedHosts', "Electron's file", [ELECTRON_HOSTS]],
    ['savedHosts', 'empty array', ['[]']],
    ['savedHosts', 'not an array', ['{"host":"x","username":"y"}']],
    ['savedHosts', 'not JSON', ['not json']],
  ],
};

export const INPUTS = {
  'ssh.json': sshCases,
  'session-links.json': linkCases,
  'sign-in.json': signInCases,
  'theme.json': themeCases,
  'notifications.json': notificationCases,
  'accounts.json': accountsCases,
  'agent-transfer.json': transfer,
  'pickers.json': pickerCases,
  'bookmarks.json': bookmarkCases,
  'new-session.json': newSessionCases,
  'title-bar.json': titleBarCases,
  'roster.json': rosterCases,
  'board.json': boardCases,
  'navigation.json': navigationCases,
  'characters.json': charactersCases,
  'agents.json': agentsCases,
  'electron-export.json': electronExportCases,
  'tool-cards.json': toolCardCases,
  'composer.json': composerCases,
  'needs-you.json': needsYou,
  'roster-groups.json': roster,
  'recent-sessions.json': recent,
  'resume-command.json': resume,
  'login-code.json': login,
  'chat-media.json': media,
  'file-refs.json': refs,
  'app-messages.json': app,
  'studio-tools.json': studio,
  'build-thread.json': thread,
  'preview-links.json': preview,
  'media-url.json': mediaUrl,
  'fuzzy.json': fuzzy,
  'git-parse.json': git,
  'session-format.json': format,
  'display-title.json': display,
};
