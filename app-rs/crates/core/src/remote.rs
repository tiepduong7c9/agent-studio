//! P3-M2 (SSH-003…SSH-009): the pure half of "the engine on an SSH host".
//!
//! The IO (`host::remote`) runs these scripts and commands over the host's
//! ControlMaster; everything here is text in, text out:
//! - Electron's shell scripts from `src/main/ssh-provision.ts`, **verbatim**
//!   ([`NODE_PROBE`], [`native_script`], [`prune_script`]; a unit test checks
//!   every line against the TS source);
//! - the install layout `~/.agent-studio-server/<ENGINE_ID>/` (shared with the
//!   Electron app: one install per engine build) and the commands around it;
//! - parsing what those print (banner / MOTD lines from a login shell are
//!   skipped, as Electron does);
//! - the remote engine guard's inputs (`ps` over exec → `engine_guard`);
//! - the per-host connection states, labels and the background retry schedule.
//!
//! One deliberate change from Electron: paths are absolute (`<home>/…`, the
//! home read by the first command) instead of relative to the login shell's
//! working folder. On a real host they are the same folder; in tests, where a
//! command's `HOME` is pointed at a temp folder, a relative path would fall
//! through to the real home.

use crate::ssh::shell_quote;
use serde::Serialize;

/// The remote install root, under the remote home (`ssh-provision.ts` BASE).
pub const BASE: &str = ".agent-studio-server";

/// A remote command's time limit while provisioning: the upload of a
/// ~15 MB tarball over a slow link, and `npm pack` of the ~300 MB native.
pub const UPLOAD_TIMEOUT_S: u64 = 600;
pub const NATIVE_TIMEOUT_S: u64 = 900;
/// Every other provisioning command (probe, version, tar, connect-info).
pub const STEP_TIMEOUT_S: u64 = 60;

/// `~/.agent-studio-server/<id>` relative to the home (Electron's `remoteDir`).
pub fn remote_dir(engine_id: &str) -> String {
    format!("{BASE}/{engine_id}")
}

/// The absolute install folder on a host whose `$HOME` is `home`.
pub fn install_dir(home: &str, engine_id: &str) -> String {
    format!("{}/{}", home.trim_end_matches('/'), remote_dir(engine_id))
}

/// The last non-empty, trimmed line (Electron's `lastLine`): skips banner /
/// MOTD output a login shell may print first.
pub fn last_line(s: &str) -> &str {
    s.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("")
}

// ── Node on the host (SSH-004) ──────────────────────────────────────────────

/// `ssh-provision.ts` NODE_PROBE, verbatim: prints "<abs-node-path>\t<version>"
/// for a usable Node, or nothing. A non-interactive `sh -lc` doesn't source
/// ~/.bashrc, so nvm / fnm and common folders are probed too.
pub const NODE_PROBE: &str = r#"n=$(command -v node 2>/dev/null) || true
if [ -z "$n" ] && [ -s "$HOME/.nvm/nvm.sh" ]; then . "$HOME/.nvm/nvm.sh" >/dev/null 2>&1; n=$(command -v node 2>/dev/null) || true; fi
if [ -z "$n" ] && command -v fnm >/dev/null 2>&1; then eval "$(fnm env 2>/dev/null)" >/dev/null 2>&1; n=$(command -v node 2>/dev/null) || true; fi
if [ -z "$n" ]; then for d in /usr/local/bin /opt/homebrew/bin /usr/bin "$HOME/.local/bin"; do [ -x "$d/node" ] && { n="$d/node"; break; }; done; fi
if [ -z "$n" ]; then for d in "$HOME"/.nvm/versions/node/*/bin "$HOME"/.fnm/node-versions/*/installation/bin; do [ -x "$d/node" ] && n="$d/node"; done; fi
[ -n "$n" ] && printf "%s\t%s\n" "$n" "$("$n" --version 2>/dev/null)""#;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RemoteNode {
    pub path: String,
    pub version: String,
}

/// Electron's `resolveRemoteNode` checks, with its messages.
pub fn parse_node_probe(stdout: &str) -> Result<RemoteNode, String> {
    let line = last_line(stdout);
    let (path, version) = line.split_once('\t').map(|(p, v)| (p.trim(), v.trim())).unwrap_or(("", ""));
    let major = version.strip_prefix('v').and_then(|v| v.split('.').next()).and_then(|m| m.parse::<u32>().ok());
    let Some(major) = major.filter(|_| !path.is_empty() && version.contains('.')) else {
        return Err("Agent Studio engine requires Node.js (>=18) on the remote host, but `node` was not found on PATH (checked nvm, fnm, and common install locations).".into());
    };
    if major < 18 {
        return Err(format!("Remote Node.js is too old ({version}); need >=18."));
    }
    Ok(RemoteNode { path: path.to_string(), version: version.to_string() })
}

