// Tool cards, diffs, thinking blocks, plan cards, permission and question
// cards (CHAT-013, TOOL-001…TOOL-006, PERM-001/002/003/005). In the Electron app
// this logic is written inline in src/renderer/src/components/AcpThread.tsx
// (not exported, and the file imports React), so it is transcribed here
// expression by expression, with the name it has there — keep the two in step.
// The Rust port (app-rs/crates/core/src/cards.rs) runs the same fixture:
// docs/rewrite/fixtures/tool-cards.json.

// buildThread.ts textOf
export function textOf(c) {
  if (!c) return '';
  if (typeof c.text === 'string') return c.text;
  return '';
}

// AcpThread.tsx TOOL_KIND / toolMeta: the icon is named after the lucide icon.
const TOOL_KIND = {
  read: { icon: 'file-text', verb: 'Read' },
  edit: { icon: 'pencil', verb: 'Edit' },
  delete: { icon: 'trash', verb: 'Delete' },
  move: { icon: 'folder-tree', verb: 'Move' },
  search: { icon: 'search', verb: 'Search' },
  execute: { icon: 'terminal', verb: 'Run' },
  fetch: { icon: 'globe', verb: 'Fetch' },
  think: { icon: 'brain-circuit', verb: 'Think' },
};
export function toolMeta(kind) {
  return (kind && TOOL_KIND[kind]) || { icon: 'wrench', verb: 'Tool' };
}

