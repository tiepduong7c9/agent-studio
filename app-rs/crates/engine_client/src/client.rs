//! IPC client over a Unix socket (ENGINE-PROTOCOL.md §2.3). Blocking, std-only:
//! one reader thread dispatches responses to waiting calls and events to
//! subscription callbacks. Port of WireClient in tests/engine/wire.mjs.

use crate::wire::{decode_message, encode_message, frame, FrameReader, Wire};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub mod req {
    pub const PROMISE: i32 = 100;
    pub const PROMISE_CANCEL: i32 = 101;
    pub const EVENT_LISTEN: i32 = 102;
    pub const EVENT_DISPOSE: i32 = 103;
}
pub mod res {
    pub const INITIALIZE: i32 = 200;
    pub const PROMISE_SUCCESS: i32 = 201;
    pub const PROMISE_ERROR: i32 = 202;
    pub const PROMISE_ERROR_OBJ: i32 = 203;
    pub const EVENT_FIRE: i32 = 204;
}

pub const DEFAULT_CALL_TIMEOUT: Duration = Duration::from_secs(30);

/// A failed call. `kind` is 202/203 for engine errors; 0 for transport errors.
#[derive(Debug, Clone)]
pub struct EngineError {
    pub kind: i32,
    pub message: String,
    pub name: Option<String>,
    pub data: Value,
}

impl EngineError {
    fn transport(msg: impl Into<String>) -> Self {
        EngineError { kind: 0, message: msg.into(), name: None, data: Value::Null }
    }
}

impl std::fmt::Display for EngineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for EngineError {}

type EventCb = Arc<dyn Fn(Value) + Send + Sync + 'static>;

/// When a response frame arrived and what it cost to take apart (load timing).
#[derive(Clone, Copy, Debug)]
pub struct FrameStats {
    /// The read that brought the frame's first bytes.
    pub first_byte: Instant,
    /// The read that completed it.
    pub complete: Instant,
    /// Frame body size.
    pub bytes: usize,
    /// Wire decode of the body (incl. its JSON text).
    pub decode: Duration,
}

/// A call's timing: `sent → first_byte` is the engine's time (plus socket
/// latency), `first_byte → complete` the transfer.
#[derive(Clone, Copy, Debug)]
pub struct CallTiming {
    pub sent: Instant,
    pub frame: Option<FrameStats>,
}

impl CallTiming {
    pub fn engine(&self) -> Duration {
        self.frame.map_or(Duration::ZERO, |f| f.first_byte.saturating_duration_since(self.sent))
    }
    pub fn transfer(&self) -> Duration {
        self.frame.map_or(Duration::ZERO, |f| f.complete.saturating_duration_since(f.first_byte))
    }
}

type CallReply = (Result<Wire, EngineError>, Option<FrameStats>);

enum Handler {
    Call(mpsc::Sender<CallReply>),
    Event(EventCb),
}

struct Inner {
    writer: Mutex<UnixStream>,
    handlers: Mutex<HashMap<i32, Handler>>,
    next_id: AtomicI32,
    closed: AtomicBool,
    on_close: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// Every byte read from the socket (load timing: what an open received).
    bytes_rx: AtomicU64,
}

impl Inner {
    fn send(&self, header: Wire, body: Wire) -> Result<(), EngineError> {
        let bytes = frame(&encode_message(&header, &body));
        self.writer.lock().unwrap().write_all(&bytes).map_err(|e| EngineError::transport(format!("write failed: {e}")))
    }
}

/// A connection to one engine daemon. Cheap to clone.
#[derive(Clone)]
pub struct Client {
    inner: Arc<Inner>,
}

/// An event subscription; dropping it unsubscribes.
pub struct Subscription {
    id: i32,
    inner: std::sync::Weak<Inner>,
}

impl Subscription {
    pub fn id(&self) -> i32 {
        self.id
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.upgrade() {
            inner.handlers.lock().unwrap().remove(&self.id);
            if !inner.closed.load(Ordering::SeqCst) {
                let _ = inner.send(Wire::Array(vec![Wire::Int(req::EVENT_DISPOSE), Wire::Int(self.id)]), Wire::Undefined);
            }
        }
    }
}

