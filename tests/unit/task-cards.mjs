// Task-update cards (CHAT-023) and the "Open task" route (AGENT-007, NAV-017).
// The card's texts are inline in a React component, transcribed here — keep in
// step with:
//   AppMessageCard.tsx  STATUS_LABEL, StepIcon, useTaskSession, TaskUpdateCard
//                       texts (title tooltip, chip, empty reply, "…" and cut
//                       notes, interrupted / error / waiting lines, "N steps",
//                       "N earlier steps"), the system line ("Agent Studio")
// The parser (acp/app-messages.ts) is the real one. The Rust port
// (app-rs/crates/core/src/app_messages.rs) runs the same fixture:
// docs/rewrite/fixtures/app-messages.json.

const STATUS_LABEL = {
  done: 'Finished its turn',
  waiting: 'Needs you',
  exited: 'Session ended',
  failed: 'Failed',
};

// StepIcon: the Lucide icon per step status.
const stepIcon = (status) =>
  status === 'completed' ? 'check' : status === 'failed' ? 'x' : status === 'cancelled' ? 'circle-slash' : 'loader-circle';

const plural = (n, word) => `${n} ${word}${n === 1 ? '' : 's'}`;

/** What TaskUpdateCard draws for one update (texts and icons; folding is layout). */
export function taskCardView(u) {
  const earlier = u.stepCount - u.steps.length;
  return {
    titleTip: `Task ${u.taskId}`,
    chip: STATUS_LABEL[u.status],
    empty: u.reply ? null : 'No reply text in its latest turn.',
    leadNote: u.reply && u.clippedStart ? '…' : null,
    cutNote: u.reply && u.replyCut > 0 ? `Reply cut here (${u.replyCut.toLocaleString('en-US')} more characters in the task).` : null,
    interrupted: u.interrupted ? 'The turn was interrupted.' : null,
    error: u.error ?? null,
    waiting: u.waitingOn,
    stepsLabel: u.steps.length > 0 ? plural(u.stepCount, 'step') : null,
    earlierLabel: u.steps.length > 0 && earlier > 0 ? plural(earlier, 'earlier step') : null,
    steps: u.steps.map((s) => ({ title: s.title, icon: stepIcon(s.status) })),
  };
}

/** The whole app message as drawn: a system line, or one card per update. */
export function appMessageView(msg) {
  if (!msg) return null;
  if (msg.kind === 'system') return { kind: 'system', from: 'Agent Studio', text: msg.text };
  return { kind: 'tasks', cards: msg.updates.map(taskCardView) };
}

/** useTaskSession: the task's own session among the agent's (same agent as
 *  the chat the card was posted in; any agent when that chat has none). */
export function taskSession(sessions, chatSid, taskId) {
  const chat = sessions.find((x) => x.id === chatSid);
  const hit = sessions.find((x) => x.agentTask === taskId && (!chat?.agentId || x.agentId === chat.agentId));
  return hit?.id ?? null;
}
