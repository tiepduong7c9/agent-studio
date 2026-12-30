//! Engine-build guard (PLAN.md §2.8): the Rust app must never retire the
//! user's engine daemon by starting another build.
//!
//! `cli.js connect-info` ends in `ensureDaemon()` (ENGINE-PROTOCOL.md §1.3):
//! when nothing answers on the socket of ITS build, it SIGTERMs every engine
//! daemon of the same state dir with a different (or unknown) `--engine-id=`
//! and starts its own. So before running it, the app lists the running engine
//! daemons (`ps`), recognises them the way `engine/src/daemon-procs.ts` does
//! ([`parse_daemon_cmd`] is a port of `parseDaemonCmd`), and decides with
//! [`verdict`]. The process listing itself is IO and lives in
//! `engine_client::guard`.
//!
//! Pure: no IO. The texts the app shows for each outcome are here too.

/// Marks on a daemon's command line (`daemon-procs.ts`).
pub const ENGINE_ID_ARG: &str = "--engine-id=";
pub const STATE_DIR_ARG: &str = "--state-dir=";

/// The flag that lets the app start its engine even if another build runs.
pub const ALLOW_RESTART_FLAG: &str = "--allow-engine-restart";

/// What a recognised daemon command line says about itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DaemonCmd {
    /// `--engine-id=` (or the remote install dir's id); None = can't tell.
    pub id: Option<String>,
    /// `--state-dir=`; None = not on the command line (older daemons).
    pub state_dir: Option<String>,
}

/// First value of `prefix` at the start of a whitespace-separated word
/// (`(?:^|\s)PREFIX(\S+)`).
fn arg(cmd: &str, prefix: &str) -> Option<String> {
    let mut from = 0;
    while let Some(i) = cmd[from..].find(prefix).map(|i| i + from) {
        let at_word = i == 0 || cmd[..i].ends_with(char::is_whitespace);
        let rest = &cmd[i + prefix.len()..];
        let val: &str = rest.split(char::is_whitespace).next().unwrap_or("");
        if at_word && !val.is_empty() {
            return Some(val.to_string());
        }
        from = i + prefix.len();
    }
    None
}

/// `(?=\s|$)` after a match ending at byte `end`.
fn word_ends(cmd: &str, end: usize) -> bool {
    cmd[end..].chars().next().is_none_or(char::is_whitespace)
}

/// Byte offsets of every `/daemon.js` or `/cli.js daemon` that ends a word
/// (the `DAEMON_TAIL` of `daemon-procs.ts`), i.e. where the `/` before it is.
fn daemon_tails(cmd: &str) -> Vec<usize> {
    let mut out = Vec::new();
    for (i, _) in cmd.match_indices('/') {
        let rest = &cmd[i..];
        if rest.starts_with("/daemon.js") && word_ends(cmd, i + "/daemon.js".len()) {
            out.push(i);
        } else if let Some(after) = rest.strip_prefix("/cli.js") {
            let trimmed = after.trim_start();
            let ws = after.len() - trimmed.len();
            if ws > 0 && trimmed.starts_with("daemon") {
                let end = i + "/cli.js".len() + ws + "daemon".len();
                if word_ends(cmd, end) {
                    out.push(i);
                }
            }
        }
    }
    out
}

/// Port of `parseDaemonCmd`, a little wider: for one of our engine daemons'
/// command lines, its identity and state dir; None for anything else. Ours run
/// `…/dist/daemon.js` (spawned) or `…/dist/cli.js daemon` (foreground) from an
/// app's `Resources/engine/dist`, a remote install `~/.agent-studio-server/<id>/dist`,
/// or `own_dist` (the selected engine's own `dist` folder) — those the engine
/// recognises — and, unlike the engine, from anywhere when the line carries the
/// `--engine-id=` marker (e.g. a repo or dev build's daemon). Wider is the safe
/// side here: the guard may refuse more often than the engine would retire,
/// never less.
pub fn parse_daemon_cmd(cmd: &str, own_dist: &str) -> Option<DaemonCmd> {
    let own = own_dist.trim_end_matches('/');
    let marked = arg(cmd, ENGINE_ID_ARG).is_some();
    let mut remote_id: Option<String> = None;
    let mut local = false;
    for tail in daemon_tails(cmd) {
        let before = &cmd[..tail];
        if (marked && before.ends_with("/dist")) || before.ends_with("/Resources/engine/dist") || (!own.is_empty() && before.ends_with(own))
        {
            local = true;
        }
        if remote_id.is_none() {
            if let Some(dir) = before.strip_suffix("/dist") {
                if let Some(pos) = dir.rfind("/.agent-studio-server/") {
                    let seg = &dir[pos + "/.agent-studio-server/".len()..];
                    if !seg.is_empty() && !seg.contains(['/', ' ', '\t', '\n']) {
                        remote_id = Some(seg.to_string());
                    }
                }
            }
        }
    }
    if remote_id.is_none() && !local {
        return None;
    }
    Some(DaemonCmd { id: arg(cmd, ENGINE_ID_ARG).or(remote_id), state_dir: arg(cmd, STATE_DIR_ARG) })
}

