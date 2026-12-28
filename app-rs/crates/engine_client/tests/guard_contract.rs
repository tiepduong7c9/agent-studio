//! Engine guard contract (PLAN.md §2.8): two engine builds with different
//! ENGINE_IDs share one sandbox state dir (the second is a copy of the sandbox
//! engine with its BUILD_ID patched, under /tmp only). Connecting with one
//! build must never retire the other's daemon — at startup or on reconnect —
//! unless `allow_restart` (`--allow-engine-restart`) is set.

use engine_client::guard::GuardError;
use engine_client::hub::{self, Reconnect};
use engine_client::sandbox::Sandbox;
use std::process::Command;
use std::time::Duration;

fn alive(pid: u32) -> bool {
    Command::new("kill").arg("-0").arg(pid.to_string()).output().is_ok_and(|o| o.status.success())
}

fn conflict(e: anyhow::Error) -> studio_core::engine_guard::Conflict {
    match e.downcast::<GuardError>() {
        Ok(GuardError::Conflict(c)) => c,
        other => panic!("expected a guard conflict, got {other:?}"),
    }
}

#[test]
fn another_builds_daemon_is_never_retired_at_startup() {
    let sb = Sandbox::new().expect("sandbox");
    let a = sb.local_engine(false);
    let (ca, info_a) = a.connect("guard-a").expect("A starts its daemon");
    let pid_a = sb.pid().expect("A's pid");
    assert_eq!(
        a.running_daemons().unwrap().iter().map(|d| (d.pid, d.id.clone())).collect::<Vec<_>>(),
        vec![(pid_a, Some(info_a.version.clone()))]
    );

    let b = sb.other_build("b0b0b0b0", false).expect("second build");
    let id_b = b.engine_id().unwrap();
    assert_ne!(id_b, info_a.version);
    let c = conflict(b.connect("guard-b").map(|_| ()).unwrap_err());
    assert_eq!(c.selected, id_b);
    assert_eq!(c.running.len(), 1);
    assert_eq!((c.running[0].pid, c.running[0].id.as_deref()), (pid_a, Some(info_a.version.as_str())));

    std::thread::sleep(Duration::from_millis(300));
    assert!(alive(pid_a), "A's daemon still runs");
    assert_eq!(sb.pid(), Some(pid_a));
    ca.ping().expect("A's client is still connected");
    assert!(b.running_daemons().unwrap().iter().all(|d| d.id.as_deref() == Some(info_a.version.as_str())), "B started nothing");
}

#[test]
fn the_same_build_just_connects() {
    let sb = Sandbox::new().expect("sandbox");
    let (_c1, i1) = sb.local_engine(false).connect("guard-1").unwrap();
    let pid = sb.pid().unwrap();
    let (c2, i2) = sb.local_engine(false).connect("guard-2").expect("same build: no conflict");
    assert_eq!((i1.version, i1.socket), (i2.version, i2.socket));
    assert_eq!(sb.pid(), Some(pid), "the same daemon");
    c2.ping().unwrap();
}

#[test]
fn nothing_running_starts_the_selected_build() {
    let sb = Sandbox::new().expect("sandbox");
    let b = sb.other_build("c0c0c0c0", false).unwrap();
    let (c, info) = b.connect("guard-b").expect("no daemon yet: B starts its own");
    assert_eq!(info.version, b.engine_id().unwrap());
    c.ping().unwrap();
}

#[test]
fn allow_engine_restart_replaces_the_other_build() {
    let sb = Sandbox::new().expect("sandbox");
    let (ca, _) = sb.local_engine(false).connect("guard-a").unwrap();
    let pid_a = sb.pid().unwrap();
    let b = sb.other_build("d0d0d0d0", true).unwrap();
    let (cb, info_b) = b.connect("guard-b").expect("explicitly allowed");
    assert_eq!(info_b.version, b.engine_id().unwrap());
    assert!(!alive(pid_a), "A's daemon was retired, as asked");
    assert_ne!(sb.pid(), Some(pid_a));
    cb.ping().unwrap();
    assert!(ca.ping().is_err(), "A's old connection is gone");
}

#[test]
fn reconnect_refuses_when_another_build_took_over() {
    let sb = Sandbox::new().expect("sandbox");
    let a = sb.local_engine(false);
    let connect_a = a.connector("guard-a");
    let ca = connect_a().unwrap();
    // Another client (e.g. an updated Electron app) replaces the daemon with its build.
    let b = sb.other_build("e0e0e0e0", true).unwrap();
    let (_cb, info_b) = b.connect("guard-b").unwrap();
    let pid_b = sb.pid().unwrap();
    for _ in 0..100 {
        if ca.is_closed() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(ca.is_closed(), "A's connection dropped");

    let mut attempts = 0;
    let got = hub::reconnect_guarded(&*connect_a, |_| true, || 0, |n| attempts = n);
    match got {
        Reconnect::Refused(GuardError::Conflict(c)) => {
            assert_eq!(c.selected, a.engine_id().unwrap());
            assert_eq!(c.running.iter().map(|d| d.id.clone()).collect::<Vec<_>>(), vec![Some(info_b.version.clone())]);
        }
        Reconnect::Refused(e) => panic!("refused for another reason: {e}"),
        Reconnect::Connected(_) => panic!("reconnected by retiring B's daemon"),
        Reconnect::GaveUp => panic!("gave up instead of refusing"),
    }
    assert_eq!(attempts, 1, "a refusal is not retried");
    assert!(alive(pid_b), "B's daemon still runs");
    assert_eq!(sb.pid(), Some(pid_b));
}

#[test]
fn reconnect_after_the_same_build_restarts_still_works() {
    let mut sb = Sandbox::new().expect("sandbox");
    let connect = sb.local_engine(false).connector("guard-a");
    let c1 = connect().unwrap();
    sb.kill_daemon();
    for _ in 0..100 {
        if c1.is_closed() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    match hub::reconnect_guarded(&*connect, |_| true, || 0, |_| {}) {
        Reconnect::Connected(c) => {
            c.ping().unwrap();
        }
        _ => panic!("no daemon running: the guarded connector starts ours again"),
    }
}
