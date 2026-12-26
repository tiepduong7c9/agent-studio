// The composer's decision logic (COMP-001…COMP-007, CMD-001…CMD-004, the
// Mention half of CHAT-021). In the Electron app this logic is written inline
// in src/renderer/src/components/AcpThread.tsx (not exported), so it is
// transcribed here expression by expression, with the line it comes from —
// keep the two in step. drafts-store.ts and command-history.ts are real
// modules and are driven directly (see subjects.mjs). The Rust port
// (app-rs/crates/core/src/composer.rs) runs the same fixture:
// docs/rewrite/fixtures/composer.json.

// AcpThread.tsx BUILTIN_COMMANDS
export const BUILTIN_COMMANDS = [
  { name: 'new', description: 'Start a new conversation' },
  { name: 'clear', description: 'Start a new conversation' },
  { name: 'resume', description: 'Resume a past conversation in this folder' },
];

// `commands`: built-ins first, then the agent's advertised ones (deduped by name).
export function mergeCommands(agent) {
  const seen = new Set(BUILTIN_COMMANDS.map((c) => c.name));
  return [...BUILTIN_COMMANDS, ...(agent ?? []).filter((c) => !seen.has(c.name))];
}

// `cmdQuery`: the draft is a single "/token" (no whitespace yet).
export const cmdQuery = (draft) => /^\/(\S*)$/.exec(draft)?.[1]?.toLowerCase() ?? null;

// `cmdSuggestions`: recent first (by recency), the rest alphabetically; max 8.
export function cmdSuggestions(draft, agentCommands, recent) {
  const q = cmdQuery(draft);
  const commands = mergeCommands(agentCommands);
  if (q == null || commands.length === 0) return [];
  const rank = (name) => {
    const i = recent.indexOf(name);
    return i === -1 ? recent.length + 1 : i;
  };
  return commands
    .filter((c) => c.name.toLowerCase().includes(q))
    .sort((a, b) => rank(a.name) - rank(b.name) || a.name.localeCompare(b.name))
    .slice(0, 8);
}

// `mentionQuery`: an "@" starting a word at the end of the draft.
export const mentionQuery = (draft) => /(?:^|\s)@([^\s@]*)$/.exec(draft)?.[1]?.toLowerCase() ?? null;

// `mentionSuggestions`: name or description contains the query; project skills
// before personal (host) ones, then by name; max 8.
export function mentionSuggestions(draft, skills) {
  const q = mentionQuery(draft);
  if (q == null) return [];
  return skills
    .filter((s) => s.name.toLowerCase().includes(q) || s.description.toLowerCase().includes(q))
    .sort((a, b) => (a.scope === b.scope ? a.name.localeCompare(b.name) : a.scope === 'project' ? -1 : 1))
    .slice(0, 8);
}

// `applyMention`: replace the "@…" token at the end with "@<name> ".
export const applyMention = (draft, name) => draft.replace(/@[^\s@]*$/, `@${name} `);

// `mentionSelection`: append the selection as a "> " quote and a blank line.
export function quoteSelection(draft, selection) {
  const quote = selection.split('\n').map((l) => `> ${l}`).join('\n');
  const sep = !draft ? '' : draft.endsWith('\n\n') ? '' : draft.endsWith('\n') ? '\n' : '\n\n';
  return `${draft}${sep}${quote}\n\n`;
}

// `promptHistory`: the thread's user items, trimmed, minus empty, "<…" and
// "[Agent Studio] …" ones (app notices are not the user's prompts; CHAT-022 —
// agreed 2026-12-26, the Electron app gets the same change separately).
export function promptHistory(items) {
  const out = [];
  for (const it of items) {
    if (it.kind !== 'user') continue;
    const t = it.text.trim();
    if (t && !t.startsWith('<') && !t.startsWith('[Agent Studio]')) out.push(t);
  }
  return out;
}

// `caretOnFirstLine` / `caretOnLastLine` (selectionStart/End as offsets).
export const caretOnFirstLine = (value, start, end) => start === end && !value.slice(0, start).includes('\n');
export const caretOnLastLine = (value, start, end) => start === end && !value.slice(end).includes('\n');

// `recallHistory` with navPos/draftStash. `steps` are fed in order:
// { type: draft } = the user typed (onChange: navPos = 0, draft = text);
// { key: 'up' | 'down' } = an arrow on the first/last line. Returns, per step,
// { consumed, draft, pos }.
export function historyWalk(hist, steps) {
  let pos = 0;
  let stash = '';
  let draft = '';
  const out = [];
  for (const st of steps) {
    if (st.type != null) {
      pos = 0;
      draft = st.type;
      out.push({ consumed: false, draft, pos });
      continue;
    }
    const dir = st.key === 'up' ? 1 : -1;
    let consumed;
    if (hist.length === 0) consumed = false;
    else if (dir === 1 && pos >= hist.length) consumed = true;
    else if (dir === -1 && pos === 0) consumed = false;
    else {
      if (dir === 1) {
        if (pos === 0) stash = draft;
        pos += 1;
      } else pos -= 1;
      draft = pos === 0 ? stash : hist[hist.length - pos];
      consumed = true;
    }
    out.push({ consumed, draft, pos });
  }
  return out;
}

// `runText`: what Enter / Send does with the draft.
export function submitAction(raw, attachments) {
  const text = raw.trim();
  if (!text && attachments === 0) return { action: 'none' };
  if (!attachments && (text === '/new' || text === '/clear')) return { action: 'newConversation' };
  // parseResume (resume-command.ts)
  const m = attachments ? null : /^\/resume(?:\s+([\s\S]*))?$/.exec(text);
  if (m) return { action: 'resume', arg: (m[1] ?? '').trim() };
  const out = { action: 'prompt', text };
  if (text.startsWith('/')) out.record = text.slice(1).split(/\s+/)[0];
  return out;
}

// `applyCommand` (Enter / click) and `completeCommand` (Tab).
export const applyCommand = (c) => (c.input ? { draft: `/${c.name} ` } : { run: `/${c.name}` });
export const completeCommand = (c) => ({ draft: `/${c.name} ` });

// The textarea's onKeyDown, in its order. ctx: { shift, working, popup:
// 'resume' | 'mention' | 'cmd' | null, caretFirst, caretLast }. Returns the
// action name; 'history-older' / 'history-newer' fall back to the default caret
// move when recallHistory doesn't consume the key, and 'resume-enter' is the
// send path (runText → submitResume).
export function keyAction(key, ctx) {
  if (ctx.popup === 'resume') {
    if (key === 'down') return 'resume-next';
    if (key === 'up') return 'resume-prev';
    if (key === 'escape') return 'resume-close-clear';
  }
  if (ctx.popup === 'mention') {
    if (key === 'down') return 'mention-next';
    if (key === 'up') return 'mention-prev';
    if (key === 'enter' || key === 'tab') return 'mention-pick';
    if (key === 'escape') return 'mention-close';
  }
  if (ctx.popup === 'cmd') {
    if (key === 'down') return 'cmd-next';
    if (key === 'up') return 'cmd-prev';
    if (key === 'enter') return 'cmd-apply';
    if (key === 'tab') return 'cmd-complete';
    if (key === 'escape') return 'cmd-close';
  }
  if (key === 'up' && ctx.caretFirst) return 'history-older';
  if (key === 'down' && ctx.caretLast) return 'history-newer';
  if (key === 'escape' && ctx.working) return 'cancel';
  if (key === 'enter' && !ctx.shift) return 'send';
  return 'default';
}
