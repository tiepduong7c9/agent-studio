// Prompts the app (not the user) sent into a session start with "[Agent Studio]".
// The engine's task-update notices (engine/src/acp/task-notice.ts) also carry
// their data in the text block's _meta.agentStudio.notices; when that is missing
// (a conversation reloaded from Claude's own history, or a message from an older
// engine) the text is parsed instead. Pure, so scripts/check-app-messages.mjs
// can run it.

export type TaskUpdateStatus = 'done' | 'waiting' | 'exited' | 'failed'

export interface TaskUpdateStep { title: string; status: string }

export interface TaskUpdate {
  taskId: string
  title: string
  status: TaskUpdateStatus
  /** The task's final reply (markdown). */
  reply: string
  /** Characters cut from the end of the reply (0 = complete). */
  replyCut: number
  /** The reply starts mid-text (an older engine cut its middle out). */
  clippedStart?: boolean
  waitingOn: string[]
  error?: string
  interrupted?: boolean
  /** The most recent tool calls of the turn. */
  steps: TaskUpdateStep[]
  /** All tool calls in the turn (>= steps.length). */
  stepCount: number
}

export type AppMessage =
  | { kind: 'tasks'; updates: TaskUpdate[] }
  | { kind: 'system'; text: string }

export const APP_PREFIX = '[Agent Studio]'
const META_KEY = 'agentStudio'
const STATUSES: TaskUpdateStatus[] = ['done', 'waiting', 'exited', 'failed']

const isStr = (v: unknown): v is string => typeof v === 'string'

function fromMeta(meta: unknown): TaskUpdate[] | null {
  const notices = (meta as Record<string, { notices?: unknown } | undefined> | null | undefined)?.[META_KEY]?.notices
  if (!Array.isArray(notices) || !notices.length) return null
  const out: TaskUpdate[] = []
  for (const n of notices as Record<string, unknown>[]) {
    if (!n || n.kind !== 'task' || !isStr(n.taskId) || !isStr(n.title)) return null
    const steps = Array.isArray(n.steps)
      ? (n.steps as Record<string, unknown>[]).filter((s) => s && isStr(s.title)).map((s) => ({ title: s.title as string, status: isStr(s.status) ? s.status : '' }))
      : []
    out.push({
      taskId: n.taskId,
      title: n.title,
      status: STATUSES.includes(n.status as TaskUpdateStatus) ? (n.status as TaskUpdateStatus) : 'done',
      reply: isStr(n.reply) ? n.reply : '',
      replyCut: typeof n.replyCut === 'number' ? n.replyCut : 0,
      waitingOn: Array.isArray(n.waitingOn) ? n.waitingOn.filter(isStr) : [],
      ...(isStr(n.error) ? { error: n.error } : {}),
      ...(n.interrupted === true ? { interrupted: true } : {}),
      steps,
      stepCount: Math.max(typeof n.stepCount === 'number' ? n.stepCount : 0, steps.length)
    })
  }
  return out
}

// "Task <id> ("<title>") <what>." — the new header, or the old one ending in " Latest:".
const HEADER = /^Task (\S+) \("(.*)"\) (finished its turn with an error|finished its turn|is waiting for the user|stopped \(its session ended\))\.( Latest:)?[ \t]*$/gm
const STATUS_OF: Record<string, TaskUpdateStatus> = {
  'finished its turn with an error': 'failed',
  'finished its turn': 'done',
  'is waiting for the user': 'waiting',
  'stopped (its session ended)': 'exited'
}

const WAITING = /^Waiting for the user to (approve|answer): /
const CUT = /^\[Reply cut here: (\d+) more characters\b.*\]$/
const STEPS_HEAD = /\n\n(Steps:|Recent steps \(last (\d+) of (\d+)\):)\n((?:- .*(?:\n|$))+)\s*$/

/** A section in the current format: Reply, then notes, then a steps list. */
function parseCurrent(u: TaskUpdate, body: string): void {
  let rest = `\n\n${body}`
  const steps = rest.match(STEPS_HEAD)
  if (steps) {
    rest = rest.slice(0, steps.index)
    for (const line of steps[4].split('\n')) {
      const m = line.match(/^- (.*?)(?: \((\w+)\))?$/)
      if (m) u.steps.push({ title: m[1], status: m[2] ?? 'completed' })
    }
    u.stepCount = steps[3] ? Number(steps[3]) : u.steps.length
  }
  // Trailing one-line notes, from the end back to the reply.
  const paras = rest.replace(/^\n\n/, '').split('\n\n')
  while (paras.length > 1) {
    const p = paras[paras.length - 1]
    if (WAITING.test(p) && !p.includes('\n')) u.waitingOn.unshift(p)
    else if (p.startsWith('Error: ')) u.error = p.slice(7)
    else if (p === '(The turn was interrupted.)') u.interrupted = true
    else if (CUT.test(p)) u.replyCut = Number(p.match(CUT)![1])
    else break
    paras.pop()
  }
  const reply = paras.join('\n\n')
  u.reply = reply.startsWith('Reply:\n') ? reply.slice(7).trim() : ''
}

/** A section in the old format: "Assistant: …", "  • tool (status)", notes, middle cuts. */
function parseLegacy(u: TaskUpdate, body: string): void {
  const segments: { text: string; clippedStart: boolean }[] = []
  let cur: { text: string; clippedStart: boolean } | null = null
  for (const line of body.split('\n')) {
    let m: RegExpMatchArray | null
    if ((m = line.match(/^\s*• (.*) \((\w+)\)$/))) {
      u.steps.push({ title: m[1], status: m[2] })
      cur = null
    } else if (line.startsWith('Assistant: ')) {
      cur = { text: line.slice(11), clippedStart: false }
      segments.push(cur)
    } else if (/^… \[\d+ characters omitted\] …$/.test(line)) {
      cur = { text: '', clippedStart: true }
      segments.push(cur)
    } else if (WAITING.test(line)) {
      u.waitingOn.push(line)
    } else if (line.startsWith('Error: ')) {
      u.error = line.slice(7)
    } else if (line === '(turn interrupted)') {
      u.interrupted = true
    } else if (cur) {
      cur.text += (cur.text ? '\n' : '') + line
    }
  }
  const last = [...segments].reverse().find((s) => s.text.trim())
  u.reply = last?.text.trim() ?? ''
  if (last?.clippedStart) u.clippedStart = true
  u.stepCount = u.steps.length
}

function fromText(body: string): TaskUpdate[] | null {
  const heads = [...body.matchAll(HEADER)]
  if (!heads.length || heads[0].index !== 0) return null
  return heads.map((h, i) => {
    const end = i + 1 < heads.length ? heads[i + 1].index! : body.length
    const section = body.slice(h.index! + h[0].length, end).replace(/\n+---\s*$/, '').replace(/^\n+/, '').trimEnd()
    const u: TaskUpdate = { taskId: h[1], title: h[2], status: STATUS_OF[h[3]], reply: '', replyCut: 0, waitingOn: [], steps: [], stepCount: 0 }
    if (h[4]) parseLegacy(u, section)
    else parseCurrent(u, section)
    return u
  })
}

/** What an app-sent prompt says, or null for a prompt the user wrote. */
export function parseAppMessage(text: string, meta?: unknown): AppMessage | null {
  const fromData = fromMeta(meta)
  if (fromData) return { kind: 'tasks', updates: fromData }
  if (!text.startsWith(APP_PREFIX)) return null
  const body = text.slice(APP_PREFIX.length).trim()
  const updates = fromText(body)
  return updates ? { kind: 'tasks', updates } : { kind: 'system', text: body }
}
