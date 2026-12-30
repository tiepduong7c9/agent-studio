//! A pseudo-terminal running a shell on this machine (`portable-pty`, MIT;
//! PLAN D11): the sign-in dialog's terminal (ACCT-003). The shell's output
//! arrives on a reader thread; what it prints is never logged (a login can
//! show codes and links). SSH hosts get their own PTY with Phase 3.

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// What to run.
#[derive(Clone, Debug)]
pub struct PtySpec {
    /// The program (a shell).
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    /// The whole environment (None = this process's), plus TERM.
    pub env: Option<BTreeMap<String, String>>,
    pub cols: u16,
    pub rows: u16,
}

/// The user's shell from an environment (`$SHELL`), else the platform's.
pub fn shell_of(env: Option<&BTreeMap<String, String>>) -> String {
    let from = match env {
        Some(e) => e.get("SHELL").cloned(),
        None => std::env::var("SHELL").ok(),
    };
    from.filter(|s| !s.is_empty()).unwrap_or_else(|| if cfg!(target_os = "macos") { "/bin/zsh".into() } else { "/bin/bash".into() })
}

pub struct Pty {
    writer: Mutex<Box<dyn Write + Send>>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    child: Arc<Mutex<Box<dyn Child + Send + Sync>>>,
}

impl Pty {
    /// Start `spec`; `on_output` gets each chunk the program prints (on a
    /// reader thread), `on_exit` its exit code once the output ends.
    pub fn spawn(
        spec: &PtySpec,
        mut on_output: impl FnMut(Vec<u8>) + Send + 'static,
        on_exit: impl FnOnce(Option<u32>) + Send + 'static,
    ) -> anyhow::Result<Pty> {
        let pair = native_pty_system().openpty(PtySize { rows: spec.rows, cols: spec.cols, pixel_width: 0, pixel_height: 0 })?;
        let mut cmd = CommandBuilder::new(&spec.program);
        cmd.args(&spec.args);
        cmd.cwd(&spec.cwd);
        if let Some(env) = &spec.env {
            cmd.env_clear();
            for (k, v) in env {
                cmd.env(k, v);
            }
        }
        cmd.env("TERM", "xterm-256color");
        let child = pair.slave.spawn_command(cmd)?;
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;
        let child = Arc::new(Mutex::new(child));
        let waiter = child.clone();
        std::thread::Builder::new().name("pty-reader".into()).spawn(move || {
            let mut buf = [0u8; 8192];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => on_output(buf[..n].to_vec()),
                }
            }
            let code = waiter.lock().ok().and_then(|mut c| c.wait().ok()).map(|s| s.exit_code());
            on_exit(code);
        })?;
        Ok(Pty { writer: Mutex::new(writer), master: Mutex::new(pair.master), child })
    }

    /// Type into the terminal.
    pub fn write(&self, bytes: &[u8]) -> std::io::Result<()> {
        let mut w = self.writer.lock().map_err(|_| std::io::Error::other("pty writer poisoned"))?;
        w.write_all(bytes)?;
        w.flush()
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        if let Ok(m) = self.master.lock() {
            let _ = m.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 });
        }
    }

    /// Stop the program (the dialog closed or "Start again").
    pub fn kill(&self) {
        // try_lock: the reader thread holds the lock while it waits for an
        // exited child; a running one is never waited on.
        if let Ok(mut c) = self.child.try_lock() {
            if matches!(c.try_wait(), Ok(None)) {
                let _ = c.kill();
            }
        }
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        self.kill();
    }
}
