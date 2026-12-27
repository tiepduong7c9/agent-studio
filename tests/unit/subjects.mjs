// The pure functions the shared fixtures exercise, keyed by fixture file and
// function name. Each subject takes the case's `args` array (plain JSON) and
// returns a JSON-serializable result. Where a function takes a callback or a
// Map/Set, the adapter here says how the JSON args become those — the Rust
// port must adapt the same way (also written in each fixture's description).

import { applySessions, laneOf, markViewed, needsYouList, pruneAttention } from '../../src/renderer/src/needs-you.ts';
import { buildTeamGroups, teamCount } from '../../src/renderer/src/roster-groups.ts';
import { pickRecent, stampViewed } from '../../src/renderer/src/recent-sessions.ts';
import { filterConversations, formatSize, isSessionId, parseResume, resolveResumeId, resumeDetail, timeAgo } from '../../src/renderer/src/resume-command.ts';
import { loginCodeInput, looksLikeLoginCode } from '../../src/renderer/src/login-code.ts';
import { classifyImageSrc, htmlDocument, isFenceClosed, textKey, toolImageUrls } from '../../src/renderer/src/acp/chat-media.ts';
import { isFileShaped, makeMatcher, normalizePosix, pathTokens } from '../../src/renderer/src/acp/file-refs.ts';
import { parseAppMessage } from '../../src/renderer/src/acp/app-messages.ts';
import { buildThread, modelLabel, recapOf } from '../../src/renderer/src/acp/buildThread.ts';
import { classifyPreviewNav } from '../../src/shared/previewLinks.ts';
import { mediaSiteUrl, mediaStreamUrl, wsHostId } from '../../src/shared/mediaUrl.ts';
import { fuzzyMatch } from '../../src/renderer/src/fuzzy.ts';
import { parseGitStatus } from '../../src/main/git/parseStatus.ts';
import { parseGitLog } from '../../src/main/git/parseLog.ts';
import { hostLabel, projectLabel, relTime, scheduleLabel, scheduleShort, sessionActivity } from '../../src/renderer/src/session-format.ts';
import { displayTitle } from '../../src/renderer/src/characters/display-title.ts';
import './memory-storage.mjs';
import { useDrafts } from '../../src/renderer/src/acp/drafts-store.ts';
import { useCommandHistory } from '../../src/renderer/src/acp/command-history.ts';
import * as composer from './composer.mjs';
import * as cards from './tool-cards.mjs';
import * as chatImage from './chat-image.mjs';

