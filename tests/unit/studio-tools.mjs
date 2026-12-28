// The agent-studio MCP tools (STUDIO-001…008, src/main/studio-tools.ts) run
// against a fake world instead of engines, so the shared fixture
// docs/rewrite/fixtures/studio-tools.json pins every tool's text. The Rust
// relay (app-rs/crates/engine_client/src/studio.rs) runs the same cases with
// the same fake (app-rs/crates/engine_client/tests/studio_fixture.rs):
//
// world = {
//   sessions: SessionMeta[]        what list() returns (create() appends)
//   hostKeys?: string[]            default ['local']
//   snapshots?: {sid: AcpEvent[]}  snapshot(sid) = {events} for a listed sid, else null
//   onPrompt?: {sid: AcpEvent[]}   after prompt(sid, blocks): an acp_user {blocks}
//                                  then these, to the sid's watchers (and its events)
//   onWatch?: {sid: AcpEvent[]}    sent to each new watcher of sid (and added to its events)
//   created?: SessionMeta          create() returns it with cwd (and name, if given)
//   fail?: {op: message}           that op throws Error(message)
// }
// Result: { result: StudioResult, calls: [['prompt', sid, blocks] | ['cancel', sid]
//           | ['create', hostKey, cwd, name|null]] }.

import { createStudioTools } from '../../src/main/studio-tools.ts';

const later = (fn) => setTimeout(fn, 5);

export async function runStudio(world, req) {
  const sessions = structuredClone(world.sessions);
  const events = structuredClone(world.snapshots ?? {});
  const calls = [];
  const watchers = new Map();
  const fail = (op) => {
    if (world.fail?.[op]) throw new Error(world.fail[op]);
  };
  const emit = (sid, list) => {
    for (const e of list) {
      (events[sid] ??= []).push(e);
      for (const cb of watchers.get(sid) ?? []) cb(e);
    }
  };
  const ops = {
    list: async () => {
      fail('list');
      return sessions.map((s) => ({ ...s }));
    },
    hostKeys: () => world.hostKeys ?? ['local'],
    snapshot: async (sid) => {
      fail('snapshot');
      return sessions.some((s) => s.id === sid) ? { events: events[sid] ?? [] } : null;
    },
    prompt: async (sid, blocks) => {
      fail('prompt');
      calls.push(['prompt', sid, blocks]);
      later(() => emit(sid, [{ type: 'acp_user', blocks }, ...(world.onPrompt?.[sid] ?? [])]));
    },
    cancel: async (sid) => {
      fail('cancel');
      calls.push(['cancel', sid]);
    },
    create: async (hostKey, cwd, name) => {
      fail('create');
      calls.push(['create', hostKey, cwd, name ?? null]);
      const m = { ...world.created, cwd, ...(name ? { name } : {}) };
      sessions.push(m);
      return m;
    },
    watch: async (sid, cb) => {
      fail('watch');
      if (!watchers.has(sid)) watchers.set(sid, new Set());
      watchers.get(sid).add(cb);
      const initial = world.onWatch?.[sid] ?? [];
      if (initial.length) {
        later(() => {
          for (const e of initial) {
            (events[sid] ??= []).push(e);
            cb(e);
          }
        });
      }
      return () => watchers.get(sid).delete(cb);
    },
  };
  const run = createStudioTools(ops);
  const result = await run(req);
  return { result, calls };
}
