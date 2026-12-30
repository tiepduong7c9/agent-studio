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
import { busyReason, copyTargets, folderRows, importBlockers, importOptions, rowFlagged } from '../../src/renderer/src/agent-transfer.ts';
import './memory-storage.mjs';
import { useDrafts } from '../../src/renderer/src/acp/drafts-store.ts';
import { useCommandHistory } from '../../src/renderer/src/acp/command-history.ts';
import * as composer from './composer.mjs';
import * as cards from './tool-cards.mjs';
import * as chatImage from './chat-image.mjs';
import { useAcpStore } from '../../src/renderer/src/acp/store.ts';
import { useBookmarksStore } from '../../src/renderer/src/acp/bookmarks-store.ts';
import * as pickers from './pickers.mjs';
import * as bookmarks from './bookmarks.mjs';
import * as newSession from './new-session.mjs';
import * as titleBar from './title-bar.mjs';
import * as roster from './roster.mjs';
import * as board from './board.mjs';
import * as nav from './navigation.mjs';
import { useViewPrefsStore } from '../../src/renderer/src/view-prefs-store.ts';
import { toAnimal } from '../../src/renderer/src/characters/animals.ts';
import { useCharactersStore, characterLabel } from '../../src/renderer/src/characters-store.ts';
import * as agents from './agents.mjs';
import * as accounts from './accounts.mjs';
import * as theme from './theme.mjs';
import * as notify from './notify.mjs';
import * as signIn from './sign-in.mjs';
import * as links from './session-links.mjs';
import * as taskCards from './task-cards.mjs';
import * as transfer from './agent-transfer.mjs';
import { runStudio } from './studio-tools.mjs';
import { buildElectronExport, exportKey } from '../../src/renderer/src/electron-export.ts';

import * as ssh from './ssh.mjs';