// ── the install (SSH-004) ───────────────────────────────────────────────────

/// `<node> <dir>/dist/cli.js version 2>/dev/null || true` (the cached-install check).
pub fn version_check_command(node: &str, dir: &str) -> String {
    format!("{} {} version 2>/dev/null || true", shell_quote(node), shell_quote(&format!("{dir}/dist/cli.js")))
}

/// The verify after unpacking (fails loudly).
pub fn version_command(node: &str, dir: &str) -> String {
    format!("{} {} version", shell_quote(node), shell_quote(&format!("{dir}/dist/cli.js")))
}

pub fn mkdir_command(dir: &str) -> String {
    format!("mkdir -p {}", shell_quote(dir))
}

/// Where the tarball is uploaded (inside the versioned folder).
pub fn tarball_path(dir: &str) -> String {
    format!("{dir}/engine.tgz")
}

pub fn extract_command(dir: &str) -> String {
    format!("cd {} && tar xzf engine.tgz && rm -f engine.tgz", shell_quote(dir))
}

/// `ssh-provision.ts` nativeScript, verbatim: makes sure the engine has the
/// Claude native binary for the host's own platform, from the shared
/// `~/.agent-studio-server/natives/` cache (`npm pack` on a miss).
/// `remote_dir` is relative to the home ([`remote_dir`]), as in Electron.
pub fn native_script(remote_dir: &str, node_path: &str) -> String {
    [
        "set -e".to_string(),
        format!("node={}", shell_quote(node_path)),
        r#"PATH="$(dirname "$node"):$PATH"; export PATH"#.to_string(),
        format!("nm=\"$HOME\"/{}/node_modules", shell_quote(remote_dir)),
        r#"sdk="$nm/@anthropic-ai/claude-agent-sdk""#.to_string(),
        r#"[ -d "$sdk" ] || { echo "SKIP no-sdk"; exit 0; }"#.to_string(),
        r#"ver=$("$node" -p "require(process.argv[1]).version" "$sdk/package.json")"#.to_string(),
        r#"case "$(uname -s)" in Linux) o=linux;; Darwin) o=darwin;; *) echo "unsupported remote OS: $(uname -s)" >&2; exit 1;; esac"#.to_string(),
        r#"case "$(uname -m)" in x86_64|amd64) a=x64;; aarch64|arm64) a=arm64;; *) echo "unsupported remote CPU: $(uname -m)" >&2; exit 1;; esac"#.to_string(),
        r#"if [ "$o" = linux ]; then"#.to_string(),
        r#"  if (ldd --version 2>&1 | grep -qi musl) || ls /lib/ld-musl-* >/dev/null 2>&1; then"#.to_string(),
        r#"    cands="claude-agent-sdk-linux-$a-musl claude-agent-sdk-linux-$a""#.to_string(),
        "  else".to_string(),
        r#"    cands="claude-agent-sdk-linux-$a claude-agent-sdk-linux-$a-musl""#.to_string(),
        "  fi".to_string(),
        "else".to_string(),
        r#"  cands="claude-agent-sdk-$o-$a""#.to_string(),
        "fi".to_string(),
        r#"for c in $cands; do [ -x "$nm/@anthropic-ai/$c/claude" ] && { echo "OK $c"; exit 0; }; done"#.to_string(),
        "pkg=${cands%% *}".to_string(),
        r#"cache="$HOME/.agent-studio-server/natives/$pkg-$ver""#.to_string(),
        r#"if [ ! -x "$cache/claude" ]; then"#.to_string(),
        r#"  command -v npm >/dev/null 2>&1 || { echo "npm is required on the remote host to install the Claude native binary (@anthropic-ai/$pkg@$ver)" >&2; exit 1; }"#.to_string(),
        r#"  tmp="$cache.tmp.$$""#.to_string(),
        r#"  rm -rf "$tmp"; mkdir -p "$tmp/x""#.to_string(),
        r#"  ( cd "$tmp" && npm pack "@anthropic-ai/$pkg@$ver" --silent >/dev/null )"#.to_string(),
        r#"  tar xzf "$tmp"/*.tgz -C "$tmp/x""#.to_string(),
        r#"  rm -rf "$cache"; mkdir -p "$(dirname "$cache")""#.to_string(),
        r#"  mv "$tmp/x/package" "$cache""#.to_string(),
        r#"  rm -rf "$tmp""#.to_string(),
        r#"  chmod +x "$cache/claude""#.to_string(),
        "fi".to_string(),
        r#"mkdir -p "$nm/@anthropic-ai""#.to_string(),
        r#"rm -rf "$nm/@anthropic-ai/$pkg""#.to_string(),
        r#"ln -s "$cache" "$nm/@anthropic-ai/$pkg""#.to_string(),
        r#"echo "INSTALLED $pkg""#.to_string(),
    ]
    .join("\n")
}

