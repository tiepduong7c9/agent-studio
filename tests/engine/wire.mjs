// A from-scratch client for the engine's wire protocol (VS Code IPC over a
// Unix socket / named pipe / SSH-forwarded stream). It deliberately does NOT
// import the engine's vendored IPC code: it is the reference for what a non-JS
// client (the Rust app) has to implement, and the contract tests prove it
// against the real daemon. See docs/rewrite/ENGINE-PROTOCOL.md §2.
//
// Layers:
//   1. Framing    — 13-byte header [type u8][id u32be][ack u32be][len u32be] + body.
//                   Only type 1 (Regular) carries IPC messages; id/ack are 0.
//   2. Values     — a tagged binary encoding (serialize/deserialize below).
//   3. IPC        — handshake (ctx string), then [header, body] message pairs:
//                   requests 100..103, responses 200..204.

import net from 'node:net';

// ── 2. value encoding ─────────────────────────────────────────────────────────

export const DataType = { Undefined: 0, String: 1, Buffer: 2, VSBuffer: 3, Array: 4, Object: 5, Int: 6 };

/** Unsigned LEB128-style VQL of a 32-bit value (negatives become 5 bytes of two's complement). */
export function writeVQL(value) {
  if (value === 0) return Buffer.from([0]);
  const out = [];
  let v = value;
  while (v !== 0) {
    let b = v & 0x7f;
    v = v >>> 7;
    if (v > 0) b |= 0x80;
    out.push(b);
  }
  return Buffer.from(out);
}

export function readVQL(buf, pos) {
  let value = 0;
  for (let n = 0; ; n += 7) {
    const b = buf[pos.i++];
    if (b === undefined) throw new Error('VQL past end of buffer');
    value |= (b & 0x7f) << n;
    if (!(b & 0x80)) return value;
  }
}

/** Encode a JS value exactly like the engine (vendor/vs/base/parts/ipc/common/ipc.ts serialize). */
export function encodeValue(data, out = []) {
  if (data === undefined) {
    out.push(Buffer.from([DataType.Undefined]));
  } else if (typeof data === 'string') {
    const b = Buffer.from(data, 'utf8');
    out.push(Buffer.from([DataType.String]), writeVQL(b.length), b);
  } else if (Buffer.isBuffer(data)) {
    out.push(Buffer.from([DataType.Buffer]), writeVQL(data.length), data);
  } else if (Array.isArray(data)) {
    out.push(Buffer.from([DataType.Array]), writeVQL(data.length));
    for (const el of data) encodeValue(el, out);
  } else if (typeof data === 'number' && (data | 0) === data) {
    out.push(Buffer.from([DataType.Int]), writeVQL(data));
  } else {
    // Everything else (objects, null, booleans, floats, big numbers) is JSON.
    const b = Buffer.from(JSON.stringify(data), 'utf8');
    out.push(Buffer.from([DataType.Object]), writeVQL(b.length), b);
  }
  return out;
}

export function decodeValue(buf, pos) {
  const type = buf[pos.i++];
  switch (type) {
    case DataType.Undefined: return undefined;
    case DataType.String: { const n = readVQL(buf, pos); const s = buf.subarray(pos.i, pos.i + n).toString('utf8'); pos.i += n; return s; }
    case DataType.Buffer:
    case DataType.VSBuffer: { const n = readVQL(buf, pos); const b = Buffer.from(buf.subarray(pos.i, pos.i + n)); pos.i += n; return b; }
    case DataType.Array: { const n = readVQL(buf, pos); const a = []; for (let k = 0; k < n; k++) a.push(decodeValue(buf, pos)); return a; }
    case DataType.Object: { const n = readVQL(buf, pos); const s = buf.subarray(pos.i, pos.i + n).toString('utf8'); pos.i += n; return JSON.parse(s); }
    case DataType.Int: return readVQL(buf, pos);
    default: throw new Error(`unknown data type ${type}`);
  }
}

