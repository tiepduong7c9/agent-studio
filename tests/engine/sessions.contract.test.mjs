// Engine contract: transport, handshake and the session lifecycle, end to end
// against a real daemon over its socket (fake ACP adapter, sandboxed HOME).
// What these pin down is what the Rust client relies on; see
// docs/rewrite/ENGINE-PROTOCOL.md.

import { after, before, describe, test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { Sandbox, collectEvents, ready, text, until, waitFor } from './harness.mjs';
import { Res, WireError } from './wire.mjs';

const ENGINE_ID_RE = /^\d+\.\d+\.\d+\+([0-9a-f]{8}|dev)$/;

describe('engine: transport and handshake', () => {
  let sb;
  before(() => { sb = new Sandbox(); });
  after(async () => { await sb.dispose(); });

  test('cli version prints the ENGINE_ID', () => {
    const r = sb.cli('version');
    assert.equal(r.status, 0);
    assert.match(r.stdout.trim(), ENGINE_ID_RE);
  });

  test('cli connect-info starts the daemon and prints { socket, version }', () => {
    const info = sb.connectInfo();
    assert.equal(info.version, sb.cli('version').stdout.trim());
    assert.ok(info.socket.startsWith(sb.stateDir), 'socket lives in the state dir (or XDG_RUNTIME_DIR on Linux)');
    assert.match(path.basename(info.socket), /^agent-studio-[0-9a-f]{8}-[0-9a-f]{8}-daemon\.sock$/);
    assert.ok(sb.pid() > 0, 'daemon.pid written');
  });

  test('connect-info again reuses the running daemon', () => {
    const pid = sb.pid();
    const info = sb.connectInfo();
    assert.equal(sb.pid(), pid);
    assert.ok(fs.existsSync(info.socket));
  });

  test('server sends Initialize [200] after the client handshake', async () => {
    const { c } = await sb.connect('handshake-test');
    await c.whenInitialized();
    assert.deepEqual(c.frames[0].header, [Res.Initialize]);
    assert.equal(c.frames[0].data, undefined);
  });

  test('ping channel: ping → pong, echo round-trips every value type', async () => {
    const { c } = await sb.connect();
    assert.equal(await c.call('ping', 'ping'), 'pong');
    for (const v of ['', 'héllo ✓', 0, 5, -7, 2147483647, 2147483648, 1.5, null, true, false, { a: [1, { b: 'c' }] }, [1, 'two', [3]], Buffer.from([0, 255])]) {
      assert.deepEqual(await c.call('ping', 'echo', v), v);
    }
    assert.equal(await c.call('ping', 'echo', undefined), undefined);
  });

  test('unknown command → PromiseError with the engine message', async () => {
    const { c } = await sb.connect();
    await assert.rejects(c.call('sessionManager', 'nope'), (e) => e instanceof WireError && e.kind === Res.PromiseError
      && e.message === "sessionManager channel: unknown command 'nope'" && e.data.name === 'Error' && Array.isArray(e.data.stack));
  });

  test('unknown channel → PromiseError "Unknown channel" after ~1 s', async () => {
    const { c } = await sb.connect();
    const t0 = Date.now();
    await assert.rejects(c.call('nochannel', 'x'), (e) => e.data?.name === 'Unknown channel');
    assert.ok(Date.now() - t0 >= 900);
  });

  test('concurrent calls on one connection are answered by id', async () => {
    const { c } = await sb.connect();
    const vals = await Promise.all(Array.from({ length: 20 }, (_, i) => c.call('ping', 'echo', `v${i}`)));
    assert.deepEqual(vals, Array.from({ length: 20 }, (_, i) => `v${i}`));
  });
});

describe('engine: sessions', () => {
  let sb, sm, cwd;
  before(async () => {
    sb = new Sandbox();
    ({ sm } = await sb.connect());
    cwd = path.join(sb.root, 'proj');
    fs.mkdirSync(cwd);
  });
  after(async () => { await sb.dispose(); });

  test('list is empty on a fresh host', async () => {
    assert.deepEqual(await sm.list(), []);
  });

  test('create returns SessionMeta and broadcasts onDidChangeSessions', async () => {
    const changed = waitFor((cb) => sm.onDidChangeSessions(cb), (list) => list.length === 1, 10_000, 'session list');
    const meta = await sm.create({ cwd });
    assert.match(meta.id, /^[\w-]{8}$/);
    assert.match(meta.name, /^[a-z]+-[a-z]+(-[\w-]{4})?$/, 'auto name is adjective-animal');
    assert.equal(meta.mode, 'acp');
    assert.equal(meta.status, 'running');
    assert.equal(meta.titleLocked, false);
    assert.equal(meta.cwd, cwd);
    assert.equal(meta.acpSessionId, null);
    assert.equal(meta.lastAttachedAt, null);
    assert.ok(!Number.isNaN(Date.parse(meta.createdAt)));
    const list = await changed;
    assert.equal(list[0].id, meta.id);
    const persisted = JSON.parse(fs.readFileSync(path.join(sb.stateDir, 'sessions.json'), 'utf8'));
    assert.ok(persisted.some((m) => m.id === meta.id), 'sessions.json is written on every change');
  });

  test('create with a name locks the title; ~ in cwd expands to HOME', async () => {
    const meta = await sm.create({ cwd: '~', name: 'Named' });
    assert.equal(meta.name, 'Named');
    assert.equal(meta.titleLocked, true);
    assert.equal(meta.cwd, sb.home);
    assert.equal(await sm.kill(meta.id), true);
  });

  test('snapshot after start: acpSessionId, modes, models, efforts, commands', async () => {
    const [meta] = await sm.list();
    const snap = await ready(sm, meta.id);
    assert.ok(Array.isArray(snap.events));
    assert.equal(snap.modeState.currentModeId, 'default');
    assert.deepEqual(snap.modeState.availableModes.map((m) => m.id), ['default', 'acceptEdits', 'plan', 'auto']);
    assert.equal(snap.modelState.currentModelId, 'fake-sonnet');
    assert.deepEqual(snap.modelState.availableModels.map((m) => m.id), ['fake-sonnet', 'fake-opus', 'claude-opus-4-1']);
    assert.equal(snap.effortState.currentEffortId, 'low');
    assert.equal(snap.loading, false);
    assert.equal(snap.seqBase, 0);
    await until(async () => (await sm.snapshot(meta.id)).availableCommands.length === 2, 5000, 'commands');
    const list = await sm.list();
    assert.equal(list[0].acpSessionId, snap.acpSessionId, 'meta carries the ACP session id once started');
    assert.ok(list[0].lastAttachedAt, 'snapshot marks the session attached');
  });

  test('prompt: acp_user, streamed chunks, acp_stop, status working → idle', async () => {
    const [meta] = await sm.list();
    const done = collectEvents(sm, meta.id, (e, all) => all.some((x) => x.type === 'acp_stop') && e.type === 'acp_status' && e.claudeStatus === 'idle');
    await new Promise((r) => setTimeout(r, 50)); // let the subscription land
    await sm.prompt(meta.id, text('hello world'));
    const events = await done;
    const types = events.map((e) => e.type);
    assert.equal(types[0], 'acp_user');
    assert.deepEqual(events[0].blocks, text('hello world'));
    const chunks = events.filter((e) => e.type === 'acp_update' && e.update.sessionUpdate === 'agent_message_chunk');
    assert.equal(chunks.length, 2, 'live events go out per chunk');
    assert.equal(chunks.map((e) => e.update.content.text).join(''), 'Echo: hello world');
    assert.equal(events.find((e) => e.type === 'acp_stop').stopReason, 'end_turn');
    const statuses = events.filter((e) => e.type === 'acp_status').map((e) => e.claudeStatus);
    assert.deepEqual(statuses, ['working', 'idle']);
    const stored = events.filter((e) => e.seq !== undefined).map((e) => e.seq);
    assert.deepEqual(stored, [...stored].sort((a, b) => a - b), 'stored events carry increasing seq');
    assert.ok(events.filter((e) => e.type === 'acp_status').every((e) => e.seq === undefined), 'transient events have no seq');
  });

  test('snapshot history merges text chunks (firstSeq kept) and has the turn', async () => {
    const [meta] = await sm.list();
    const snap = await sm.snapshot(meta.id);
    assert.deepEqual(snap.events.map((e) => e.type), ['acp_user', 'acp_update', 'acp_stop']);
    const msg = snap.events.find((e) => e.type === 'acp_update' && e.update.sessionUpdate === 'agent_message_chunk');
    assert.equal(msg.update.content.text, 'Echo: hello world');
    assert.equal(typeof msg.firstSeq, 'number');
    assert.ok(msg.seq > msg.firstSeq);
    assert.equal(snap.claudeStatus, 'idle');
    const listed = (await sm.list()).find((m) => m.id === meta.id);
    assert.equal(listed.claudeStatus, 'idle', 'status is mirrored onto the session list');
  });

  test('permission: acp_permission → waiting; answer resolves it and is stored', async () => {
    const [meta] = await sm.list();
    const asked = collectEvents(sm, meta.id, (e) => e.type === 'acp_permission');
    await new Promise((r) => setTimeout(r, 50));
    await sm.prompt(meta.id, text('permission'));
    const events = await asked;
    const perm = events.at(-1);
    assert.match(perm.requestId, /^[\w-]{8}$/);
    assert.deepEqual(perm.request.options.map((o) => o.optionId), ['allow', 'allow_always', 'reject']);
    assert.equal(perm.request.toolCall.title, 'Write hello.txt');
    await until(async () => (await sm.list()).find((m) => m.id === meta.id).claudeStatus === 'waiting', 5000, 'waiting');
    const finished = collectEvents(sm, meta.id, (e, all) => all.some((x) => x.type === 'acp_stop') && e.type === 'acp_status' && e.claudeStatus === 'idle');
    await new Promise((r) => setTimeout(r, 50));
    await sm.permissionResponse(meta.id, perm.requestId, 'allow');
    const rest = await finished;
    const reply = rest.filter((e) => e.type === 'acp_update' && e.update.sessionUpdate === 'agent_message_chunk').map((e) => e.update.content.text).join('');
    assert.equal(reply, 'Permission: allow');
    const snap = await sm.snapshot(meta.id);
    assert.equal(snap.events.find((e) => e.requestId === perm.requestId).resolved, 'allow');
  });

  test('permission answered with null = cancelled ("__cancelled__" in history)', async () => {
    const [meta] = await sm.list();
    const asked = collectEvents(sm, meta.id, (e) => e.type === 'acp_permission');
    await new Promise((r) => setTimeout(r, 50));
    await sm.prompt(meta.id, text('permission'));
    const perm = (await asked).at(-1);
    const stop = collectEvents(sm, meta.id, (e) => e.type === 'acp_stop');
    await new Promise((r) => setTimeout(r, 50));
    await sm.permissionResponse(meta.id, perm.requestId, null);
    await stop;
    const snap = await sm.snapshot(meta.id);
    assert.equal(snap.events.find((e) => e.requestId === perm.requestId).resolved, '__cancelled__');
  });

  test('cancel ends a running turn with stopReason cancelled', async () => {
    const [meta] = await sm.list();
    await until(async () => (await sm.list()).find((m) => m.id === meta.id).claudeStatus === 'idle', 5000, 'idle');
    const stop = collectEvents(sm, meta.id, (e) => e.type === 'acp_stop');
    await new Promise((r) => setTimeout(r, 50));
    await sm.prompt(meta.id, text('slow'));
    await until(async () => (await sm.list()).find((m) => m.id === meta.id).claudeStatus === 'working', 5000, 'working');
    await sm.cancel(meta.id);
    const events = await stop;
    assert.equal(events.at(-1).stopReason, 'cancelled');
  });

  test('a failing prompt emits acp_error and goes idle', async () => {
    const [meta] = await sm.list();
    const got = collectEvents(sm, meta.id, (e) => e.type === 'acp_error');
    await new Promise((r) => setTimeout(r, 50));
    await sm.prompt(meta.id, text('error'));
    const events = await got;
    // The adapter's JSON-RPC error text is passed through (the ACP SDK reports
    // a thrown agent error as "Internal error").
    assert.equal(typeof events.at(-1).message, 'string');
    assert.ok(events.at(-1).message.length > 0);
    assert.equal(typeof events.at(-1).seq, 'number', 'acp_error from a turn is stored in history');
    await until(async () => (await sm.list()).find((m) => m.id === meta.id).claudeStatus === 'idle', 5000, 'idle');
  });

  test('usage_update becomes a transient acp_usage and lands in the snapshot', async () => {
    const [meta] = await sm.list();
    const got = collectEvents(sm, meta.id, (e) => e.type === 'acp_usage');
    await new Promise((r) => setTimeout(r, 50));
    await sm.prompt(meta.id, text('usage'));
    const ev = (await got).at(-1);
    assert.deepEqual(ev.usage, { used: 1234, size: 200000, cost: { amount: 0.5, currency: 'USD' } });
    assert.equal(ev.seq, undefined);
    assert.deepEqual((await sm.snapshot(meta.id)).usage, ev.usage);
  });

  test('setMode / setModel / setEffort: transient events + inline notices', async () => {
    const [meta] = await sm.list();
    const mode = collectEvents(sm, meta.id, (e) => e.type === 'acp_mode');
    await new Promise((r) => setTimeout(r, 50));
    await sm.setMode(meta.id, 'plan');
    assert.equal((await mode).at(-1).modeState.currentModeId, 'plan');

    const model = collectEvents(sm, meta.id, (e, all) => e.type === 'acp_notice' && all.some((x) => x.type === 'acp_model'));
    await new Promise((r) => setTimeout(r, 50));
    await sm.setModel(meta.id, 'fake-opus');
    const mev = await model;
    assert.equal(mev.find((e) => e.type === 'acp_model').model, 'fake-opus');
    assert.deepEqual(mev.at(-1), { type: 'acp_notice', notice: 'model', text: 'Switched to Fake Opus', seq: mev.at(-1).seq });

    const effort = collectEvents(sm, meta.id, (e) => e.type === 'acp_notice');
    await new Promise((r) => setTimeout(r, 50));
    await sm.setEffort(meta.id, 'high');
    const eev = await effort;
    assert.equal(eev.find((e) => e.type === 'acp_effort').effortState.currentEffortId, 'high');
    assert.equal(eev.at(-1).text, 'Effort set to High');

    const snap = await sm.snapshot(meta.id);
    assert.equal(snap.modeState.currentModeId, 'plan');
    assert.equal(snap.model, 'fake-opus');
    assert.equal(snap.effortState.currentEffortId, 'high');
  });

  test('Claude title (ai-title) renames an unlocked session; rename locks it', async () => {
    const [meta] = await sm.list();
    const renamed = waitFor((cb) => sm.onDidChangeSessions(cb), (list) => list.find((m) => m.id === meta.id)?.name === 'Fake Title', 15_000, 'ai title');
    await sm.prompt(meta.id, text('title: Fake Title'));
    await renamed;
    const r = await sm.rename(meta.id, 'Mine');
    assert.equal(r.name, 'Mine');
    assert.equal(r.titleLocked, true);
    assert.equal(await sm.rename('nosuchid', 'x'), null);
  });

  test('regenerateTitle without Claude credentials → null', async () => {
    const [meta] = await sm.list();
    assert.equal(await sm.regenerateTitle(meta.id), null);
    assert.equal(await sm.regenerateTitle('nosuchid'), null);
  });

  test('listConversations reads the transcripts, newest first', async () => {
    const [meta] = await sm.list();
    const convs = await sm.listConversations(meta.id);
    const snap = await sm.snapshot(meta.id);
    assert.equal(convs[0].sessionId, snap.acpSessionId);
    assert.equal(convs[0].title, 'Fake Title', 'the ai-title wins over the first prompt');
    assert.ok(convs[0].prompts >= 5);
    assert.ok(convs[0].size > 0 && convs[0].mtime > 0);
    assert.deepEqual(await sm.listConversations('nosuchid'), []);
  });

  test('newConversation resets the thread (acp_reset with a new id); resumeConversation replays', async () => {
    const [meta] = await sm.list();
    const oldId = (await sm.snapshot(meta.id)).acpSessionId;
    const reset = collectEvents(sm, meta.id, (e) => e.type === 'acp_reset');
    await new Promise((r) => setTimeout(r, 50));
    await sm.newConversation(meta.id);
    const ev = (await reset).at(-1);
    assert.notEqual(ev.acpSessionId, oldId);
    const fresh = await sm.snapshot(meta.id);
    assert.equal(fresh.events.length, 0);
    assert.equal(fresh.acpSessionId, ev.acpSessionId);
    assert.equal((await sm.list()).find((m) => m.id === meta.id).acpSessionId, ev.acpSessionId);

    const replay = collectEvents(sm, meta.id, (e, all) => all.filter((x) => x.type === 'acp_update').length >= 2);
    await new Promise((r) => setTimeout(r, 50));
    await sm.resumeConversation(meta.id, oldId);
    const events = await replay;
    const resetAt = events.findIndex((e) => e.type === 'acp_reset');
    assert.ok(resetAt >= 0);
    assert.equal(events[resetAt].acpSessionId, oldId);
    const firstUser = events.find((e, i) => i > resetAt && e.type === 'acp_update');
    assert.equal(firstUser.update.sessionUpdate, 'user_message_chunk');
    assert.equal(firstUser.update.content.text, 'hello world');
  });

  test('restart keeps the session and continues the seq numbering', async () => {
    const [meta] = await sm.list();
    const before = await sm.snapshot(meta.id);
    const lastSeq = Math.max(-1, ...before.events.map((e) => e.seq));
    assert.equal(await sm.restart(meta.id), true);
    const after = await ready(sm, meta.id);
    assert.ok(after.seqBase >= lastSeq, 'a restarted adapter counts on from the old seq');
    assert.equal(await sm.restart('nosuchid'), false);
  });

  test('setController: one controller at a time; returns the ids that changed', async () => {
    const [a] = await sm.list();
    const b = await sm.create({ cwd, name: 'B' });
    assert.deepEqual(await sm.setController(a.id), [a.id]);
    assert.deepEqual((await sm.setController(b.id)).sort(), [a.id, b.id].sort());
    const list = await sm.list();
    assert.equal(list.find((m) => m.id === b.id).controller, true);
    assert.equal(list.find((m) => m.id === a.id).controller, undefined);
    assert.deepEqual(await sm.setController(null), [b.id]);
    await assert.rejects(sm.setController('nosuchid'), /Unknown session nosuchid/);
    await sm.kill(b.id);
  });

  test('unknown sid: snapshot → null, kill → false, events never fire', async () => {
    assert.equal(await sm.snapshot('nosuchid'), null);
    assert.equal(await sm.kill('nosuchid'), false);
    await sm.prompt('nosuchid', text('x')); // resolves, does nothing
    await sm.cancel('nosuchid');
  });

  test('daemon restart: sessions come back suspended, then resume on attach', async () => {
    const [meta] = await sm.list();
    await sb.stopDaemon();
    const persisted = JSON.parse(fs.readFileSync(path.join(sb.stateDir, 'sessions.json'), 'utf8'));
    assert.equal(persisted.find((m) => m.id === meta.id).status, 'suspended', 'shutdown persists running sessions as suspended');
    ({ sm } = await sb.connect());
    const listed = (await sm.list()).find((m) => m.id === meta.id);
    assert.equal(listed.status, 'suspended');
    assert.equal(listed.claudeStatus, undefined);
    const snap = await sm.snapshot(meta.id); // attaching resumes it
    assert.ok(snap);
    await until(async () => (await sm.list()).find((m) => m.id === meta.id).status === 'running', 5000, 'resumed');
    const resumed = await ready(sm, meta.id);
    assert.equal(resumed.acpSessionId, listed.acpSessionId, 'resumes the same conversation');
  });

  test('kill removes the session', async () => {
    const [meta] = await sm.list();
    const gone = waitFor((cb) => sm.onDidChangeSessions(cb), (list) => !list.some((m) => m.id === meta.id), 5000, 'removal');
    assert.equal(await sm.kill(meta.id), true);
    await gone;
    assert.deepEqual(await sm.list(), []);
  });
});