/// One process from `ps -axo pid=,uid=,command=` (already this user's).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcLine {
    pub pid: u32,
    pub cmd: String,
}

/// `ps -axo pid=,uid=,command=` output → this user's processes.
pub fn parse_ps(text: &str, uid: u32) -> Vec<ProcLine> {
    text.lines()
        .filter_map(|line| {
            let mut it = line.trim_start().splitn(2, char::is_whitespace);
            let pid = it.next()?.parse().ok()?;
            let rest = it.next()?.trim_start();
            let mut it = rest.splitn(2, char::is_whitespace);
            let u: u32 = it.next()?.parse().ok()?;
            let cmd = it.next().unwrap_or("").trim_start().to_string();
            (u == uid && !cmd.is_empty()).then_some(ProcLine { pid, cmd })
        })
        .collect()
}

/// An engine daemon running on the state dir in question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningDaemon {
    pub pid: u32,
    /// None: its command line doesn't say (an old daemon) — counts as another build.
    pub id: Option<String>,
}

fn same_dir(a: &str, b: &str) -> bool {
    let n = |s: &str| if s.len() > 1 { s.trim_end_matches('/').to_string() } else { s.to_string() };
    n(a) == n(b)
}

/// The engine daemons among `procs` that use `state_dir`. A daemon whose
/// command line has no `--state-dir=` is taken to use `default_state_dir`
/// (the user's `~/.agent-studio`), as `daemonStateDir` falls back to.
pub fn daemons_on(procs: &[ProcLine], state_dir: &str, default_state_dir: &str, own_dist: &str) -> Vec<RunningDaemon> {
    procs
        .iter()
        .filter_map(|p| {
            let d = parse_daemon_cmd(&p.cmd, own_dist)?;
            let dir = d.state_dir.as_deref().unwrap_or(default_state_dir);
            same_dir(dir, state_dir).then_some(RunningDaemon { pid: p.pid, id: d.id })
        })
        .collect()
}

/// Whether the app may run `connect-info` with the selected engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Safe: nothing runs (ours will start), or a daemon of the selected build
    /// already runs (connect-info just connects to it), or the user allowed a restart.
    Connect,
    /// Only daemons of other builds run on this state dir: connect-info would
    /// retire them. Refuse.
    Conflict(Conflict),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// ENGINE_ID of the engine the app would start.
    pub selected: String,
    /// The other builds' daemons it would stop.
    pub running: Vec<RunningDaemon>,
}

/// The decision. A running daemon of the selected build means `ensureDaemon`
/// returns before retiring anything (its socket answers), even if a stray
/// daemon of another build also runs — that one isn't ours to judge.
pub fn verdict(selected: &str, running: &[RunningDaemon], allow_restart: bool) -> Verdict {
    if allow_restart || running.iter().any(|d| d.id.as_deref() == Some(selected)) {
        return Verdict::Connect;
    }
    if running.is_empty() {
        Verdict::Connect
    } else {
        Verdict::Conflict(Conflict { selected: selected.to_string(), running: running.to_vec() })
    }
}

/// A full-window message shown instead of the workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    pub title: String,
    pub paragraphs: Vec<String>,
}

fn build_list(c: &Conflict) -> String {
    c.running.iter().map(|d| format!("{}, pid {}", d.id.as_deref().unwrap_or("an unknown build"), d.pid)).collect::<Vec<_>>().join("; ")
}

/// Shown at startup when another build's daemon runs.
pub fn conflict_screen(c: &Conflict) -> Screen {
    Screen {
        title: "Another engine build is running".into(),
        paragraphs: vec![
            format!(
                "The Agent Studio engine that is running ({}) is a different build from the one this app would use ({}).",
                build_list(c),
                c.selected
            ),
            "Starting this app's engine would stop the running one: its running turns would stop, its sessions would be \
             suspended, and the other app connected to it would be disconnected. So this app did not connect."
                .into(),
            "To use the Rust app next to the installed Agent Studio, let both use the same engine: quit whatever started \
             the other build (another Agent Studio copy or a dev build), open the installed Agent Studio once so it starts \
             its own engine, then open this app again."
                .into(),
            format!("To replace the running engine anyway, open this app with {ALLOW_RESTART_FLAG}, from Terminal:"),
            format!("    open -a \"Agent Studio GPUI\" --args {ALLOW_RESTART_FLAG}"),
        ],
    }
}

