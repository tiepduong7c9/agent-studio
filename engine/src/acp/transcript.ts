// Folds a session's event history into plain-text turns, for an agent reading
// what one of its task sessions has been doing (agent-tasks.ts). The app's own
// copy for the controller tools lives in src/main/studio-tools.ts.

import type { AcpEvent } from './types.js';

const MAX_TEXT = 4000;

export function clip(text: string, max = MAX_TEXT): string {
  const t = text.trim();
  if (t.length <= max) return t;
  const half = Math.floor(max / 2);
  return `${t.slice(0, half)}\n… [${t.length - max} characters omitted] …\n${t.slice(-half)}`;
}

const blockText = (blocks: unknown): string =>
  Array.isArray(blocks) ? blocks.map((b: any) => (typeof b?.text === 'string' ? b.text : '')).join('') : '';

interface Turn { user: string; parts: string[]; pending: string[] }

function turnsOf(events: AcpEvent[]): Turn[] {
  const turns: Turn[] = [];
  let cur: Turn | null = null;
  let text = '';
  const tools = new Map<string, { title: string; status: string; at: number }>();
  const flush = () => {
    if (cur && text.trim()) cur.parts.push(`Assistant: ${clip(text)}`);
    text = '';
  };
  for (const e of events) {
    if (e.type === 'acp_user') {
      flush();
      cur = { user: blockText(e.blocks), parts: [], pending: [] };
      turns.push(cur);
      continue;
    }
    if (!cur) continue;
    if (e.type === 'acp_update') {
      const u = e.update || {};
      if (u.sessionUpdate === 'agent_message_chunk') text += u.content?.text ?? '';
      else if (u.sessionUpdate === 'tool_call' || u.sessionUpdate === 'tool_call_update') {
        const known = tools.get(u.toolCallId);
        if (known) {
          if (u.title) known.title = u.title;
          if (u.status) known.status = u.status;
          cur.parts[known.at] = `  • ${known.title} (${known.status})`;
        } else {
          flush();
          const t = { title: u.title || 'Tool', status: u.status || 'pending', at: cur.parts.length };
          tools.set(u.toolCallId, t);
          cur.parts.push(`  • ${t.title} (${t.status})`);
        }
      }
    } else if (e.type === 'acp_permission' && !e.resolved) {
      const what = e.request?.toolCall?.title || 'a tool call';
      cur.pending.push(`Waiting for the user to approve: ${what}`);
    } else if (e.type === 'acp_elicitation' && !e.resolved) {
      cur.pending.push(`Waiting for the user to answer: ${e.request?.message || 'a question'}`);
    } else if (e.type === 'acp_error') {
      flush();
      cur.parts.push(`Error: ${e.message}`);
    } else if (e.type === 'acp_stop' && /cancel/i.test(e.stopReason || '')) {
      flush();
      cur.parts.push('(turn interrupted)');
    }
  }
  flush();
  return turns;
}

/** The last `count` turns, with the user's messages, replies and tool calls. */
export function formatTurns(events: AcpEvent[], count: number): string {
  const turns = turnsOf(events);
  if (!turns.length) return '(no conversation yet)';
  const shown = turns.slice(-count);
  const skipped = turns.length - shown.length;
  const body = shown.map((t, i) => [
    `--- turn ${skipped + i + 1} of ${turns.length} ---`, `Message: ${clip(t.user)}`, ...t.parts, ...t.pending,
  ].join('\n'));
  return [skipped ? `(${skipped} earlier turn${skipped === 1 ? '' : 's'} not shown)` : '', ...body].filter(Boolean).join('\n\n');
}

/** The latest turn's reply and anything it is waiting on. */
export function latestReply(events: AcpEvent[], max = MAX_TEXT): string {
  const turns = turnsOf(events);
  const t = turns[turns.length - 1];
  if (!t) return '(no conversation yet)';
  const lines = [...t.parts, ...t.pending];
  return lines.length ? clip(lines.join('\n'), max) : '(no reply yet)';
}

/** True when the latest turn is waiting on the user (a permission or question). */
export function isWaitingOnUser(events: AcpEvent[]): string | null {
  const turns = turnsOf(events);
  const t = turns[turns.length - 1];
  return t?.pending[0] ?? null;
}