export const SUBJECTS = {
  'ssh.json': {
    shellQuote: ([s]) => ssh.shellQuote(s),
    portOf: ([t]) => ssh.portOf(t),
    keyFor: ([o]) => ssh.keyFor(o),
    expandRemote: ([home, p]) => ssh.expandRemote(home, p),
    joinPosix: ([dir, name]) => ssh.joinPosix(dir, name),
    folderNameOk: ([n]) => ssh.folderNameOk(n),
    savedHosts: ([text]) => ssh.savedHosts(text),
  },
  'session-links.json': {
    extractLinks: ([events]) => links.extractLinks(events),
    classifyUrl: ([url, patterns]) => links.classifyUrl(url, patterns),
    extractCaptures: ([events, patterns]) => links.extractCaptures(events, patterns),
    isValidRegex: ([srcs]) => srcs.map(links.isValidRegex),
    hasCaptureGroup: ([srcs]) => srcs.map(links.hasCaptureGroup),
    patternHint: ([srcs]) => srcs.map(links.patternHint),
    repoWebUrl: ([remotes]) => remotes.map(links.repoWebUrl),
    linksView: ([events, remote]) => links.linksView(events, remote),
    targetMenu: ([browsers]) => links.targetMenu(browsers),
    pillBadges: ([captures]) => links.pillBadges(captures),
    worktreeChip: ([info]) => links.worktreeChip(info),
    syncCaptures: ([events, status, patterns]) => links.syncCaptures(events, status, patterns),
    // Async: the runner awaits it (the store rehydrates from localStorage).
    captureStoreOps: ([persisted, ops]) => links.captureStoreOps(persisted, ops),
  },
  'theme.json': {
    resolveThemeVariables: ([id]) => theme.resolve(id),
    toMonacoRules: ([id]) => theme.monacoRules(id),
    themeFor: ([stored]) => theme.themeFor(stored),
    availableThemes: () => theme.available(),
    color: (args) => theme.colorOp(args),
  },
  'sign-in.json': {
    loginProblem: ([t]) => signIn.loginProblem(t),
    turnLoginProblem: ([items]) => signIn.turnLoginProblem(items),
    signInView: ([s]) => signIn.signInView({ ...s, exited: s.exited === 'running' ? undefined : s.exited }),
    signedOutCard: ([a, r, s]) => signIn.signedOutCard(a, r, s),
    ownLoginCommand: ([b]) => signIn.ownLoginCommand(b),
  },
  'notifications.json': {
    notificationText: ([name, kind]) => notify.notificationText(name, kind),
    // steps: [{ sessions, focused }] fed in order through one `prev` map, as
    // App.tsx's effect runs on each new session list. Returns what each step sent.
    watchStatuses: ([steps]) => {
      const prev = new Map();
      return steps.map((st) => notify.watchStatuses(prev, st.sessions, st.focused));
    },
    outstanding: ([steps]) => notify.outstanding(steps),
    badgeCount: ([sessions, a]) => notify.badgeCount(sessions, a),
    mayPrune: ([gate]) => notify.mayPrune(gate),
  },
  'accounts.json': {
    usageKey: ([host, accountId]) => accounts.usageKey(host, accountId),
    usageTargetOf: ([session, fallback]) => accounts.usageTargetOf(session, fallback),
    shortEmail: ([email, max]) => accounts.shortEmail(email, max ?? undefined),
    peakUtil: ([u]) => accounts.peakUtil(u),
    peakWindowLabel: ([u]) => accounts.peakWindowLabel(u),
    level: ([pct]) => accounts.level(pct),
    fmtResets: ([iso]) => accounts.fmtResets(iso ?? undefined),
    planLabel: ([t]) => accounts.planLabel(t ?? undefined),
    usageButton: ([d]) => accounts.usageButton(d === 'unfetched' ? undefined : d),
    usagePopover: ([d]) => accounts.usagePopover(d === 'unfetched' ? undefined : d),
    usageWarnings: ([steps]) => {
      let warned = {};
      return steps.map((byKey) => {
        const r = accounts.usageWarnings(warned, byKey);
        warned = r.warned;
        return r;
      });
    },
    pollTargets: ([remotes, sessions]) => accounts.pollTargets(remotes, sessions),
    loginDialog: ([host, account]) => accounts.loginDialog(host, account),
    loginCodeState: ([code, sent, started]) => accounts.loginCodeState(code, sent, started),
    addAccount: ([name]) => accounts.addAccount(name),
    accountError: ([m]) => accounts.accountError(m),
  },
  'agent-transfer.json': {
    folderRows: ([folders]) => folderRows(folders),
    rowFlagged: ([r]) => rowFlagged(r),
    importBlockers: ([name, taken, rows]) => importBlockers(name, taken, rows),
    importOptions: ([name, accountId, allowGh, rows]) => importOptions(name, accountId, allowGh, rows),
    copyTargets: ([source, hosts]) => copyTargets(source, hosts),
    busyReason: ([agent, sessions]) => busyReason(agent, sessions),
    // The dialogs' inline logic (P2-M8, tests/unit/agent-transfer.mjs).
    hostName: ([hs]) => hs.map(transfer.hostName),
    exportFileName: ([ns]) => ns.map(transfer.exportFileName),
    sizeLabel: ([ns]) => ns.map(transfer.sizeLabel),
    transferError: ([ms]) => ms.map(transfer.transferError),
    skippedRow: ([ss]) => ss.map(transfer.skippedRow),
    exportTexts: ([name, host, done]) => transfer.exportTexts(name, host, done),
    flagText: ([r, host, flagged]) => transfer.flagText(r, host, flagged),
    importChrome: ([name, copying, phase]) => transfer.importChrome(name, copying, phase),
    importNotes: ([n, acct, match, taken, host]) => transfer.importNotes(n, acct, match, taken, host),
    doneText: ([agent, host]) => transfer.doneText(agent, host),
    importedCharacter: ([agent, app]) => transfer.importedCharacter(agent, app),
    previewLook: ([cs]) => cs.map(([app, name]) => transfer.previewLook(app, name)),
    appData: ([cs]) => cs.map(transfer.appData),
  },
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
    appMessageView: ([text, meta]) => taskCards.appMessageView(parseAppMessage(text, meta)),
    taskSession: ([sessions, chatSid, taskId]) => taskCards.taskSession(sessions, chatSid, taskId),
  },
  // Async: the runner awaits it (tests/unit/studio-tools.mjs).
  'studio-tools.json': {
    runStudio: ([world, req]) => runStudio(world, req),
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
    parseWorktreeInfo: ([revParse, short]) => links.parseWorktreeInfo(revParse, short),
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
  'pickers.json': {
    isLegacyModel: ([ids]) => ids.map(pickers.isLegacyModel),
    toolbar: ([state]) => pickers.toolbar(state),
    // steps fed to the real acp/store.ts for one session, in order:
    // { snapshot } → setHistory, { event } → appendEvent,
    // { local: ['mode'|'model'|'effort', id] } → setModeLocal / setModelLocal / setEffortLocal.
    // Returns the picker fields after each step.
    pickerState: ([steps]) => {
      useAcpStore.setState({ threads: new Map() });
      const s = useAcpStore.getState();
      return steps.map((st) => {
        if (st.snapshot) s.setHistory('s', st.snapshot);
        else if (st.event) s.appendEvent('s', st.event);
        else if (st.local[0] === 'mode') s.setModeLocal('s', st.local[1]);
        else if (st.local[0] === 'model') s.setModelLocal('s', st.local[1]);
        else s.setEffortLocal('s', st.local[1]);
        const t = useAcpStore.getState().threads.get('s') ?? {};
        return {
          modeState: t.modeState ?? null, model: t.model ?? null, modelState: t.modelState ?? null,
          effortState: t.effortState ?? null, pendingModelId: t.pendingModelId ?? null, pendingEffortId: t.pendingEffortId ?? null,
        };
      });
    },
  },
  'bookmarks.json': {
    bookmarkLabel: ([items]) => items.map(bookmarks.bookmarkLabel),
    visibleBookmarks: ([stored, items]) => bookmarks.visibleBookmarks(stored, items),
    readingSpot: ([rows, top]) => bookmarks.readingSpot(rows, top),
    previousBookmark: ([marks, ids, spot]) => bookmarks.previousBookmark(marks, ids, spot),
    // ops on the real bookmarks-store.ts, fresh: ['add', sid, bookmark, [itemId order]] |
    // ['remove', sid, itemId] | ['prune', [liveSid]]; returns bySession after each op.
    store: ([ops]) => {
      useBookmarksStore.setState({ bySession: {} });
      return ops.map(([op, a, b, c]) => {
        const st = useBookmarksStore.getState();
        if (op === 'add') st.add(a, b, new Map(c.map((id, i) => [id, i])));
        else if (op === 'remove') st.remove(a, b);
        else st.prune(new Set(a));
        return useBookmarksStore.getState().bySession;
      });
    },
  },
  'new-session.json': {
    newSessionTargets: ([input]) => newSession.newSessionTargets(input),
    rankTargets: ([q, input]) => newSession.rankTargets(q, newSession.newSessionTargets(input)),
    keepsPaletteOpen: ([keys]) => keys.map(newSession.keepsPaletteOpen),
  },
  'title-bar.json': {
    sessionStatus: ([s, done]) => titleBar.sessionStatus(s, done),
    pillStatus: ([s, done, busy]) => titleBar.pillStatus(s, done, busy),
    laneOf: ([s, done, seenExited]) => laneOf(s, done, seenExited),
    engineStatus: ([pushes]) => pushes.map(titleBar.engineStatus),
    connectionBanner: ([statuses]) => statuses.map(titleBar.connectionBanner),
    reconnectPlan: () => titleBar.reconnectPlan(),
  },
  'roster.json': {
    activeSessions: ([sessions, a, exclude]) => {
      const r = roster.activeSessions(sessions, a, exclude);
      return { needs: r.needs.map((s) => s.id), running: r.running.map((s) => s.id), scheduled: r.scheduled.map((s) => s.id) };
    },
    statusOf: ([s, done, active]) => roster.statusOf(s, done, active),
    rosterModel: ([sessions, a, chars, current]) => roster.rosterModel(sessions, a, chars, current),
    reasonOf: ([s, done]) => roster.reasonOf(s, done),
    runningBar: ([sessions, a, chars, lastViewed, current, onBoard]) => roster.runningBar(sessions, a, chars, lastViewed, current, onBoard),
    recentCardsShown: ([cases]) => cases.map(([w, n]) => roster.recentCardsShown(w, n)),
    rosterToggle: ([sessions, a, current, visible]) => roster.rosterToggle(sessions, a, current, visible),
    clampRosterWidth: ([cases]) => cases.map(([w, ww]) => roster.clampRosterWidth(w, ww)),
    characterTitle: ([cs]) => cs.map(roster.characterTitle),
  },
  'board.json': {
    countsLabel: ([cs]) => cs.map(board.countsLabel),
    boardModel: ([input]) => board.boardModel(input),
    idleSplit: ([cs]) => cs.map(([active, idle, searching, showAll]) => board.idleSplit(active, idle, searching, showAll)),
    pinsLimit: ([cs]) => cs.map(([w, n, expanded]) => board.pinsLimit(w, n, expanded)),
    fitCount: ([cs]) => cs.map(([widths, gap, moreW, avail]) => board.fitCount(widths, gap, moreW, avail)),
    boardFilters: ([sessions, a]) => board.boardFilters(sessions, a),
    boardButtonTitle: ([cs]) => cs.map(([open, n]) => board.boardButtonTitle(open, n)),
    pinnedMetas: ([sessions, pinned]) => board.pinnedMetas(sessions, pinned),
    // view-prefs-store.ts itself: togglePin / toggleUnread / rememberPinned / pruneSessions.
    viewPrefsOps: ([state, ops]) => {
      useViewPrefsStore.setState({ pinnedSessions: {}, pinnedMeta: {}, unreadSessions: {}, sessionTag: {}, lastViewed: {}, ...state });
      const st = () => useViewPrefsStore.getState();
      for (const [op, a] of ops) {
        if (op === 'togglePin') st().togglePin(a);
        else if (op === 'toggleUnread') st().toggleUnread(a);
        else if (op === 'rememberPinned') st().rememberPinned(a);
        else if (op === 'pruneSessions') st().pruneSessions(new Set(a));
      }
      // sessionTag left out: tags are dropped from the rewrite (PLAN D21).
      const { pinnedSessions, pinnedMeta, unreadSessions, lastViewed } = st();
      return { pinnedSessions, pinnedMeta, unreadSessions, lastViewed };
    },
  },
  'navigation.json': {
    paletteCommands: ([has]) => nav.paletteCommands(has),
    rankPalette: ([q, items]) => nav.rankPalette(q, items),
    keepsOpen: ([keys]) => keys.map(nav.keepsOpen),
    paletteKey: ([cs]) => cs.map(([step, key, q]) => nav.paletteKey(step, key, q)),
    paletteChrome: ([cs]) => cs.map(([step, scope]) => nav.paletteChrome(step, scope)),
    switcher: ([sessions, captures, q]) => nav.switcher(sessions, captures, q),
  },
  'characters.json': {
    toAnimal: ([looks]) => looks.map(toAnimal),
    characterLabel: ([cs]) => cs.map(characterLabel),
    // The persisted value (zustand persist: { state, version }) is loaded through
    // the store's own migrate; returns the state it ends up with and what it writes back.
    migrate: ([persisted]) => {
      localStorage.setItem('agent-studio.characters', JSON.stringify(persisted));
      useCharactersStore.persist.rehydrate();
      const { characters, assignments } = useCharactersStore.getState();
      return { characters, assignments, stored: JSON.parse(localStorage.getItem('agent-studio.characters')) };
    },
    adoptAgentSessions: ([state, sessions]) => {
      useCharactersStore.setState({ characters: state.characters, assignments: state.assignments });
      useCharactersStore.getState().adoptAgentSessions(sessions);
      return useCharactersStore.getState().assignments;
    },
    // The store's actions applied in order (CHAR-003/004, AGENT-001/005). New
    // ids come out as "new-1", "new-2"… and a random look as "<random>" (never
    // the owl: checked here), so the result is deterministic. Ops: ["add", init],
    // ["update", id, patch], ["remove", id], ["assign", sid, id|null],
    // ["duplicate", id] (CharactersDialog: everything but the id, name "<name> 2"
    // or ""), ["removeAgent", agentId, host] (DeleteAgentDialog forget()).
    storeOps: ([state, ops]) => {
      useCharactersStore.setState({ characters: state.characters, assignments: state.assignments });
      const ids = new Map();
      const random = new Set(); // ids whose look was picked at random (an add without a look)
      const st = () => useCharactersStore.getState();
      // Ops refer to new characters by their normalized id ("new-1").
      const real = (id) => [...ids].find(([, n]) => n === id)?.[0] ?? id;
      for (const [op, a, b] of ops) {
        if (op === 'add') {
          const id = st().addCharacter(a ?? {});
          ids.set(id, `new-${ids.size + 1}`);
          if (!a?.look) random.add(id);
        } else if (op === 'update') {
          st().updateCharacter(real(a), b);
          if (b.look) random.delete(real(a));
        } else if (op === 'remove') st().removeCharacter(real(a));
        else if (op === 'assign') st().assign(a, b && real(b));
        else if (op === 'duplicate') {
          const { id: _id, ...fields } = st().characters.find((c) => c.id === real(a));
          const id = st().addCharacter({ ...fields, name: fields.name ? `${fields.name} 2` : '' });
          ids.set(id, `new-${ids.size + 1}`);
          if (random.has(real(a))) random.add(id);
        } else if (op === 'removeAgent') {
          for (const c of st().characters) if (c.agent?.id === a && (c.agent.host ?? null) === b) st().removeCharacter(c.id);
        }
      }
      if (st().characters.some((c) => random.has(c.id) && c.look === 'owl')) throw new Error('a random look picked the owl');
      const norm = (id) => ids.get(id) ?? id;
      return {
        characters: st().characters.map((c) => ({ ...c, id: norm(c.id), look: random.has(c.id) ? '<random>' : c.look })),
        assignments: Object.fromEntries(Object.entries(st().assignments).map(([k, v]) => [k, norm(v)])),
      };
    },
  },
  'agents.json': {
    addFolder: ([folders, typed]) => agents.addFolder(folders, typed),
    settingsChanged: ([agent, edit]) => agents.settingsChanged(agent, edit),
    settingsTexts: ([agent, host, changed]) => agents.settingsTexts(agent, host, changed),
    trashOf: ([homes]) => homes.map(agents.trashOf),
    deleteTexts: ([agent, host, missing]) => agents.deleteTexts(agent, host, missing),
    ipcError: ([msgs]) => msgs.map(agents.ipcError),
    newAgent: ([form]) => agents.newAgent(form),
    accountPicker: ([accounts, value, host]) => agents.accountPicker(accounts, value, host),
    charactersDialog: ([chars, selectedId]) => agents.charactersDialog(chars, selectedId),
    characterMenu: ([characters, current]) => agents.characterMenu(characters, current),
    sessionMenu: ([s, st]) => agents.sessionMenu(s, st),
    gearMenu: () => agents.gearMenu(),
    agentRowMenu: () => agents.agentRowMenu(),
    teamMenu: () => agents.teamMenu(),
    about: ([version]) => agents.about(version),
  },
  // electron-export.ts: the snapshot from a localStorage map (missing keys →
  // null) and what decides a rewrite.
  'electron-export.json': {
    buildElectronExport: ([storage, appVersion, now]) => buildElectronExport((k) => (k in storage ? storage[k] : null), appVersion, now),
    exportKey: ([storage]) => exportKey(buildElectronExport((k) => (k in storage ? storage[k] : null), '', 0)),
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