/// The connection banner after a reconnect was refused (the daemon went away
/// and another build's daemon is running now).
pub fn conflict_banner(c: &Conflict) -> String {
    format!(
        "Connection lost — the engine now running ({}) is another build than this app's ({}). Not replacing it; \
         reopen this app (or use {ALLOW_RESTART_FLAG}).",
        build_list(c),
        c.selected
    )
}

/// P3-M2: the remote engine guard refused on an SSH host (another app — or
/// another version of the Electron app — runs a different engine build there).
pub fn remote_conflict_message(c: &Conflict, host: &str) -> String {
    format!(
        "Another engine build is running on {host} ({}); this app's engine is {}. Connecting would stop it and \
         suspend its sessions, so this app did not connect. Use the same Agent Studio version on both apps, or \
         open this app with {ALLOW_RESTART_FLAG} to replace it.",
        build_list(c),
        c.selected
    )
}

/// Shown when no installed Agent Studio app (and no override) is found.
pub fn no_engine_screen(looked: &[String]) -> Screen {
    Screen {
        title: "Agent Studio (Electron) is not installed".into(),
        paragraphs: vec![
            "This app uses the engine of the installed Agent Studio app, so both share one engine and never stop each \
             other's. It looked in:"
                .into(),
            looked.iter().map(|l| format!("  {l}")).collect::<Vec<_>>().join("\n"),
            "Install Agent Studio in /Applications, or point this app at another copy with \
             AGENT_STUDIO_ELECTRON_APP=/path/to/Agent Studio.app, or at an engine folder with \
             AGENT_STUDIO_ENGINE_DIR (and AGENT_STUDIO_NODE for the Node binary)."
                .into(),
        ],
    }
}

/// Shown when the running daemons can't be listed (then we can't promise
/// connect-info won't retire one).
pub fn cannot_check_screen(why: &str) -> Screen {
    Screen {
        title: "Couldn't check the running engine".into(),
        paragraphs: vec![
            format!("Listing the running engine daemons failed: {why}"),
            "Without that check, connecting could stop an engine of another build, so this app did not connect.".into(),
            format!("Open this app with {ALLOW_RESTART_FLAG} to connect without the check."),
        ],
    }
}