/** One IPC message = header value followed by body value. */
export function encodeMessage(header, body) {
  return Buffer.concat([...encodeValue(header), ...encodeValue(body)]);
}

// ── 1. framing ────────────────────────────────────────────────────────────────

export const HEADER_LENGTH = 13;
export const FrameType = { Regular: 1 };

export function frame(payload, type = FrameType.Regular) {
  const head = Buffer.alloc(HEADER_LENGTH);
  head.writeUInt8(type, 0);
  head.writeUInt32BE(0, 1); // id  (unused by the plain Protocol)
  head.writeUInt32BE(0, 5); // ack (unused by the plain Protocol)
  head.writeUInt32BE(payload.length, 9);
  return Buffer.concat([head, payload]);
}

// ── 3. IPC client ─────────────────────────────────────────────────────────────

export const Req = { Promise: 100, PromiseCancel: 101, EventListen: 102, EventDispose: 103 };
export const Res = { Initialize: 200, PromiseSuccess: 201, PromiseError: 202, PromiseErrorObj: 203, EventFire: 204 };

export class WireError extends Error {
  constructor(kind, data) {
    super(kind === Res.PromiseError ? data?.message : JSON.stringify(data));
    this.kind = kind;
    this.data = data;
    if (kind === Res.PromiseError) this.name = data?.name || 'Error';
  }
}

export class WireClient {
  /** @param {import('node:stream').Duplex} stream @param {string} ctx client id sent in the handshake */
  constructor(stream, ctx = 'wire-test') {
    this.stream = stream;
    this.nextId = 0;
    this.handlers = new Map();
    this.initialized = false;
    this.frames = []; // raw received frames, for wire-level assertions
    this._buf = Buffer.alloc(0);
    this._initWaiters = [];
    this.closed = false;
    stream.on('data', (d) => this._onData(d));
    stream.on('close', () => { this.closed = true; });
    // Handshake: the first Regular frame is the serialized ctx alone (no body).
    stream.write(frame(Buffer.concat(encodeValue(ctx))));
  }

  static connect(socketPath, ctx) {
    return new Promise((resolve, reject) => {
      const s = net.createConnection(socketPath);
      s.once('connect', () => resolve(new WireClient(s, ctx)));
      s.once('error', reject);
    });
  }

  _onData(chunk) {
    this._buf = Buffer.concat([this._buf, chunk]);
    while (this._buf.length >= HEADER_LENGTH) {
      const len = this._buf.readUInt32BE(9);
      if (this._buf.length < HEADER_LENGTH + len) break;
      const type = this._buf.readUInt8(0);
      const body = this._buf.subarray(HEADER_LENGTH, HEADER_LENGTH + len);
      this._buf = this._buf.subarray(HEADER_LENGTH + len);
      if (type !== FrameType.Regular) continue; // other frame types are not used by this protocol
      const pos = { i: 0 };
      const header = decodeValue(body, pos);
      const data = decodeValue(body, pos);
      this.frames.push({ header, data });
      this._onMessage(header, data);
    }
  }

  _onMessage(header, data) {
    const type = header[0];
    if (type === Res.Initialize) {
      this.initialized = true;
      for (const w of this._initWaiters.splice(0)) w();
      return;
    }
    const h = this.handlers.get(header[1]);
    if (h) h(type, data);
  }

  whenInitialized() {
    return this.initialized ? Promise.resolve() : new Promise((r) => this._initWaiters.push(r));
  }

  _send(header, body) {
    this.stream.write(frame(encodeMessage(header, body)));
  }

