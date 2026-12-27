//! Connection lifecycle (ENGINE-PROTOCOL §1.5, CHAT-003/005): how the app gets
//! a connection again after the transport drops (daemon killed or restarted,
//! socket closed) and re-attaches a session. Blocking and std-only like the
//! rest of this crate; the app runs it on a background thread.
//!
//! - [`Connector`]: one way to (re)connect a host. For the local host it
//!   re-runs `connect-info`, which also starts the daemon again if it died.
//! - [`reconnect`]: Electron's backoff — waits 500, 1000, 2000, 4000, 8000,
//!   8000… ms (+0–400 ms jitter) before each of at most 10 attempts, then gives
//!   up (the banner then says "Connection lost.").
//! - [`attach`]: the attach protocol — subscribe first, then snapshot (§5.1).
//!   With [`crate::SessionThread::begin_resync`] it re-seats a thread without
//!   duplicates or gaps.

use crate::client::{Client, EngineError, Subscription};
use crate::engine;
use crate::Snapshot;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
pub use studio_core::session::{reconnect_delay_ms, EngineStatus, MAX_RECONNECT_ATTEMPTS, RECONNECT_JITTER_MS};

/// Makes a fresh connection to one host's daemon.
pub type Connector = Arc<dyn Fn() -> anyhow::Result<Client> + Send + Sync>;

/// The local engine: `connect-info` (ensures the daemon) + handshake.
pub fn local_connector(node: PathBuf, engine_dir: PathBuf, ctx: &str) -> Connector {
    let ctx = ctx.to_string();
    Arc::new(move || {
        let info = engine::connect_info(&node, &engine_dir)?;
        Client::connect(&info.socket, &ctx)
    })
}

/// 0..=400 ms without a random-number crate (the clock's low bits are plenty).
pub fn jitter_ms() -> u64 {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    u64::from(nanos) % (RECONNECT_JITTER_MS + 1)
}

/// Retry `connect` with backoff. `sleep` returns false to abandon (app quit);
/// `on_attempt(n)` runs before attempt n (1-based). None = gave up.
pub fn reconnect(
    connect: &dyn Fn() -> anyhow::Result<Client>,
    mut sleep: impl FnMut(Duration) -> bool,
    mut jitter: impl FnMut() -> u64,
    mut on_attempt: impl FnMut(u32),
) -> Option<Client> {
    for attempt in 0..MAX_RECONNECT_ATTEMPTS {
        if !sleep(Duration::from_millis(reconnect_delay_ms(attempt) + jitter())) {
            return None;
        }
        on_attempt(attempt + 1);
        if let Ok(c) = connect() {
            return Some(c);
        }
    }
    None
}

/// Subscribe to the session's events, then fetch its snapshot (§5.1). The
/// events arrive on the client's reader thread through `on_event`.
pub fn attach(
    client: &Client,
    sid: &str,
    on_event: impl Fn(Value) + Send + Sync + 'static,
) -> (Subscription, Result<Option<Snapshot>, EngineError>) {
    let sub = client.on_session_event(sid, on_event);
    let snap = client.snapshot(sid);
    (sub, snap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn gives_up_after_ten_attempts_with_electrons_backoff() {
        let waits = RefCell::new(Vec::new());
        let attempts = RefCell::new(Vec::new());
        let tries = RefCell::new(0);
        let fail = || -> anyhow::Result<Client> {
            *tries.borrow_mut() += 1;
            anyhow::bail!("daemon down")
        };
        let got = reconnect(
            &fail,
            |d| {
                waits.borrow_mut().push(d.as_millis() as u64);
                true
            },
            || 7,
            |n| attempts.borrow_mut().push(n),
        );
        assert!(got.is_none());
        assert_eq!(*tries.borrow(), 10);
        assert_eq!(*attempts.borrow(), (1..=10).collect::<Vec<_>>());
        assert_eq!(*waits.borrow(), vec![507, 1007, 2007, 4007, 8007, 8007, 8007, 8007, 8007, 8007]);
    }

    #[test]
    fn abandoned_while_waiting() {
        let tries = RefCell::new(0);
        let fail = || -> anyhow::Result<Client> {
            *tries.borrow_mut() += 1;
            anyhow::bail!("x")
        };
        let mut n = 0;
        let got = reconnect(
            &fail,
            |_| {
                n += 1;
                n < 3
            },
            || 0,
            |_| {},
        );
        assert!(got.is_none());
        assert_eq!(*tries.borrow(), 2, "the third wait was abandoned");
    }

    #[test]
    fn jitter_is_bounded() {
        for _ in 0..100 {
            assert!(jitter_ms() <= 400);
        }
    }
}