// AcpThread.tsx FILE_KINDS / displayTitle
const FILE_KINDS = new Set(['read', 'edit', 'delete', 'move']);
export function displayTitle(kind, title) {
  if (!kind || !FILE_KINDS.has(kind)) return title;
  return title.replace(/[^\s'"]*\/[^\s'"]+/g, (p) => p.split('/').pop() || p);
}

// AcpThread.tsx diffLines
export function diffLines(oldText, newText) {
  if (!oldText) return newText.split('\n').map((text) => ({ type: 'add', text }));
  if (!newText) return oldText.split('\n').map((text) => ({ type: 'del', text }));
  const a = oldText.split('\n'), b = newText.split('\n');
  const dp = Array.from({ length: a.length + 1 }, () => new Array(b.length + 1).fill(0));
  for (let i = a.length - 1; i >= 0; i--)
    for (let j = b.length - 1; j >= 0; j--)
      dp[i][j] = a[i] === b[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1]);
  const rows = [];
  let i = 0, j = 0;
  while (i < a.length && j < b.length) {
    if (a[i] === b[j]) { rows.push({ type: 'ctx', text: a[i] }); i++; j++; }
    else if (dp[i + 1][j] >= dp[i][j + 1]) { rows.push({ type: 'del', text: a[i] }); i++; }
    else { rows.push({ type: 'add', text: b[j] }); j++; }
  }
  while (i < a.length) rows.push({ type: 'del', text: a[i++] });
  while (j < b.length) rows.push({ type: 'add', text: b[j++] });
  return rows;
}

// AcpThread.tsx diffStat
export function diffStat(content) {
  let add = 0, del = 0, has = false;
  for (const c of content) {
    if (c.type !== 'diff') continue;
    has = true;
    for (const r of diffLines(c.oldText ?? '', c.newText ?? '')) {
      if (r.type === 'add') add++;
      else if (r.type === 'del') del++;
    }
  }
  return has ? { add, del } : null;
}

// ToolCard `hasContent`: a diff or any text block (TOOL-003: else no chevron).
export const hasContent = (content) => content.some((c) => c.type === 'diff' || textOf(c.content));

// ToolCard body: one section per diff or non-empty text block, in order.
export function toolSections(content) {
  const out = [];
  for (const c of content) {
    if (c.type === 'diff') out.push({ kind: 'diff', path: c.path || null, oldText: c.oldText ?? '', newText: c.newText ?? '' });
    else {
      const t = textOf(c.content);
      if (t) out.push({ kind: 'text', text: t });
    }
  }
  return out;
}

// ToolStatus: ok / err / run.
export const toolStatus = (status) => (status === 'completed' ? 'ok' : status === 'failed' || status === 'cancelled' ? 'err' : 'run');

// AcpThread.tsx ToolOutput: unwrap a single fence, split out system reminders.
export function toolOutput(text) {
  const fence = text.trim().match(/^```([\w+-]*)\n([\s\S]*?)\n?```$/);
  const lang = fence?.[1] || null;
  const body = fence ? fence[2] : text;
  const parts = body.split(/(<system-reminder>[\s\S]*?<\/system-reminder>)/g)
    .filter((p) => p !== '')
    .map((p) => ({ text: p, reminder: p.startsWith('<system-reminder>') }));
  return { lang, body, parts };
}

// AcpThread.tsx ThoughtBlock label (CHAT-013).
export function thoughtLabel(live, startedAt, endedAt) {
  const secs = startedAt != null && endedAt != null ? Math.max(1, Math.round((endedAt - startedAt) / 1000)) : null;
  return live ? 'Thinking…' : secs != null ? `Thought for ${secs}s` : 'Thinking';
}

// MessageList `thinking`: the "Working…" row is hidden while the last item is
// the live thought (CHAT-014). `liveThought` = the id of the pulsing thought.
export function workingRow(items, working) {
  let lastThoughtId;
  for (const it of items) if (it.kind === 'thought') lastThoughtId = it.id;
  const last = items[items.length - 1];
  const thinking = working && last?.kind === 'thought' && last.id === lastThoughtId;
  return { showWorking: working && !thinking, liveThought: working ? lastThoughtId ?? null : null };
}

// case 'plan': ✓ for completed (struck through), ○ otherwise (TOOL-006).
export const planEntries = (entries) => entries.map((en) => ({ done: en.status === 'completed', text: en.content }));

// case 'permission' planText: text blocks of the tool call, joined (PERM-003).
export function planText(request) {
  return (request.toolCall?.content ?? []).map((c) => textOf(c.content)).filter(Boolean).join('\n\n');
}

// case 'permission' buttons: one per option, plus "Reject" (no option) when
// none is a reject kind (PERM-001).
export function permissionActions(request) {
  const out = request.options.map((opt) => ({ label: opt.name, optionId: opt.optionId }));
  if (!request.options.some((o) => o.kind === 'reject_once' || o.kind === 'reject_always')) out.push({ label: 'Reject', optionId: null });
  return out;
}

// case 'permission' resolved line (PERM-002).
export function permissionResolved(request, resolved) {
  return resolved === '__cancelled__' ? 'Cancelled' : `Answered: ${request.options.find((o) => o.optionId === resolved)?.name ?? resolved}`;
}

// AcpThread.tsx optionDescription
const ASK_OPTION_META_KEY = '_claude/askUserQuestionOption';
export function optionDescription(o) {
  const meta = o._meta?.[ASK_OPTION_META_KEY];
  if (meta?.description) return meta.description;
  if (o.title && o.title.startsWith(`${o.const} — `)) return o.title.slice(o.const.length + 3);
  return undefined;
}

// ElicitationForm fields: radio group (single `oneOf`), checkbox group
// (array `anyOf`), else a text input with a placeholder (PERM-005).
export function formFields(request) {
  const props = request.requestedSchema?.properties ?? {};
  return Object.keys(props).map((k) => {
    const f = props[k];
    const single = Array.isArray(f.oneOf);
    const multi = f.type === 'array' && Array.isArray(f.items?.anyOf);
    const opts = single ? f.oneOf : multi ? f.items.anyOf : [];
    return {
      key: k,
      title: f.title || null,
      description: f.description || null,
      kind: single ? 'single' : multi ? 'multi' : 'text',
      options: opts.map((o) => ({ value: o.const, description: optionDescription(o) ?? null })),
      placeholder: !single && !multi ? f.title || f.description || '' : null,
    };
  });
}

// ElicitationForm `set` / `toggle`, fed in order; returns the submitted content.
// Steps: { set: [key, value] } | { toggle: [key, label] }.
export function formValues(steps) {
  let values = {};
  for (const st of steps) {
    if (st.set) {
      const [k, v] = st.set;
      values = { ...values, [k]: v };
    } else if (st.toggle) {
      const [k, label] = st.toggle;
      const arr = Array.isArray(values[k]) ? values[k] : [];
      values = { ...values, [k]: arr.includes(label) ? arr.filter((x) => x !== label) : [...arr, label] };
    }
  }
  return values;
}

// case 'elicitation' resolved line.
export const elicitationResolved = (resolved) =>
  resolved.action === 'accept' ? 'Answered' : resolved.action === 'decline' ? 'Skipped' : 'Cancelled';
