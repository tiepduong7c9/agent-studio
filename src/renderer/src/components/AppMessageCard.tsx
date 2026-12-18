// How a prompt the app sent into a chat is drawn (see acp/app-messages.ts):
// task-update notices as compact cards — the task's title, a status chip, an
// "Open task" button, its reply as markdown and its steps folded away — and any
// other "[Agent Studio]" message as a quiet system line, not a user bubble.

import { useLayoutEffect, useRef, useState } from 'react'
import type { ComponentType } from 'react'
import {
  AlertTriangle, Check, ChevronDown, ChevronRight, CircleSlash, Info, ListChecks, Loader2,
  ShieldQuestion, SquareArrowOutUpRight, X
} from 'lucide-react'
import { useSessionsStore } from '../acp/sessions-store'
import type { AppMessage, TaskUpdate, TaskUpdateStatus } from '../acp/app-messages'
import './AppMessageCard.css'

/** Window event asking the app to open a session's chat: detail = { sid }. */
export const OPEN_SESSION_EVENT = 'studio:open-session'

type MarkdownView = ComponentType<{ children: string }>

const STATUS_LABEL: Record<TaskUpdateStatus, string> = {
  done: 'Finished its turn',
  waiting: 'Needs you',
  exited: 'Session ended',
  failed: 'Failed'
}

// Reply height (px) before it folds behind "Show more".
const FOLD_PX = 220

function StepIcon({ status }: { status: string }) {
  if (status === 'completed') return <Check size={11} className="appmsg-step-icon ok" />
  if (status === 'failed') return <X size={11} className="appmsg-step-icon err" />
  if (status === 'cancelled') return <CircleSlash size={11} className="appmsg-step-icon" />
  return <Loader2 size={11} className="appmsg-step-icon" />
}

/** The task's own session among the agent's (same agent as the chat it was posted in). */
function useTaskSession(chatSid: string, taskId: string): string | null {
  return useSessionsStore((s) => {
    const chat = s.sessions.find((x) => x.id === chatSid)
    const hit = s.sessions.find((x) => x.agentTask === taskId && (!chat?.agentId || x.agentId === chat.agentId))
    return hit?.id ?? null
  })
}

function TaskUpdateCard({ u, chatSid, Markdown }: { u: TaskUpdate; chatSid: string; Markdown: MarkdownView }) {
  const taskSid = useTaskSession(chatSid, u.taskId)
  const bodyRef = useRef<HTMLDivElement>(null)
  const [tall, setTall] = useState(false)
  const [expanded, setExpanded] = useState(false)
  const [stepsOpen, setStepsOpen] = useState(false)
  useLayoutEffect(() => {
    const el = bodyRef.current
    if (el) setTall(el.scrollHeight > FOLD_PX + 40)
  }, [u.reply])
  const folded = tall && !expanded
  const earlier = u.stepCount - u.steps.length
  return (
    <div className={`appmsg-task ${u.status}`}>
      <div className="appmsg-task-head">
        <ListChecks size={14} className="appmsg-task-icon" />
        <span className="appmsg-task-title" title={`Task ${u.taskId}`}>{u.title}</span>
        <span className={`appmsg-chip ${u.status}`}>{STATUS_LABEL[u.status]}</span>
        {taskSid && (
          <button
            type="button"
            className="appmsg-open"
            title="Open the task's chat"
            onClick={() => window.dispatchEvent(new CustomEvent(OPEN_SESSION_EVENT, { detail: { sid: taskSid } }))}
          >
            <SquareArrowOutUpRight size={12} /> Open task
          </button>
        )}
      </div>
      {u.reply ? (
        <div ref={bodyRef} className={`appmsg-task-body acp-assistant${folded ? ' folded' : ''}`} style={folded ? { maxHeight: FOLD_PX } : undefined}>
          {u.clippedStart && <div className="appmsg-note">…</div>}
          <Markdown>{u.reply}</Markdown>
          {u.replyCut > 0 && <div className="appmsg-note">Reply cut here ({u.replyCut.toLocaleString()} more characters in the task).</div>}
        </div>
      ) : (
        <div className="appmsg-task-empty">No reply text in its latest turn.</div>
      )}
      {tall && (
        <button type="button" className="appmsg-more" onClick={() => setExpanded((v) => !v)}>
          {expanded ? 'Show less' : 'Show more'}
        </button>
      )}
      {u.interrupted && <div className="appmsg-line"><CircleSlash size={12} /> The turn was interrupted.</div>}
      {u.error && <div className="appmsg-line err"><AlertTriangle size={12} /> {u.error}</div>}
      {u.waitingOn.map((w, i) => (
        <div key={i} className="appmsg-line wait"><ShieldQuestion size={12} /> {w}</div>
      ))}
      {u.steps.length > 0 && (
        <div className="appmsg-steps">
          <button type="button" className="appmsg-steps-toggle" onClick={() => setStepsOpen((v) => !v)}>
            {stepsOpen ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
            {u.stepCount} step{u.stepCount === 1 ? '' : 's'}
          </button>
          {stepsOpen && (
            <ul>
              {earlier > 0 && <li className="appmsg-step earlier">{earlier} earlier step{earlier === 1 ? '' : 's'}</li>}
              {u.steps.map((s, i) => (
                <li key={i} className="appmsg-step"><StepIcon status={s.status} /><span>{s.title}</span></li>
              ))}
            </ul>
          )}
        </div>
      )}
    </div>
  )
}

export function AppMessageCard({ msg, chatSid, Markdown }: { msg: AppMessage; chatSid: string; Markdown: MarkdownView }) {
  if (msg.kind === 'system') {
    return (
      <div className="appmsg-system">
        <Info size={12} className="appmsg-system-icon" />
        <span className="appmsg-system-from">Agent Studio</span>
        <span className="appmsg-system-text">{msg.text}</span>
      </div>
    )
  }
  return (
    <div className="appmsg-tasks">
      {msg.updates.map((u, i) => <TaskUpdateCard key={`${u.taskId}-${i}`} u={u} chatSid={chatSid} Markdown={Markdown} />)}
    </div>
  )
}