/// Any other startup failure.
pub fn startup_error_screen(err: &str) -> Screen {
    Screen { title: "Couldn't connect to the engine".into(), paragraphs: vec![err.to_string()] }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: &str = "/Users/u/repo/engine/dist";

    fn d(pid: u32, id: Option<&str>) -> RunningDaemon {
        RunningDaemon { pid, id: id.map(str::to_string) }
    }

    #[test]
    fn parses_the_installed_apps_daemon_with_spaces_in_the_path() {
        let cmd = "/Applications/Agent Studio.app/Contents/MacOS/Agent Studio /Applications/Agent Studio.app/Contents/Resources/engine/dist/daemon.js --engine-id=0.5.13+a2c19be3 --state-dir=/Users/u/.agent-studio";
        assert_eq!(
            parse_daemon_cmd(cmd, OWN),
            Some(DaemonCmd { id: Some("0.5.13+a2c19be3".into()), state_dir: Some("/Users/u/.agent-studio".into()) })
        );
    }

    #[test]
    fn parses_own_dist_foreground_and_remote_installs() {
        assert_eq!(parse_daemon_cmd("node /Users/u/repo/engine/dist/cli.js daemon", OWN), Some(DaemonCmd { id: None, state_dir: None }));
        assert_eq!(
            parse_daemon_cmd("node /home/u/.agent-studio-server/0.5.12+deadbeef/dist/daemon.js", OWN),
            Some(DaemonCmd { id: Some("0.5.12+deadbeef".into()), state_dir: None })
        );
        // Wider than the engine: any marked daemon in a dist folder (a repo / dev build elsewhere).
        assert_eq!(
            parse_daemon_cmd("node /Users/u/dev/engine/dist/daemon.js --engine-id=0.5.14+12345678 --state-dir=/s", OWN),
            Some(DaemonCmd { id: Some("0.5.14+12345678".into()), state_dir: Some("/s".into()) })
        );
        // The marker wins over the install dir.
        assert_eq!(
            parse_daemon_cmd("node /home/u/.agent-studio-server/x/dist/daemon.js --engine-id=y", OWN).unwrap().id.as_deref(),
            Some("y")
        );
    }

    #[test]
    fn ignores_other_programs() {
        for cmd in [
            "node /home/u/.local/share/ccremote/dist/daemon.js",
            "node /Users/u/other/dist/daemon.js",
            "node /Users/u/other/daemon.js --engine-id=1",
            "node /Users/u/repo/engine/dist/daemon.jsx",
            "node /Users/u/repo/engine/dist/cli.js connect-info",
            "node /Users/u/repo/engine/dist/cli.js daemonize",
            "vim /Applications/Agent Studio.app/Contents/Resources/engine/dist/daemon.js.bak",
        ] {
            assert_eq!(parse_daemon_cmd(cmd, OWN), None, "{cmd}");
        }
    }

    #[test]
    fn args_must_start_a_word() {
        let cmd = "node /x/Resources/engine/dist/daemon.js x--engine-id=no --engine-id= --engine-id=yes";
        assert_eq!(parse_daemon_cmd(cmd, OWN).unwrap().id.as_deref(), Some("yes"));
    }

    #[test]
    fn ps_lines_of_this_user_only() {
        let ps = "  101   501 /bin/zsh -l\n  202     0 /usr/sbin/root thing\n303 501 node /a b/dist/daemon.js --engine-id=1\nbad line\n";
        assert_eq!(
            parse_ps(ps, 501),
            vec![
                ProcLine { pid: 101, cmd: "/bin/zsh -l".into() },
                ProcLine { pid: 303, cmd: "node /a b/dist/daemon.js --engine-id=1".into() }
            ]
        );
    }

    #[test]
    fn daemons_on_filters_by_state_dir_with_the_default_fallback() {
        let procs = vec![
            ProcLine { pid: 1, cmd: format!("node {OWN}/daemon.js --engine-id=A --state-dir=/Users/u/.agent-studio/") },
            ProcLine { pid: 2, cmd: format!("node {OWN}/daemon.js --engine-id=B --state-dir=/tmp/sb/h/.agent-studio") },
            ProcLine { pid: 3, cmd: format!("node {OWN}/daemon.js") },
            ProcLine { pid: 4, cmd: "/bin/zsh".into() },
        ];
        assert_eq!(daemons_on(&procs, "/Users/u/.agent-studio", "/Users/u/.agent-studio", OWN), vec![d(1, Some("A")), d(3, None)]);
        assert_eq!(daemons_on(&procs, "/tmp/sb/h/.agent-studio", "/Users/u/.agent-studio", OWN), vec![d(2, Some("B"))]);
    }

    #[test]
    fn verdicts() {
        let me = "0.5.13+a2c19be3";
        assert_eq!(verdict(me, &[], false), Verdict::Connect, "nothing runs: ours starts");
        assert_eq!(verdict(me, &[d(5, Some(me))], false), Verdict::Connect, "same build: just connect");
        assert_eq!(
            verdict(me, &[d(5, Some("0.5.12+00000000"))], false),
            Verdict::Conflict(Conflict { selected: me.into(), running: vec![d(5, Some("0.5.12+00000000"))] })
        );
        assert!(matches!(verdict(me, &[d(5, None)], false), Verdict::Conflict(_)), "unknown build counts as another");
        assert_eq!(verdict(me, &[d(5, Some("other"))], true), Verdict::Connect, "explicit flag");
        assert_eq!(verdict(me, &[d(5, Some("other")), d(6, Some(me))], false), Verdict::Connect, "ours answers: nothing is retired");
    }

    #[test]
    fn texts_name_both_builds_and_the_flag() {
        let c = Conflict { selected: "0.5.13+a".into(), running: vec![d(42, Some("0.5.12+b")), d(43, None)] };
        let s = conflict_screen(&c);
        let all = s.paragraphs.join("\n");
        assert!(all.contains("(0.5.12+b, pid 42; an unknown build, pid 43)"));
        assert!(all.contains("0.5.13+a") && all.contains(ALLOW_RESTART_FLAG));
        assert!(conflict_banner(&c).starts_with("Connection lost — "));
        assert!(no_engine_screen(&["/Applications/Agent Studio.app".into()]).paragraphs[1].contains("/Applications/Agent Studio.app"));
    }
}
