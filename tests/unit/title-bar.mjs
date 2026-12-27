// The title-bar session pill's status (WIN-005) and the chat's connection
// banner (CHAT-005). Inline in src/renderer/src/components/TitleBar.tsx
// (`sessionStatus`, the pill's status line while a session action runs) and
// AcpThread.tsx / App.tsx (the banner and `onEngineStatus` → EngineStatus),
// transcribed here — keep them in step. `relTime`, `sessionActivity` and
// `laneOf` are the real modules. The Rust port
// (app-rs/crates/core/src/session_ui.rs) runs the same fixture:
// docs/rewrite/fixtures/title-bar.json.

import { relTime, sessionActivity } from '../../src/renderer/src/session-format.ts';

// TitleBar.tsx sessionStatus.
export function sessionStatus(s, done) {
  if (s.status === 'exited') return { cls: 'needs', text: 'exited' };
  if (s.claudeStatus === 'waiting') return { cls: 'needs', text: 'needs you' };
  if (s.claudeStatus === 'working') return { cls: 'running', text: 'running' };
  if (done) return { cls: 'needs', text: 'done' };
  if (s.schedule) return { cls: 'scheduled', text: 'scheduled' };
  const t = relTime(sessionActivity(s));
  return { cls: 'idle', text: `${s.status === 'suspended' ? 'suspended' : 'idle'}${t ? ` · ${t}` : ''}` };
}

// SessionPill: `menu.busy ? { cls: 'idle', text: `${menu.busy}…` } : sessionStatus(s, done)`.
export const pillStatus = (s, done, busy) => (busy ? { cls: 'idle', text: `${busy}…` } : sessionStatus(s, done));

// App.tsx onEngineStatus: `connected ? 'connected' : permanent ? 'lost' : 'reconnecting'`.
export const engineStatus = ({ connected, permanent }) => (connected ? 'connected' : permanent ? 'lost' : 'reconnecting');

// src/main/acp-ipc.ts reconnect(): the wait before each attempt, without its
// 0–400 ms jitter: [500, 1000, 2000, 4000, 8000][min(attempt, 4)], at most 10
// attempts, then the host is reported `permanent` (lost).
export function reconnectPlan() {
  const MAX_RECONNECT_ATTEMPTS = 10;
  const delays = [500, 1000, 2000, 4000, 8000];
  const out = [];
  for (let attempt = 0; attempt < MAX_RECONNECT_ATTEMPTS; attempt++) out.push(delays[Math.min(attempt, delays.length - 1)]);
  return { delays: out, jitterMs: 400 };
}

// AcpThread.tsx acp-banner text (null = no banner).
export const connectionBanner = (status) =>
  status !== 'connected' ? (status === 'lost' ? 'Connection lost.' : 'Connection lost — reconnecting…') : null;