  /** Request/response. Rejects with WireError on PromiseError/PromiseErrorObj. */
  async call(channel, command, arg) {
    await this.whenInitialized();
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      this.handlers.set(id, (type, data) => {
        this.handlers.delete(id);
        if (type === Res.PromiseSuccess) resolve(data);
        else reject(new WireError(type, data));
      });
      this._send([Req.Promise, id, channel, command], arg);
    });
  }

  /** Cancels an in-flight call (the engine ignores cancellation tokens, but the frame is valid). */
  cancel(id) { this._send([Req.PromiseCancel, id], undefined); }

  /** Subscribe to an event. Returns { id, dispose() }. */
  listen(channel, event, arg, cb) {
    const id = this.nextId++;
    this.handlers.set(id, (type, data) => { if (type === Res.EventFire) cb(data); });
    const sub = { id, dispose: () => { this.handlers.delete(id); this._send([Req.EventDispose, id], undefined); } };
    this.whenInitialized().then(() => this._send([Req.EventListen, id, channel, event], arg));
    return sub;
  }

  close() {
    this.stream.end();
    this.stream.destroy();
  }
}

// ── typed sessionManager facade (mirrors engine/src/channels/session-manager.ts) ──

export const SM = 'sessionManager';

export function sessionManager(c) {
  const call = (cmd, arg) => c.call(SM, cmd, arg);
  return {
    list: () => call('list'),
    listProjects: () => call('listProjects'),
    listSkills: (extraCwd) => call('listSkills', extraCwd),
    readSkill: (dir) => call('readSkill', dir),
    getUsage: (accountId) => call('getUsage', accountId ?? undefined),
    create: (opts) => call('create', opts),
    snapshot: (sid) => call('snapshot', sid),
    prompt: (sid, blocks) => call('prompt', { sid, blocks }),
    cancel: (sid) => call('cancel', sid),
    permissionResponse: (sid, requestId, optionId) => call('permissionResponse', { sid, requestId, optionId }),
    elicitationResponse: (sid, requestId, response) => call('elicitationResponse', { sid, requestId, response }),
    setMode: (sid, modeId) => call('setMode', { sid, modeId }),
    setModel: (sid, modelId) => call('setModel', { sid, modelId }),
    setEffort: (sid, effortId) => call('setEffort', { sid, effortId }),
    listConversations: (sid) => call('listConversations', sid),
    newConversation: (sid) => call('newConversation', sid),
    resumeConversation: (sid, sessionId) => call('resumeConversation', { sid, sessionId }),
    rename: (sid, name) => call('rename', { sid, name }),
    regenerateTitle: (sid) => call('regenerateTitle', sid),
    kill: (sid) => call('kill', sid),
    restart: (sid) => call('restart', sid),
    setController: (sid) => call('setController', sid),
    listAgents: () => call('listAgents'),
    createAgent: (opts) => call('createAgent', opts),
    openAgent: (id) => call('openAgent', id),
    deleteAgent: (id) => call('deleteAgent', id),
    agentRequest: (callerSid, tool, args) => call('agentRequest', { callerSid, tool, args }),
    listAccounts: () => call('listAccounts'),
    createAccount: (name) => call('createAccount', name),
    removeAccount: (id) => call('removeAccount', id),
    accountLoginCommand: (id) => call('accountLoginCommand', id),
    updateAgent: (id, settings) => call('updateAgent', { id, settings }),
    rotateAgent: (id) => call('rotateAgent', id),
    listAgentTasks: (id) => call('listAgentTasks', id),
    exportAgent: (id, options) => call('exportAgent', { id, options }),
    readTransfer: (token, offset, length) => call('readTransfer', { token, offset, length }),
    closeTransfer: (token) => call('closeTransfer', token),
    beginImport: () => call('beginImport'),
    writeImport: (token, data) => call('writeImport', { token, data }),
    inspectImport: (token) => call('inspectImport', token),
    importAgent: (token, options) => call('importAgent', { token, options }),
    studioRequest: (callerSid, tool, args) => call('studioRequest', { callerSid, tool, args }),
    studioClaim: (id) => call('studioClaim', id),
    studioRespond: (id, result) => call('studioRespond', { id, result }),
    onDidChangeSessions: (cb) => c.listen(SM, 'onDidChangeSessions', undefined, cb),
    onSessionEvent: (sid, cb) => c.listen(SM, 'onSessionEvent', sid, cb),
    onStudioRequest: (cb) => c.listen(SM, 'onStudioRequest', undefined, cb),
  };
}
