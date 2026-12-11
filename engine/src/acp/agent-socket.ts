// The task-tools socket of an isolated agent's front chat.
//
// The `agent` MCP server normally talks to the daemon over its control socket,
// which can do anything the app can (start sessions anywhere, open terminals).
// That socket is never shown inside an isolated box. Instead the front chat
// gets this one: a unix socket per session, mounted into its box, that only
// answers the agent's own task tools, always as that session (the caller can't
// name another). Protocol: one JSON object per line each way,
//   → { "id": 1, "tool": "start_task", "args": { … } }
//   ← { "id": 1, "isError": false, "text": "…" }

import * as fs from 'fs';
import * as net from 'net';
import * as path from 'path';
import type { StudioResult } from './types.js';

export type AgentToolHandler = (tool: string, args: Record<string, unknown>) => Promise<StudioResult>;

/** Listens on `file` (replacing a stale one), owner-only. `ready` settles once
 *  the file exists (it must, to be mounted into a box). */
export function serveAgentSocket(file: string, handle: AgentToolHandler): { server: net.Server; ready: Promise<void> } {
  fs.mkdirSync(path.dirname(file), { recursive: true, mode: 0o700 });
  try { fs.unlinkSync(file); } catch { /* none */ }
  const server = net.createServer((conn) => {
    let buf = '';
    conn.setEncoding('utf8');
    conn.on('data', (chunk: string) => {
      buf += chunk;
      if (buf.length > 4 * 1024 * 1024) { conn.destroy(); return; }
      let nl: number;
      while ((nl = buf.indexOf('\n')) >= 0) {
        const line = buf.slice(0, nl);
        buf = buf.slice(nl + 1);
        if (!line.trim()) continue;
        let msg: any;
        try { msg = JSON.parse(line); } catch { continue; }
        const id = msg?.id ?? null;
        const tool = typeof msg?.tool === 'string' ? msg.tool : '';
        const args = msg?.args && typeof msg.args === 'object' && !Array.isArray(msg.args) ? msg.args : {};
        handle(tool, args)
          .catch((err: any): StudioResult => ({ isError: true, text: String(err?.message || err) }))
          .then((res) => { if (!conn.destroyed) conn.write(JSON.stringify({ id, isError: !!res.isError, text: res.text }) + '\n'); });
      }
    });
    conn.on('error', () => { /* client went away */ });
  });
  const ready = new Promise<void>((resolve, reject) => {
    server.once('error', (err) => {
      console.error(`[agents] task-tools socket ${file}: ${err.message}`);
      reject(err);
    });
    server.listen(file, () => {
      try { fs.chmodSync(file, 0o600); } catch { /* best effort */ }
      resolve();
    });
  });
  ready.catch(() => { /* reported above; the caller awaits it */ });
  return { server, ready };
}

/** Stops it and removes the file. */
export function closeAgentSocket(server: net.Server, file: string): void {
  try { server.close(); } catch { /* already closed */ }
  try { fs.unlinkSync(file); } catch { /* gone */ }
}
