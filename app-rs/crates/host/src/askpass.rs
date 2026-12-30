//! P3-M1 (SSH-002, D27): ssh's questions as app dialogs.
//!
//! Every ssh the app starts gets `SSH_ASKPASS=<the app's own binary>` and
//! `SSH_ASKPASS_REQUIRE=force` (OpenSSH ≥ 8.4), so a password, a key
//! passphrase or "trust this new host key?" runs that binary with the prompt
//! as its argument. Started that way (the [`ENV_SOCKET`] variable is set), the
//! binary is a tiny client: it sends the prompt to the running app over a
//! private Unix socket, prints the answer and exits — 0 with an answer, 1 when
//! the user cancelled (ssh then gives up that question). The app shows the
//! dialog; nothing here logs a prompt's answer.
//!
//! The socket sits in the app's private (0700) ssh folder and every request
//! must carry the random token the app put in ssh's environment.

use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub const ENV_SOCKET: &str = "AGENT_STUDIO_ASKPASS_SOCKET";
pub const ENV_TOKEN: &str = "AGENT_STUDIO_ASKPASS_TOKEN";
/// Set per master: which host's ssh is asking.
pub const ENV_HOST: &str = "AGENT_STUDIO_ASKPASS_HOST";

/// One question from ssh.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskRequest {
    /// The host identity (`studio_core::ssh::host_id`), "" if unknown.
    pub host: String,
    pub prompt: String,
    /// ssh set SSH_ASKPASS_PROMPT=confirm (a yes / no question).
    pub confirm: bool,
}

#[derive(Serialize, Deserialize)]
struct Wire {
    token: String,
    #[serde(flatten)]
    req: AskRequest,
}

#[derive(Serialize, Deserialize)]
struct Reply {
    ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    answer: Option<String>,
}

/// Answers a question (blocking: may wait for the user). None = cancelled.
pub type Handler = Arc<dyn Fn(AskRequest) -> Option<String> + Send + Sync>;

/// The app's side: listens on `<dir>/askpass.sock` until dropped.
pub struct Server {
    pub socket: PathBuf,
    token: String,
    stop: Arc<AtomicBool>,
}

impl Server {
    pub fn start(dir: &Path, handler: Handler) -> Result<Server, String> {
        crate::ssh::ensure_private_dir(dir)?;
        let socket = dir.join("askpass.sock");
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).map_err(|e| format!("{}: {e}", socket.display()))?;
        let token = random_token()?;
        let stop = Arc::new(AtomicBool::new(false));
        let (tok, st) = (token.clone(), stop.clone());
        std::thread::Builder::new()
            .name("askpass".into())
            .spawn(move || {
                for conn in listener.incoming() {
                    if st.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(conn) = conn else { continue };
                    let (h, tok) = (handler.clone(), tok.clone());
                    let _ = std::thread::Builder::new().name("askpass-req".into()).spawn(move || serve(conn, &tok, &h));
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Server { socket, token, stop })
    }

    /// The environment every ssh gets (`program`: this app's binary).
    pub fn env(&self, program: &Path) -> Vec<(String, String)> {
        vec![
            ("SSH_ASKPASS".into(), program.to_string_lossy().into_owned()),
            ("SSH_ASKPASS_REQUIRE".into(), "force".into()),
            (ENV_SOCKET.into(), self.socket.to_string_lossy().into_owned()),
            (ENV_TOKEN.into(), self.token.clone()),
        ]
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the accept loop.
        let _ = UnixStream::connect(&self.socket);
        let _ = std::fs::remove_file(&self.socket);
    }
}

fn serve(mut conn: UnixStream, token: &str, handler: &Handler) {
    let mut line = String::new();
    // One line, bounded (a prompt is short).
    if BufReader::new((&conn).take(64 * 1024)).read_line(&mut line).is_err() {
        return;
    }
    let reply = match serde_json::from_str::<Wire>(&line) {
        Ok(w) if constant_eq(w.token.as_bytes(), token.as_bytes()) => match handler(w.req) {
            Some(a) => Reply { ok: true, answer: Some(a) },
            None => Reply { ok: false, answer: None },
        },
        _ => Reply { ok: false, answer: None },
    };
    let mut out = serde_json::to_string(&reply).unwrap_or_else(|_| "{\"ok\":false}".into());
    out.push('\n');
    let _ = conn.write_all(out.as_bytes());
}

fn constant_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn random_token() -> Result<String, String> {
    let mut b = [0u8; 16];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).map_err(|e| format!("/dev/urandom: {e}"))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// The binary was started by ssh as its askpass helper.
pub fn is_askpass_invocation() -> bool {
    std::env::var_os(ENV_SOCKET).is_some() && std::env::var_os("SSH_ASKPASS").is_some()
}

/// The helper: ask the app, print the answer. Returns the exit code.
pub fn client_main() -> i32 {
    let prompt = std::env::args().nth(1).unwrap_or_default();
    let (Some(socket), Some(token)) = (std::env::var_os(ENV_SOCKET), std::env::var(ENV_TOKEN).ok()) else { return 1 };
    let req = AskRequest {
        host: std::env::var(ENV_HOST).unwrap_or_default(),
        prompt,
        confirm: std::env::var("SSH_ASKPASS_PROMPT").is_ok_and(|v| v == "confirm"),
    };
    let Ok(mut conn) = UnixStream::connect(socket) else { return 1 };
    let mut msg = match serde_json::to_string(&Wire { token, req }) {
        Ok(m) => m,
        Err(_) => return 1,
    };
    msg.push('\n');
    if conn.write_all(msg.as_bytes()).is_err() {
        return 1;
    }
    let mut line = String::new();
    if BufReader::new(conn).read_line(&mut line).is_err() {
        return 1;
    }
    match serde_json::from_str::<Reply>(&line) {
        Ok(Reply { ok: true, answer }) => {
            let mut out = std::io::stdout();
            let _ = writeln!(out, "{}", answer.unwrap_or_default());
            let _ = out.flush();
            0
        }
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_token() {
        let dir = std::env::temp_dir().join(format!("as-askpass-{}", std::process::id()));
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let s2 = seen.clone();
        let server = Server::start(
            &dir,
            Arc::new(move |r: AskRequest| {
                s2.lock().unwrap().push(r.clone());
                (r.prompt != "no").then(|| format!("answer ✓ to {}", r.prompt))
            }),
        )
        .unwrap();
        let ask = |token: &str, prompt: &str| {
            let mut c = UnixStream::connect(&server.socket).unwrap();
            let w = Wire { token: token.into(), req: AskRequest { host: "u@h".into(), prompt: prompt.into(), confirm: false } };
            writeln!(c, "{}", serde_json::to_string(&w).unwrap()).unwrap();
            let mut line = String::new();
            BufReader::new(c).read_line(&mut line).unwrap();
            serde_json::from_str::<Reply>(&line).unwrap()
        };
        let r = ask(&server.token, "Mật khẩu:");
        assert!(r.ok);
        assert_eq!(r.answer.as_deref(), Some("answer ✓ to Mật khẩu:"));
        assert!(!ask(&server.token, "no").ok);
        assert!(!ask("wrong-token", "x").ok, "a wrong token is refused");
        assert_eq!(seen.lock().unwrap().len(), 2, "the handler never saw the bad token");
        let env = server.env(Path::new("/app/bin"));
        assert!(env.contains(&("SSH_ASKPASS_REQUIRE".into(), "force".into())));
        drop(server);
        assert!(!dir.join("askpass.sock").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