impl Client {
    /// Connect, send the handshake (context string) and wait for Initialize [200].
    pub fn connect(socket: impl AsRef<Path>, ctx: &str) -> anyhow::Result<Client> {
        let mut stream = UnixStream::connect(socket.as_ref()).map_err(|e| anyhow::anyhow!("connect {}: {e}", socket.as_ref().display()))?;
        stream.write_all(&frame(&Wire::String(ctx.to_string()).to_bytes()))?;

        // Read synchronously until Initialize; nothing else may arrive before it.
        let mut reader = FrameReader::default();
        let mut buf = vec![0u8; 64 * 1024];
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        'init: loop {
            let n = stream.read(&mut buf)?;
            if n == 0 {
                anyhow::bail!("engine closed the connection during the handshake");
            }
            reader.push(&buf[..n]);
            while let Some(body) = reader.next_frame() {
                let (header, _) = decode_message(&body)?;
                if header_type(&header) == Some(res::INITIALIZE) {
                    break 'init;
                }
            }
        }
        stream.set_read_timeout(None)?;

        let inner = Arc::new(Inner {
            writer: Mutex::new(stream.try_clone()?),
            handlers: Mutex::new(HashMap::new()),
            next_id: AtomicI32::new(0),
            closed: AtomicBool::new(false),
            on_close: Mutex::new(None),
            bytes_rx: AtomicU64::new(0),
        });
        let weak = Arc::downgrade(&inner);
        std::thread::Builder::new().name("engine-reader".into()).spawn(move || {
            read_loop(stream, reader, weak);
        })?;
        Ok(Client { inner })
    }

    /// Bytes read from the socket so far (all frames, all sessions).
    pub fn bytes_received(&self) -> u64 {
        self.inner.bytes_rx.load(Ordering::Relaxed)
    }

    pub fn is_closed(&self) -> bool {
        self.inner.closed.load(Ordering::SeqCst)
    }

    /// Called once when the connection drops (or immediately if it already has).
    pub fn on_close(&self, f: impl FnOnce() + Send + 'static) {
        if self.is_closed() {
            f();
        } else {
            *self.inner.on_close.lock().unwrap() = Some(Box::new(f));
        }
    }

    /// Close the socket (the reader thread then fails pending calls).
    pub fn close(&self) {
        let _ = self.inner.writer.lock().unwrap().shutdown(std::net::Shutdown::Both);
    }

    /// Request/response with the default timeout. Undefined results come back as `Wire::Undefined`.
    pub fn call_wire(&self, channel: &str, command: &str, arg: Wire) -> Result<Wire, EngineError> {
        self.call_wire_timeout(channel, command, arg, DEFAULT_CALL_TIMEOUT)
    }

    pub fn call_wire_timeout(&self, channel: &str, command: &str, arg: Wire, timeout: Duration) -> Result<Wire, EngineError> {
        self.call_wire_timed(channel, command, arg, timeout).0
    }

    /// [`Client::call_wire_timeout`] that also says when the reply arrived (load timing).
    pub fn call_wire_timed(&self, channel: &str, command: &str, arg: Wire, timeout: Duration) -> (Result<Wire, EngineError>, CallTiming) {
        let mut timing = CallTiming { sent: Instant::now(), frame: None };
        if self.is_closed() {
            return (Err(EngineError::transport("engine connection closed")), timing);
        }
        let id = self.inner.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel();
        self.inner.handlers.lock().unwrap().insert(id, Handler::Call(tx));
        let header = Wire::Array(vec![Wire::Int(req::PROMISE), Wire::Int(id), Wire::String(channel.into()), Wire::String(command.into())]);
        timing.sent = Instant::now();
        if let Err(e) = self.inner.send(header, arg) {
            self.inner.handlers.lock().unwrap().remove(&id);
            return (Err(e), timing);
        }
        match rx.recv_timeout(timeout) {
            Ok((r, frame)) => {
                timing.frame = frame;
                (r, timing)
            }
            Err(_) => {
                self.inner.handlers.lock().unwrap().remove(&id);
                let _ = self.inner.send(Wire::Array(vec![Wire::Int(req::PROMISE_CANCEL), Wire::Int(id)]), Wire::Undefined);
                (Err(EngineError::transport(format!("{channel}.{command} timed out"))), timing)
            }
        }
    }

    /// JSON convenience: `arg` None = undefined; results lose the undefined/null distinction.
    pub fn call(&self, channel: &str, command: &str, arg: Option<Value>) -> Result<Value, EngineError> {
        let arg = arg.as_ref().map(Wire::from_json).unwrap_or(Wire::Undefined);
        self.call_wire(channel, command, arg).map(Wire::into_json)
    }

    /// Subscribe to an event; `cb` runs on the reader thread.
    pub fn listen(&self, channel: &str, event: &str, arg: Option<Value>, cb: impl Fn(Value) + Send + Sync + 'static) -> Subscription {
        let id = self.inner.next_id.fetch_add(1, Ordering::SeqCst);
        self.inner.handlers.lock().unwrap().insert(id, Handler::Event(Arc::new(cb)));
        let header =
            Wire::Array(vec![Wire::Int(req::EVENT_LISTEN), Wire::Int(id), Wire::String(channel.into()), Wire::String(event.into())]);
        let arg = arg.as_ref().map(Wire::from_json).unwrap_or(Wire::Undefined);
        let _ = self.inner.send(header, arg);
        Subscription { id, inner: Arc::downgrade(&self.inner) }
    }

    /// Like `listen`, delivering into a std channel (handy for tests and threads).
    pub fn listen_channel(&self, channel: &str, event: &str, arg: Option<Value>) -> (Subscription, mpsc::Receiver<Value>) {
        let (tx, rx) = mpsc::channel();
        let sub = self.listen(channel, event, arg, move |v| {
            let _ = tx.send(v);
        });
        (sub, rx)
    }
}