export const SUBJECTS = {
  'needs-you.json': {
    laneOf: ([s, done, seenExited]) => laneOf(s, done, seenExited),
    needsYouList: ([sessions, a]) => needsYouList(sessions, a).map((s) => s.id),
    markViewed: ([a, sid, sessions]) => markViewed(a, sid, sessions),
    pruneAttention: ([a, live]) => pruneAttention(a, new Set(live)),
    // steps: [{ sessions, viewing, now }] fed in order; prev statuses are remembered
    // between steps exactly as App.tsx does. Returns the Attention after each step.
    applySessions: ([steps]) => {
      let a = { done: {}, seenExited: {}, snoozed: {} };
      const prev = new Map();
      return steps.map((st) => {
        a = applySessions(a, prev, st.sessions, st.viewing, st.now);
        for (const s of st.sessions) prev.set(s.id, s.claudeStatus);
        return a;
      });
    },
  },
  'roster-groups.json': {
    // active: [[sid, lane]]; activity(s) = sessionActivity(s) (Date.parse(lastAttachedAt || createdAt)).
    buildTeamGroups: ([input]) => {
      const groups = buildTeamGroups({ ...input, active: new Map(input.active), activity: sessionActivity });
      return {
        count: teamCount(groups),
        groups: groups.map((g) => ({
          characterId: g.characterId,
          head: g.head.kind === 'sessions' ? { kind: 'sessions', sessions: g.head.sessions.map((s) => s.id) }
            : g.head.kind === 'elsewhere' ? { kind: 'elsewhere', session: g.head.session.id, lane: g.head.lane }
              : { kind: g.head.kind },
          tasks: g.tasks.map((s) => s.id),
        })),
      };
    },
  },
  'recent-sessions.json': {
    stampViewed: ([lastViewed, sid, now]) => stampViewed(lastViewed, sid, now),
    // exclude: [sid]; activity = sessionActivity.
    pickRecent: ([sessions, lastViewed, exclude, limit]) => pickRecent(sessions, lastViewed, new Set(exclude), sessionActivity, limit).map((s) => s.id),
  },
  'resume-command.json': {
    parseResume: ([t]) => parseResume(t),
    filterConversations: ([list, q]) => filterConversations(list, q).map((c) => c.sessionId),
    resolveResumeId: ([list, arg]) => resolveResumeId(list, arg)?.sessionId ?? null,
    isSessionId: ([a]) => isSessionId(a),
    timeAgo: ([ms, now]) => timeAgo(ms, now),
    resumeDetail: ([c, now]) => resumeDetail(c, now),
    formatSize: ([b]) => formatSize(b),
  },
  'login-code.json': {
    loginCodeInput: ([raw]) => loginCodeInput(raw),
    looksLikeLoginCode: ([raw]) => looksLikeLoginCode(raw),
  },
  'chat-media.json': {
    classifyImageSrc: ([src, opts]) => classifyImageSrc(src, opts),
    isFenceClosed: ([block]) => isFenceClosed(block),
    htmlDocument: ([code]) => htmlDocument(code),
    toolImageUrls: ([content]) => toolImageUrls(content),
    textKey: ([t]) => textKey(t),
    chatImageView: ([src, alt, title, opts, hasWs, failed, failReason]) =>
      chatImage.chatImageView(src, alt, title, classifyImageSrc(src, opts), hasWs, failed, failReason),
    lightboxStep: ([index, count, forward]) => chatImage.lightboxStep(index, count, forward),
  },
  'file-refs.json': {
    normalizePosix: ([p]) => normalizePosix(p),
    pathTokens: ([v]) => pathTokens(v),
    isFileShaped: ([p]) => isFileShaped(p),
    // opts.files: [rel]; opts.existing: [abs] stands in for exists(); tokens are resolved in order.
    // Result per token: { match, probed } where probed lists abs paths passed to probe().
    makeMatcher: ([opts, tokens]) => {
      const existing = new Set(opts.existing ?? []);
      const m = makeMatcher({ files: new Set(opts.files), root: opts.root, cwd: opts.cwd, exists: (a) => existing.has(a), probe: (a) => probed.push(a) });
      let probed = [];
      return tokens.map((t) => { probed = []; const match = m(t); return { match, probed }; });
    },
  },
  'app-messages.json': {
    parseAppMessage: ([text, meta]) => parseAppMessage(text, meta),
  },
  'build-thread.json': {
    buildThread: ([events]) => buildThread(events),
    recapOf: ([events]) => recapOf(events),
    modelLabel: ([id]) => modelLabel(id),
  },
  'preview-links.json': {
    classifyPreviewNav: ([target, current]) => classifyPreviewNav(target, current),
  },
  'media-url.json': {
    wsHostId: ([ws]) => wsHostId(ws),
    mediaStreamUrl: ([ws, abs]) => mediaStreamUrl(ws, abs),
    mediaSiteUrl: ([ws, rel]) => mediaSiteUrl(ws, rel),
  },
  'fuzzy.json': {
    fuzzyMatch: ([q, p]) => fuzzyMatch(q, p),
    // Ranking as QuickOpen uses it: matches sorted by score, best first.
    rank: ([q, paths]) => paths.map((p) => ({ p, m: fuzzyMatch(q, p) })).filter((x) => x.m).sort((a, b) => b.m.score - a.m.score).map((x) => x.p),
  },
  'git-parse.json': {
    // Inputs use the real separators: NUL for status (-z), \x1f/\x1e for log.
    parseGitStatus: ([out]) => parseGitStatus(out),
    parseGitLog: ([out]) => parseGitLog(out),
  },
  'session-format.json': {
    sessionActivity: ([s]) => sessionActivity(s),
    relTime: ([ms]) => relTime(ms),
    projectLabel: ([cwd]) => projectLabel(cwd),
    hostLabel: ([h]) => hostLabel(h),
    scheduleLabel: ([s]) => scheduleLabel(s),
    scheduleShort: ([s]) => scheduleShort(s),
  },
  'display-title.json': {
    displayTitle: ([c, title]) => displayTitle(c, title),
  },
  'tool-cards.json': {
    toolMeta: ([kinds]) => kinds.map((k) => cards.toolMeta(k)),
    displayTitle: ([kind, title]) => cards.displayTitle(kind, title),
    diffLines: ([a, b]) => cards.diffLines(a, b),
    diffStat: ([content]) => cards.diffStat(content),
    hasContent: ([content]) => cards.hasContent(content),
    toolSections: ([content]) => cards.toolSections(content),
    toolStatus: ([statuses]) => statuses.map(cards.toolStatus),
    toolOutput: ([t]) => cards.toolOutput(t),
    thoughtLabel: ([live, a, b]) => cards.thoughtLabel(live, a, b),
    workingRow: ([items, working]) => cards.workingRow(items, working),
    planEntries: ([entries]) => cards.planEntries(entries),
    planText: ([req]) => cards.planText(req),
    permissionActions: ([req]) => cards.permissionActions(req),
    permissionResolved: ([req, r]) => cards.permissionResolved(req, r),
    optionDescription: ([o]) => cards.optionDescription(o) ?? null,
    formFields: ([req]) => cards.formFields(req),
    formValues: ([steps]) => cards.formValues(steps),
    elicitationResolved: ([actions]) => actions.map((action) => cards.elicitationResolved({ action })),
  },
  'composer.json': {
    // ops: ['set', sid, text] | ['prune', [liveSid]] on a fresh store; returns the drafts after each op.
    drafts: ([ops]) => {
      useDrafts.setState({ drafts: {} });
      return ops.map(([op, a, b]) => {
        if (op === 'set') useDrafts.getState().set(a, b);
        else useDrafts.getState().prune(new Set(a));
        return { ...useDrafts.getState().drafts };
      });
    },
    // names recorded in order on an empty history; returns the final list.
    recordCommands: ([names]) => {
      useCommandHistory.setState({ recent: [] });
      for (const n of names) useCommandHistory.getState().record(n);
      return useCommandHistory.getState().recent;
    },
    cmdQuery: ([d]) => composer.cmdQuery(d),
    cmdSuggestions: ([d, agent, recent]) => composer.cmdSuggestions(d, agent, recent).map((c) => c.name),
    mentionQuery: ([d]) => composer.mentionQuery(d),
    mentionSuggestions: ([d, skills]) => composer.mentionSuggestions(d, skills).map((s) => s.name),
    applyMention: ([d, name]) => composer.applyMention(d, name),
    quoteSelection: ([d, sel]) => composer.quoteSelection(d, sel),
    promptHistory: ([items]) => composer.promptHistory(items),
    caretOnFirstLine: ([v, s, e]) => composer.caretOnFirstLine(v, s, e),
    caretOnLastLine: ([v, s, e]) => composer.caretOnLastLine(v, s, e),
    historyWalk: ([hist, steps]) => composer.historyWalk(hist, steps),
    submitAction: ([raw, n]) => composer.submitAction(raw, n),
    applyCommand: ([c]) => composer.applyCommand(c),
    completeCommand: ([c]) => composer.completeCommand(c),
    keyAction: ([key, ctx]) => composer.keyAction(key, ctx),
  },
};

/** Runs `fn` with Date.now() pinned to `now` (cases that read the clock carry it). */
export function withNow(now, fn) {
  if (now == null) return fn();
  const real = Date.now;
  Date.now = () => now;
  try { return fn(); } finally { Date.now = real; }
}

/** JSON round-trip: what a fixture can hold (undefined fields drop out). */
export const asJson = (v) => (v === undefined ? null : JSON.parse(JSON.stringify(v)));