/// `ssh-provision.ts` pruneOldEngines' script, verbatim: removes installs
/// other than `keep` (and the natives cache) unless a running process still
/// names one. Run once the current engine's daemon is up.
pub fn prune_script(keep: &str) -> String {
    [
        format!("cd \"$HOME\"/{} 2>/dev/null || exit 0", shell_quote(BASE)),
        "inuse() {".to_string(),
        r#"  if [ -d /proc/self ]; then cat /proc/[0-9]*/cmdline 2>/dev/null | tr '\0' '\n'; else ps -axo command= 2>/dev/null; fi |"#
            .to_string(),
        r#"    P="$1" awk 'index($0, ENVIRON["P"]) { f = 1 } END { exit !f }'"#.to_string(),
        "}".to_string(),
        "for d in */; do".to_string(),
        "  d=${d%/}".to_string(),
        format!("  case \"$d\" in natives|{}|'*') continue;; esac", shell_quote(keep)),
        format!("  inuse {}\"$d/\" && continue", shell_quote(&format!("/{BASE}/"))),
        r#"  rm -rf -- "./$d""#.to_string(),
        "done".to_string(),
    ]
    .join("\n")
}

/// What the native script printed (its last line): "OK <pkg>", "INSTALLED
/// <pkg>" or "SKIP no-sdk".
pub fn native_outcome(stdout: &str) -> &str {
    last_line(stdout)
}

/// Electron's message when the native script fails.
pub fn native_error(stderr: &str, code: Option<i32>) -> String {
    let e = stderr.trim();
    let why = if e.is_empty() { format!("exit {}", code.map_or("?".to_string(), |c| c.to_string())) } else { e.to_string() };
    format!("Could not install the Claude native binary on the remote host: {why}")
}

// ── the daemon (SSH-005) ────────────────────────────────────────────────────

/// `<node> <dir>/dist/cli.js connect-info`: ensures the remote daemon
/// (retiring other builds of its state dir — the app's guard runs first) and
/// prints `{"socket": …, "version": …}`. Like Electron's remote connect, no
/// AGENT_STUDIO_MCP (only the desktop's local engine gets the studio tools).
pub fn connect_info_command(node: &str, dir: &str) -> String {
    format!("{} {} connect-info", shell_quote(node), shell_quote(&format!("{dir}/dist/cli.js")))
}

/// The remote engine's state dir (`STATE_DIR` = `$HOME/.agent-studio`).
pub fn state_dir(home: &str) -> String {
    format!("{}/.agent-studio", home.trim_end_matches('/'))
}

/// This user's processes on the host, for the remote engine guard: the uid on
/// the first line, then `pid uid command` lines. `-A -ww -o …args=` means the
/// same to procps (Linux) and BSD ps (macOS).
pub const PS_COMMAND: &str = "id -u; ps -A -ww -o pid=,uid=,args=";

/// [`PS_COMMAND`]'s output → this user's processes (banner lines before the
/// uid are skipped).
pub fn parse_remote_ps(stdout: &str) -> Option<Vec<crate::engine_guard::ProcLine>> {
    let mut lines = stdout.lines();
    let uid = lines.by_ref().find_map(|l| l.trim().parse::<u32>().ok())?;
    let rest: Vec<&str> = lines.collect();
    Some(crate::engine_guard::parse_ps(&rest.join("\n"), uid))
}

/// The name of the local end of a host's tunnel, next to its master socket
/// (16 hex digits like the master, plus `.e`).
pub fn tunnel_name(host_id: &str) -> String {
    format!("{}.e", crate::ssh::control_name(host_id))
}

/// `env K='v' … ` before a remote command (empty for none). Tests point
/// HOME, XDG_RUNTIME_DIR and TMPDIR at a temp folder with it.
pub fn env_prefix(env: &[(String, String)]) -> String {
    if env.is_empty() {
        return String::new();
    }
    let parts: Vec<String> = env.iter().map(|(k, v)| format!("{k}={}", shell_quote(v))).collect();
    format!("env {} ", parts.join(" "))
}

// ── connection states (SSH-007 / SSH-008) ───────────────────────────────────