fn header_type(h: &Wire) -> Option<i32> {
    match h {
        Wire::Array(a) => a.first().and_then(|w| w.as_i64()).map(|v| v as i32),
        _ => None,
    }
}

fn read_loop(mut stream: UnixStream, mut reader: FrameReader, weak: std::sync::Weak<Inner>) {
    let mut buf = vec![0u8; 256 * 1024];
    // Load timing: when the frame now completing started to arrive. A frame
    // starts in the read after the previous one completed (or in this read if
    // the buffer was empty); reads are 256 KB, so this is per read, not per byte.
    let mut now = Instant::now();
    let mut partial_since: Option<Instant> = None;
    // Frames already buffered during the handshake are processed first.
    loop {
        let mut frame_start = partial_since.unwrap_or(now);
        while let Some(body) = reader.next_frame() {
            let Some(inner) = weak.upgrade() else { return };
            let t = Instant::now();
            let decoded = decode_message(&body);
            let stats = FrameStats { first_byte: frame_start, complete: now, bytes: body.len(), decode: t.elapsed() };
            frame_start = now;
            let Ok((header, data)) = decoded else { continue };
            let Wire::Array(h) = &header else { continue };
            let kind = h.first().and_then(|w| w.as_i64()).unwrap_or(-1) as i32;
            let id = h.get(1).and_then(|w| w.as_i64()).unwrap_or(-1) as i32;
            match kind {
                res::PROMISE_SUCCESS | res::PROMISE_ERROR | res::PROMISE_ERROR_OBJ => {
                    let handler = inner.handlers.lock().unwrap().remove(&id);
                    if let Some(Handler::Call(tx)) = handler {
                        let r = if kind == res::PROMISE_SUCCESS {
                            Ok(data)
                        } else {
                            let v = data.into_json();
                            let (message, name) = if kind == res::PROMISE_ERROR {
                                (
                                    v.get("message").and_then(Value::as_str).unwrap_or("").to_string(),
                                    v.get("name").and_then(Value::as_str).map(str::to_string),
                                )
                            } else {
                                (v.to_string(), None)
                            };
                            Err(EngineError { kind, message, name, data: v })
                        };
                        let _ = tx.send((r, Some(stats)));
                    }
                }
                res::EVENT_FIRE => {
                    // Clone the callback out so it may call back into the client.
                    let cb = match inner.handlers.lock().unwrap().get(&id) {
                        Some(Handler::Event(cb)) => Some(cb.clone()),
                        _ => None,
                    };
                    if let Some(cb) = cb {
                        cb(data.into_json());
                    }
                }
                _ => {}
            }
        }
        // A partial frame left over started in the read that completed the last
        // frame (or earlier, if none completed).
        partial_since = (reader.buffered() > 0).then_some(frame_start);
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                now = Instant::now();
                if let Some(inner) = weak.upgrade() {
                    inner.bytes_rx.fetch_add(n as u64, Ordering::Relaxed);
                }
                reader.push(&buf[..n]);
            }
        }
    }
    if let Some(inner) = weak.upgrade() {
        inner.closed.store(true, Ordering::SeqCst);
        let pending: Vec<Handler> = inner.handlers.lock().unwrap().drain().map(|(_, h)| h).collect();
        for h in pending {
            if let Handler::Call(tx) = h {
                let _ = tx.send((Err(EngineError::transport("engine connection closed")), None));
            }
        }
        if let Some(f) = inner.on_close.lock().unwrap().take() {
            f();
        }
    }
}
