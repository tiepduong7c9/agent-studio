// The message an agent's front chat gets when one of its tasks finishes a turn
// or stops for the user (agent-tasks.ts). Two readers:
//
// - The agent model reads the text. It leads with the task's final reply, whole
//   up to REPLY_MAX and cut at the end on a line boundary if longer, then lists
//   the last few tool steps.
// - The app reads the same notices from the text block's _meta[NOTICE_META_KEY]
//   and draws them as task-update cards (src/renderer/src/acp/app-messages.ts).
//
// Pure: no I/O, so scripts/check-task-notice.mjs can run it directly.

import type { LatestTurn } from './transcript.js';

export type TaskNoticeStatus = 'done' | 'waiting' | 'exited' | 'failed';

export interface TaskNoticeStep { title: string; status: string }

export interface TaskNotice {
  kind: 'task';
  taskId: string;
  title: string;
  status: TaskNoticeStatus;
  /** The task's final reply in its latest turn, capped at REPLY_MAX. */
  reply: string;
  /** Characters cut from the end of the reply (0 = complete). */
  replyCut: number;
  /** What the task is waiting on (an approval, a question). */
  waitingOn: string[];
  error?: string;
  interrupted?: boolean;
  /** The last STEPS_MAX tool calls of the turn. */
  steps: TaskNoticeStep[];
  /** All tool calls in the turn. */
  stepCount: number;
}

/** Key under the prompt text block's _meta that carries the notices. */
export const NOTICE_META_KEY = 'agentStudio';
export const MESSAGE_PREFIX = '[Agent Studio] ';
export const REPLY_MAX = 4000;
export const STEPS_MAX = 8;
const STEP_TITLE_MAX = 140;
const NOTICE_SEPARATOR = '\n\n---\n\n';

/**
 * Cuts `text` to at most `max` characters at the end, on a line boundary when
 * there is one in the last 40% (else a word boundary), closing a code fence the
 * cut left open. `cut` is how many characters were dropped.
 */
export function cutAtEnd(text: string, max: number): { text: string; cut: number } {
  const t = text.trim();
  if (t.length <= max) return { text: t, cut: 0 };
  const floor = Math.floor(max * 0.6);
  let end = t.lastIndexOf('\n', max);
  if (end < floor) {
    const space = t.lastIndexOf(' ', max);
    end = space >= floor ? space : max;
  }
  let kept = t.slice(0, end).trimEnd();
  const fences = kept.match(/^\s*(```|~~~)/gm)?.length ?? 0;
  if (fences % 2) kept += '\n```';
  return { text: kept, cut: t.length - end };
}

const oneLine = (s: string, max: number): string => {
  const t = s.replace(/\s+/g, ' ').trim();
  return t.length > max ? `${t.slice(0, max - 1)}…` : t;
};

export function makeTaskNotice(o: {
  taskId: string;
  title: string;
  status: 'done' | 'waiting' | 'exited';
  turn: LatestTurn | null;
}): TaskNotice {
  const turn = o.turn;
  const { text, cut } = cutAtEnd(turn?.reply ?? '', REPLY_MAX);
  const steps = (turn?.steps ?? []).slice(-STEPS_MAX).map((s) => ({ title: oneLine(s.title, STEP_TITLE_MAX), status: s.status }));
  return {
    kind: 'task',
    taskId: o.taskId,
    title: o.title,
    status: o.status === 'done' && turn?.error ? 'failed' : o.status,
    reply: text,
    replyCut: cut,
    waitingOn: turn?.pending ?? [],
    ...(turn?.error ? { error: turn.error } : {}),
    ...(turn?.interrupted ? { interrupted: true } : {}),
    steps,
    stepCount: turn?.steps.length ?? 0,
  };
}

const STATUS_TEXT: Record<TaskNoticeStatus, string> = {
  done: 'finished its turn',
  waiting: 'is waiting for the user',
  exited: 'stopped (its session ended)',
  failed: 'finished its turn with an error',
};

/** `Task <id> ("<title>") finished its turn.` */
export function noticeHeader(n: TaskNotice): string {
  return `Task ${n.taskId} ("${n.title}") ${STATUS_TEXT[n.status]}.`;
}

/** The reply, then errors / what it waits on, then recent steps. */
export function noticeBody(n: TaskNotice): string {
  const out: string[] = [];
  if (n.reply) {
    out.push(`Reply:\n${n.reply}`);
    if (n.replyCut) out.push(`[Reply cut here: ${n.replyCut} more characters. read_task shows all of it.]`);
  } else {
    out.push('Reply: (no text in its latest turn)');
  }
  if (n.interrupted) out.push('(The turn was interrupted.)');
  if (n.error) out.push(`Error: ${n.error}`);
  for (const w of n.waitingOn) out.push(w);
  if (n.steps.length) {
    const label = n.stepCount > n.steps.length ? `Recent steps (last ${n.steps.length} of ${n.stepCount}):` : 'Steps:';
    out.push([label, ...n.steps.map((s) => `- ${s.title}${s.status === 'completed' ? '' : ` (${s.status})`}`)].join('\n'));
  }
  return out.join('\n\n');
}

export function taskNoticeText(n: TaskNotice): string {
  return `${noticeHeader(n)}\n\n${noticeBody(n)}`;
}

/** The prompt block that delivers queued notices: text for the model, _meta for the app. */
export function noticesBlock(notices: TaskNotice[]): { type: 'text'; text: string; _meta: Record<string, unknown> } {
  return {
    type: 'text',
    text: MESSAGE_PREFIX + notices.map(taskNoticeText).join(NOTICE_SEPARATOR),
    _meta: { [NOTICE_META_KEY]: { notices } },
  };
}