/// One host's connection as the app shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum RemoteState {
    /// SSH is connecting (or asking for a password).
    Connecting,
    /// Uploading / unpacking / linking the engine.
    Installing,
    /// connect-info and the tunnel.
    Starting,
    Connected,
    /// The link dropped: Electron's 10 tries with backoff.
    Reconnecting,
    /// The tries ran out: retried in the background (15 s, 30 s, 60 s, then
    /// every 120 s) and by Reconnect.
    Lost,
    /// Won't get better by waiting (no Node, the guard refused another
    /// build, a provisioning failure): only Reconnect tries again.
    Error,
    /// Saved, not connected on purpose (Disconnect).
    Off,
}

/// The status words in the Remote Hosts dialog (Electron's "connected",
/// "reconnecting", "lost" plus the Rust app's extra steps).
pub fn state_label(s: RemoteState) -> &'static str {
    match s {
        RemoteState::Connecting => "connecting…",
        RemoteState::Installing => "installing Agent Studio…",
        RemoteState::Starting => "starting the engine…",
        RemoteState::Connected => "connected",
        RemoteState::Reconnecting => "reconnecting…",
        RemoteState::Lost => "lost",
        RemoteState::Error => "error",
        RemoteState::Off => "not connected",
    }
}

/// The transport status word the prune gate reads (`studio_core::notify`).
pub fn gate_status(s: RemoteState) -> &'static str {
    match s {
        RemoteState::Connected => "connected",
        RemoteState::Reconnecting | RemoteState::Connecting | RemoteState::Installing | RemoteState::Starting => "reconnecting",
        _ => "lost",
    }
}

/// Busy: Disconnect is offered (Electron: connected or reconnecting hosts).
pub fn is_live(s: RemoteState) -> bool {
    matches!(
        s,
        RemoteState::Connecting | RemoteState::Installing | RemoteState::Starting | RemoteState::Connected | RemoteState::Reconnecting
    )
}

/// Electron's renderer retries lost hosts after 15 s, 30 s, 60 s, then every
/// 120 s. `n` = retries so far.
pub fn lost_retry_delay_s(n: u32) -> u64 {
    match n {
        0 => 15,
        1 => 30,
        2 => 60,
        _ => 120,
    }
}

/// What a provisioning step reports (for "Installing Agent Studio on <host>…").
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum Step {
    /// Looking for Node and the cached install.
    Checking,
    /// Uploading `bytes` of the tarball.
    Uploading {
        bytes: u64,
    },
    Unpacking,
    /// The Claude native binary (may download on a cache miss).
    Native,
    /// connect-info + the tunnel.
    Starting,
}

pub fn step_label(s: &Step, host: &str) -> String {
    match s {
        Step::Checking => format!("Checking Agent Studio on {host}…"),
        Step::Uploading { bytes } => {
            format!("Installing Agent Studio on {host}… (uploading {:.1} MB)", *bytes as f64 / 1_048_576.0)
        }
        Step::Unpacking => format!("Installing Agent Studio on {host}… (unpacking)"),
        Step::Native => format!("Installing Agent Studio on {host}… (Claude binary)"),
        Step::Starting => format!("Starting the engine on {host}…"),
    }
}

pub fn step_state(s: &Step) -> RemoteState {
    match s {
        Step::Checking | Step::Uploading { .. } | Step::Unpacking | Step::Native => RemoteState::Installing,
        Step::Starting => RemoteState::Starting,
    }
}

/// The Remote Hosts dialog's empty state (Electron's text).
pub const EMPTY_HOSTS: &str = "No remote hosts yet. Connect one to get started.";

/// The host key a session's `host` field becomes in Electron's per-host
/// status map (`ssh:<user@host>`).
pub fn host_key(id: &str) -> String {
    format!("ssh:{id}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_probe_parsing_matches_electron() {
        let ok = parse_node_probe("Welcome to Ubuntu\n\n/home/u/.nvm/versions/node/v22.3.0/bin/node\tv22.3.0\n").unwrap();
        assert_eq!(ok, RemoteNode { path: "/home/u/.nvm/versions/node/v22.3.0/bin/node".into(), version: "v22.3.0".into() });
        assert!(parse_node_probe("").unwrap_err().contains("requires Node.js (>=18)"));
        assert!(parse_node_probe("/usr/bin/node\t").unwrap_err().contains("requires Node.js (>=18)"));
        assert_eq!(parse_node_probe("/usr/bin/node\tv16.20.2").unwrap_err(), "Remote Node.js is too old (v16.20.2); need >=18.");
        assert!(parse_node_probe("/opt/nöde/bin/node\tv18.0.0").is_ok(), "non-ASCII path");
    }

    #[test]
    fn layout_and_commands() {
        assert_eq!(remote_dir("0.5.13+1e41e85e"), ".agent-studio-server/0.5.13+1e41e85e");
        assert_eq!(install_dir("/home/u/", "x"), "/home/u/.agent-studio-server/x");
        let dir = "/home/tiệp/.agent-studio-server/1+ab";
        assert_eq!(
            version_check_command("/usr/bin/node", dir),
            "'/usr/bin/node' '/home/tiệp/.agent-studio-server/1+ab/dist/cli.js' version 2>/dev/null || true"
        );
        assert_eq!(extract_command("/h/it's"), "cd '/h/it'\\''s' && tar xzf engine.tgz && rm -f engine.tgz");
        assert_eq!(connect_info_command("/n", "/d"), "'/n' '/d/dist/cli.js' connect-info");
        assert_eq!(last_line("motd\n  0.5.13+1e41e85e  \n\n"), "0.5.13+1e41e85e");
        assert_eq!(state_dir("/home/u/"), "/home/u/.agent-studio");
        assert_eq!(tunnel_name("u@h").len(), 18);
        assert_eq!(env_prefix(&[]), "");
        assert_eq!(env_prefix(&[("HOME".into(), "/tmp/a b".into())]), "env HOME='/tmp/a b' ");
    }

    #[test]
    fn remote_ps() {
        let out = "banner\n501\n  10 501 /usr/bin/node /h/.agent-studio-server/x/dist/daemon.js --engine-id=x\n  11 0 root thing\n";
        let p = parse_remote_ps(out).unwrap();
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].pid, 10);
        assert!(parse_remote_ps("no uid here").is_none());
    }

    #[test]
    fn retry_schedule_and_states() {
        let d: Vec<u64> = (0..6).map(lost_retry_delay_s).collect();
        assert_eq!(d, vec![15, 30, 60, 120, 120, 120]);
        assert_eq!(state_label(RemoteState::Lost), "lost");
        assert_eq!(gate_status(RemoteState::Installing), "reconnecting");
        assert!(is_live(RemoteState::Reconnecting) && !is_live(RemoteState::Lost) && !is_live(RemoteState::Off));
        assert_eq!(step_label(&Step::Uploading { bytes: 14_634_638 }, "vm"), "Installing Agent Studio on vm… (uploading 14.0 MB)");
        assert_eq!(step_state(&Step::Starting), RemoteState::Starting);
    }

    /// The scripts are Electron's, line for line: every line without an
    /// interpolated value appears in `src/main/ssh-provision.ts` as a JS
    /// string literal.
    #[test]
    fn scripts_are_verbatim_from_ssh_provision_ts() {
        let ts_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../src/main/ssh-provision.ts");
        let Ok(ts) = std::fs::read_to_string(&ts_path) else {
            panic!("{} missing", ts_path.display());
        };
        let js = |line: &str| line.replace('\\', "\\\\");
        let found = |line: &str| ['\'', '"', '`'].iter().any(|q| ts.contains(&format!("{q}{}{q}", js(line))));
        let marker_dir = "MARKER-DIR";
        let marker_node = "MARKER-NODE";
        let marker_keep = "MARKER-KEEP";
        let mut checked = 0;
        for script in [NODE_PROBE.to_string(), native_script(marker_dir, marker_node), prune_script(marker_keep)] {
            for line in script.lines() {
                if line.contains("MARKER-") || line.contains("'.agent-studio-server'") || line.contains("'/.agent-studio-server/'") {
                    continue;
                }
                assert!(found(line), "not in ssh-provision.ts: {line}");
                checked += 1;
            }
        }
        assert!(checked > 40, "{checked} lines checked");
        // The interpolated lines, in the TS template form.
        assert!(ts.contains("`node=${shellQuote(nodePath)}`"));
        assert!(ts.contains("`nm=\"$HOME\"/${shellQuote(remoteDir)}/node_modules`"));
        assert!(ts.contains("`cd \"$HOME\"/${shellQuote(BASE)} 2>/dev/null || exit 0`"));
        assert!(ts.contains("`  case \"$d\" in natives|${shellQuote(keep)}|'*') continue;; esac`"));
        assert!(ts.contains("`  inuse ${shellQuote('/' + BASE + '/')}\"$d/\" && continue`"));
        assert!(native_script("a", "b").contains("node='b'\n") && native_script("a", "b").contains("nm=\"$HOME\"/'a'/node_modules"));
    }
}
