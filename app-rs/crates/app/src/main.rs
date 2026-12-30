//! Agent Studio — the Rust + GPUI app. Connects to the local engine daemon,
//! lists sessions, attaches to one and streams its chat.
//!
//! Usage:
//!   agent-studio-gpui                 the engine of the installed Agent Studio
//!                                     (Electron) app, shared with it (README)
//!   agent-studio-gpui --sandbox       throwaway daemon + fake Claude adapter under /tmp
//!   agent-studio-gpui --sandbox --demo   …seeded with a few sessions
//!   --allow-engine-restart            connect even if that retires a daemon of
//!                                     another engine build (refused by default)
//!
//! Env: AGENT_STUDIO_ENGINE_DIR + AGENT_STUDIO_NODE (another engine folder and
//! its Node), AGENT_STUDIO_ELECTRON_APP (an Agent Studio.app elsewhere).

mod agents;
mod bench;
mod board;
mod chrome;
mod composer;
mod hosts;
mod hosts_ws;
mod images;
mod import;
mod links;
mod load_trace;
mod login;
mod notifications;
mod palette;
#[cfg(feature = "screenshot")]
mod probe;
mod quiet;
mod remote_hosts;
mod roster;
mod signed_out;
mod startup_error;
mod switcher;
mod tasks;
mod team;
mod theme_ctl;
mod thread_view;
mod titlebar;
mod transfer;
mod usage;
mod workspace;

use anyhow::Result;
use engine_client::engine;
use engine_client::guard::{choose_engine, LocalEngine, Overrides, Platform};
use engine_client::sandbox::Sandbox;
use engine_client::Client;
use gpui::{prelude::*, px, size, App, Bounds, KeyBinding, QuitMode, TaskExt, TitlebarOptions, WindowBounds, WindowOptions};
use gpui_platform::application;
use std::time::Instant;
use studio_core::engine_guard::ALLOW_RESTART_FLAG;

const CTX: &str = "agent-studio-gpui";

gpui::actions!(app, [Quit, ToggleBoard, TogglePalette, ToggleSwitcher, BoardEscape]);

pub struct Startup {
    pub client: Client,
    pub engine_id: String,
    pub sandbox: Option<Sandbox>,
    pub demo: bool,
    pub select_first: bool,
    /// How to connect again after the transport drops (CHAT-003/005).
    pub connector: engine_client::hub::Connector,
    /// The engine folder in use (its bundled Claude binary signs in this
    /// machine's own login, D19).
    pub engine_dir: Option<std::path::PathBuf>,
    /// P3-M2: the engine build that goes onto SSH hosts (the same as the local one).
    pub remote: remote_hosts::RemoteSource,
    /// `--allow-engine-restart` (the remote guard too).
    pub allow_restart: bool,
}

fn connect(args: &[String]) -> Result<Startup> {
    let sandboxed = args.iter().any(|a| a == "--sandbox");
    let demo = args.iter().any(|a| a == "--demo");
    let select_first = args.iter().any(|a| a == "--select-first");
    let allow_restart = args.iter().any(|a| a == ALLOW_RESTART_FLAG);
    if sandboxed {
        let mut sb = Sandbox::new()?;
        // Screenshots/tests of the refusal screen: another engine build's daemon
        // already runs on the sandbox state dir.
        #[cfg(feature = "screenshot")]
        if std::env::var_os("AGENT_STUDIO_SANDBOX_OTHER_BUILD").is_some() {
            let other = sb.other_build("f00df00d", true)?;
            drop(other.connect(CTX)?);
        }
        let eng = sb.local_engine(allow_restart);
        // AGENT_STUDIO_DEMO=resume: a long session that is suspended when the app
        // opens it (seeded, then the daemon is stopped, which persists it so).
        if workspace::resume_demo() {
            let t = Instant::now();
            let (seed, _) = eng.connect(CTX)?;
            workspace::seed_resume_demo(&seed, &sb.root.join("proj"), workspace::resume_demo_rounds())?;
            drop(seed);
            sb.stop_daemon();
            eprintln!("resume demo seeded in {:?}", t.elapsed());
        }
        // On error the sandbox is dropped: its daemons stop and its folder goes.
        let (client, info) = eng.connect(CTX)?;
        eprintln!("sandbox engine {} at {}", info.version, sb.root.display());
        let engine_id = info.version.clone();
        sb.info = Some(info);
        let connector = eng.connector(CTX);
        let engine_dir = Some(sb.engine_dir.clone());
        let remote = remote_hosts::RemoteSource::Sandbox(sb.remote_kit());
        return Ok(Startup { client, engine_id, sandbox: Some(sb), demo, select_first, connector, engine_dir, remote, allow_restart });
    }
    // The installed Electron app's engine by default (PLAN §2.8); never the repo's.
    let choice = choose_engine(&Overrides::from_env(), Platform::current(), |p| p.is_file(), engine::node_on_path)?;
    eprintln!("engine {} run by {} ({:?})", choice.engine_dir.display(), choice.node.display(), choice.source);
    let eng = LocalEngine::for_user(&choice, allow_restart)?;
    let (client, info) = eng.connect(CTX)?;
    let connector = eng.connector(CTX);
    Ok(Startup {
        client,
        engine_id: info.version,
        sandbox: None,
        demo: false,
        select_first,
        connector,
        // The installed app's own engine package (`npm run engine` → dist-pack), the
        // same build the Electron app installs on hosts (PLAN §2.8, P3-M2).
        remote: remote_hosts::RemoteSource::Installed { tarball: choice.engine_dir.join("dist-pack").join("engine.tgz") },
        allow_restart,
        engine_dir: Some(choice.engine_dir),
    })
}

/// AGENT_STUDIO_SCREENSHOT=<png> [AGENT_STUDIO_SCREENSHOT_DELAY_MS]: save the
/// window's rendered frame, then quit.
#[cfg(feature = "screenshot")]
fn screenshot_after_delay(cx: &mut App) {
    let Some(path) = std::env::var_os("AGENT_STUDIO_SCREENSHOT") else { return };
    let delay = std::env::var("AGENT_STUDIO_SCREENSHOT_DELAY_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(4000u64);
    cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(delay)).await;
        // AGENT_STUDIO_SCREENSHOT_SELECT=1: select text across two messages first.
        // AGENT_STUDIO_SCREENSHOT_COMPOSER=1: instead Mention a line of the reply,
        // type two more lines and "@", paste an image (M2), wait for the skills.
        // AGENT_STUDIO_SCREENSHOT_EXPAND=1: expand every tool card first (M3).
        let expand = std::env::var_os("AGENT_STUDIO_SCREENSHOT_EXPAND").is_some();
        let select = std::env::var_os("AGENT_STUDIO_SCREENSHOT_SELECT").is_some();
        let composer = std::env::var_os("AGENT_STUDIO_SCREENSHOT_COMPOSER").is_some();
        let redraw = |w: gpui::AnyWindowHandle, cx: &mut App| {
            let _ = w.update(cx, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx)
            });
        };
        let found = cx.update(|cx| {
            let w = cx.windows().first().copied()?;
            let ws = w
                .downcast::<gpui_component::Root>()
                .and_then(|root| root.update(cx, |r, _, _| r.view().clone()).ok())
                .and_then(|v| v.downcast::<workspace::Workspace>().ok())?;
            Some((w, ws))
        });
        if let Some((w, ws)) = found {
            // M4: AGENT_STUDIO_SCREENSHOT_SCROLL=<px> scrolls the thread up from the
            // end; AGENT_STUDIO_SCREENSHOT_LIGHTBOX=<n> opens the gallery at image n.
            let scroll = std::env::var("AGENT_STUDIO_SCREENSHOT_SCROLL").ok().and_then(|v| v.parse::<f32>().ok());
            let lightbox = std::env::var("AGENT_STUDIO_SCREENSHOT_LIGHTBOX").ok().and_then(|v| v.parse::<usize>().ok());
            if scroll.is_some() || lightbox.is_some() {
                for _ in 0..6 {
                    cx.update(|cx| {
                        let _ = w.update(cx, |_, window, cx| ws.update(cx, |ws, cx| ws.demo_media(scroll, lightbox, window, cx)));
                        redraw(w, cx)
                    });
                    cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                }
            }
            // P2-M1: AGENT_STUDIO_SCREENSHOT_P2=team|hidden (window focused, the
            // finished sessions looked at, Mia's front chat open; "hidden" also
            // hides the roster); AGENT_STUDIO_SCREENSHOT_WIDTH=<px> resizes first.
            if let Ok(mode) = std::env::var("AGENT_STUDIO_SCREENSHOT_P2") {
                let width = std::env::var("AGENT_STUDIO_SCREENSHOT_WIDTH").ok().and_then(|v| v.parse::<f32>().ok());
                for _ in 0..6 {
                    cx.update(|cx| {
                        let _ = w.update(cx, |_, window, cx| {
                            if let Some(wd) = width {
                                window.resize(gpui::size(px(wd), px(820.)));
                            }
                            ws.update(cx, |ws, cx| ws.demo_p2(&mode, window, cx))
                        });
                        redraw(w, cx)
                    });
                    cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                }
            }
            // P2-M2: AGENT_STUDIO_SCREENSHOT_P2M2=new-agent|settings|delete|characters|char-menu|gear|about.
            if let Ok(mode) = std::env::var("AGENT_STUDIO_SCREENSHOT_P2M2") {
                for _ in 0..8 {
                    cx.update(|cx| {
                        let _ = w.update(cx, |_, window, cx| ws.update(cx, |ws, cx| ws.demo_p2m2(&mode, window, cx)));
                        redraw(w, cx)
                    });
                    cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                }
            }
            // M5: AGENT_STUDIO_SCREENSHOT_M5=banner|pickers|link-menu|session-menu|palette|bookmarks.
            if let Ok(m5) = std::env::var("AGENT_STUDIO_SCREENSHOT_M5") {
                let tv = cx.update(|cx| ws.read(cx).probe_thread_view());
                let composer = cx.update(|cx| ws.read(cx).probe_composer());
                cx.update(|cx| {
                    let _ = w.update(cx, |_, window, cx| match m5.as_str() {
                        "banner" => {
                            ws.update(cx, |ws, _| ws.probe_kill_daemon());
                        }
                        "pickers" => composer.update(cx, |c, cx| {
                            c.probe_open_picker("model", window, cx);
                            c.probe_open_flyout(cx);
                        }),
                        "link-menu" => {
                            tv.update(cx, |tv, cx| tv.probe_right_click_link(window, cx));
                        }
                        "session-menu" => ws.update(cx, |ws, cx| {
                            if let Some(sid) = ws.selected.clone() {
                                ws.open_session_menu(sid, gpui::point(px(560.), px(40.)), window, cx);
                            }
                        }),
                        "palette" => ws.update(cx, |ws, cx| ws.open_palette(window, cx)),
                        "bookmarks" => tv.update(cx, |tv, cx| {
                            // With AGENT_STUDIO_SCREENSHOT_SCROLL=<px> the thread is already scrolled up.
                            tv.probe_scroll_up(0., cx);
                            if let Some(spot) = tv.reading_spot() {
                                tv.add_bookmark(spot, cx);
                            }
                        }),
                        _ => {}
                    });
                    redraw(w, cx);
                });
                let settle = if m5 == "banner" { 2 } else { 5 };
                for i in 0..settle {
                    cx.background_executor().timer(std::time::Duration::from_millis(if m5 == "banner" { 120 } else { 250 })).await;
                    cx.update(|cx| {
                        if m5 == "bookmarks" && i == 2 {
                            tv.update(cx, |tv, cx| {
                                tv.probe_scroll_up(0., cx);
                                tv.probe_open_marks(cx);
                            });
                        }
                        redraw(w, cx)
                    });
                }
            }
            if expand {
                cx.update(|cx| {
                    ws.update(cx, |ws, cx| ws.demo_expand(cx));
                    redraw(w, cx);
                });
                // Rows are re-measured over a few frames; let the list settle at the end.
                for _ in 0..4 {
                    cx.background_executor().timer(std::time::Duration::from_millis(200)).await;
                    cx.update(|cx| {
                        ws.update(cx, |ws, cx| ws.demo_expand(cx));
                        redraw(w, cx)
                    });
                }
            }
            if composer {
                cx.update(|cx| {
                    let _ = w.update(cx, |_, window, cx| ws.update(cx, |ws, cx| ws.demo_composer(window, cx)));
                    redraw(w, cx);
                });
                // Let the skills arrive from the engine and the pasted image decode
                // (asset loads finish on later frames, so draw a few).
                for _ in 0..6 {
                    cx.background_executor().timer(std::time::Duration::from_millis(300)).await;
                    cx.update(|cx| redraw(w, cx));
                }
            } else if select {
                cx.update(|cx| {
                    // Select, draw once (text positions for the popover), then the final frame below.
                    let _ = w.update(cx, |_, window, cx| ws.update(cx, |ws, cx| ws.demo_select(window, cx)));
                    redraw(w, cx);
                });
            }
        }
        cx.update(|cx| {
            if let Some(w) = cx.windows().first().copied() {
                // macOS doesn't drive frames for a hidden/occluded window: draw explicitly.
                let r = w.update(cx, |_, window, cx| {
                    window.refresh();
                    window.draw(cx).clear(cx);
                    window.render_to_image()
                });
                match r {
                    Ok(Ok(img)) => match img.save(&path) {
                        Ok(()) => eprintln!("screenshot saved to {}", std::path::Path::new(&path).display()),
                        Err(e) => eprintln!("screenshot save failed: {e}"),
                    },
                    Ok(Err(e)) => eprintln!("render_to_image failed: {e:#}"),
                    Err(e) => eprintln!("window gone: {e:#}"),
                }
            }
            cx.quit();
        });
    })
    .detach();
}

/// NAV-014: Ctrl/Cmd+Shift+P palette, Ctrl/Cmd+E switcher, Ctrl/Cmd+Space
/// board — ahead of a focused text field (bound in its "Input" context too,
/// after gpui-component's own bindings, so ours win there), not with Alt.
fn bind_nav_keys(cx: &mut App) {
    let sets: &[[&'static str; 3]] = if cfg!(target_os = "macos") {
        &[["cmd-shift-p", "cmd-e", "cmd-space"], ["ctrl-shift-p", "ctrl-e", "ctrl-space"]]
    } else {
        &[["ctrl-shift-p", "ctrl-e", "ctrl-space"]]
    };
    let mut keys = Vec::new();
    for [p, e, space] in sets {
        for ctx in [None, Some("Input")] {
            keys.push(KeyBinding::new(p, TogglePalette, ctx));
            keys.push(KeyBinding::new(e, ToggleSwitcher, ctx));
            keys.push(KeyBinding::new(space, ToggleBoard, ctx));
        }
    }
    keys.push(KeyBinding::new("escape", BoardEscape, Some("Board")));
    cx.bind_keys(keys);
}

/// gpui and its platform crates report through `log`: warnings and errors,
/// plus the system notifications' info lines (authorisation denied, not in an
/// app bundle), go to stderr (app.log when bundled).
struct StderrLog;

impl log::Log for StderrLog {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Warn || (m.level() <= log::Level::Info && m.target().contains("system_notifications"))
    }

    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            eprintln!("[{}] {}: {}", r.level(), r.target(), r.args());
        }
    }

    fn flush(&self) {}
}

static LOGGER: StderrLog = StderrLog;

/// Launched from Finder, stderr goes nowhere. Inside an `.app` bundle without a
/// terminal, append it to `~/Library/Logs/Agent Studio GPUI/app.log` (one
/// previous generation kept as `app.log.1` past 5 MB), for problem reports.
#[cfg(unix)]
fn log_to_file_when_bundled() {
    use std::io::IsTerminal;
    use std::os::fd::AsRawFd;
    if std::io::stderr().is_terminal() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    if !exe.to_string_lossy().contains(".app/Contents/MacOS/") {
        return;
    }
    let Some(home) = std::env::var_os("HOME") else { return };
    let dir = std::path::PathBuf::from(home).join("Library/Logs/Agent Studio GPUI");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let log = dir.join("app.log");
    if std::fs::metadata(&log).is_ok_and(|m| m.len() > 5 * 1024 * 1024) {
        let _ = std::fs::rename(&log, dir.join("app.log.1"));
    }
    let Ok(file) = std::fs::OpenOptions::new().create(true).append(true).open(&log) else { return };
    extern "C" {
        fn dup2(src: i32, dst: i32) -> i32;
    }
    // SAFETY: dup2 on two valid descriptors; fd 2 then refers to the log file
    // and `file`'s own descriptor can close normally.
    unsafe {
        dup2(file.as_raw_fd(), 2);
    }
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    eprintln!("--- agent-studio-gpui {} started (unix time {secs}) ---", env!("CARGO_PKG_VERSION"));
}

/// The app couldn't (or mustn't) connect: one window that says why, until quit.
fn show_startup_error(screen: studio_core::engine_guard::Screen) {
    application().with_assets(ui::assets::Assets).with_quit_mode(QuitMode::LastWindowClosed).run(move |cx: &mut App| {
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        // THEME-002: the stored theme of the real profile (no sandbox here).
        let choice = theme_ctl::read_choice(workspace::app_data_dir().as_deref());
        ui::theme::set_theme(studio_core::theme::builtin().theme_for_choice(choice.as_deref(), theme_ctl::is_dark(cx.window_appearance())));
        let bounds = Bounds::centered(None, size(px(760.), px(520.)), cx);
        let mut screen = Some(screen);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions { title: Some("Agent Studio GPUI".into()), ..Default::default() }),
                focus: true,
                ..Default::default()
            },
            move |_, cx| cx.new(|_| startup_error::StartupError::new(screen.take().expect("one window"))),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
        #[cfg(feature = "screenshot")]
        screenshot_after_delay(cx);
    });
}

fn main() {
    // P3-M1: started by ssh as its askpass helper (SSH_ASKPASS = this binary,
    // the app's socket in the environment): ask the running app, print the
    // answer, exit — before any window, log file or engine.
    if host::askpass::is_askpass_invocation() {
        std::process::exit(host::askpass::client_main());
    }
    let t0 = Instant::now();
    #[cfg(unix)]
    log_to_file_when_bundled();
    if log::set_logger(&LOGGER).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
    // Finder adds `-psn_…` on old macOS versions; ignore anything unknown anyway.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--bench") {
        application().with_quit_mode(QuitMode::LastWindowClosed).run(|cx: &mut App| {
            thread_view::bind_keys(cx);
            let bounds = Bounds::new(gpui::point(px(80.), px(80.)), size(px(900.), px(800.)));
            cx.open_window(
                WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), focus: true, ..Default::default() },
                |window, cx| cx.new(|cx| bench::Bench::new(window, cx)),
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
        return;
    }
    let startup = match connect(&args) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("agent-studio-gpui: {e:#}");
            // A probe has nobody to read the error window: fail at once.
            if quiet::probe_window() {
                eprintln!("[probe] FAIL startup: {e:#}");
                eprintln!("[probe] 0 passed, 1 failed");
                std::process::exit(1);
            }
            show_startup_error(startup_error::screen_for(&e));
            std::process::exit(1);
        }
    };
    eprintln!("connected in {:?}", t0.elapsed());
    application().with_assets(ui::assets::Assets).with_quit_mode(QuitMode::LastWindowClosed).run(move |cx: &mut App| {
        gpui_component::init(cx);
        // Decompress the syntax definitions off the UI thread before the first code block.
        cx.background_executor().spawn(async { studio_core::highlight::warm_up() }).detach();
        // The workspace applies the stored theme before its first frame.
        theme_ctl::apply_component_theme(cx);
        thread_view::bind_keys(cx);
        ui::menu::bind_keys(cx);
        crate::chrome::bind_keys(cx);
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        bind_nav_keys(cx);
        cx.on_action(|_: &Quit, cx| cx.quit());
        // WIN-001: 1400×900 (within the screen), at least 800×500, not remembered.
        let bounds = Bounds::centered(None, size(px(1400.), px(900.)), cx);
        let mut startup = Some(startup);
        // A window probe opens without activating the app and stays behind
        // the person's work (quiet.rs); the app itself comes up focused.
        let probe = quiet::probe_window();
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                // WIN-001…003: the app draws the title bar; macOS keeps its traffic lights.
                titlebar: Some(TitlebarOptions {
                    title: Some("Agent Studio GPUI".into()),
                    appears_transparent: cfg!(target_os = "macos"),
                    traffic_light_position: titlebar::traffic_lights(),
                }),
                window_min_size: Some(size(px(800.), px(500.))),
                focus: !probe,
                ..Default::default()
            },
            move |window, cx| {
                let s = startup.take().expect("one window");
                if probe {
                    // The native window exists (ordered in, not key) by now.
                    let moved = host::quiet::send_windows_back();
                    eprintln!(
                        "[probe] INFO window opened in the background ({moved} sent behind, app active: {})",
                        host::quiet::app_is_active()
                    );
                }
                let ws = cx.new(|cx| workspace::Workspace::new(s, window, cx));
                // gpui-component's Root hosts its overlays (input context menu, popovers).
                cx.new(|cx| gpui_component::Root::new(ws, window, cx))
            },
        )
        .detach_and_log_err(cx);
        if !probe {
            cx.activate(true);
        }
        #[cfg(feature = "screenshot")]
        screenshot_after_delay(cx);
        #[cfg(feature = "screenshot")]
        if matches!(
            std::env::var("AGENT_STUDIO_PROBE").as_deref(),
            Ok("composer"
                | "cards"
                | "media"
                | "m5"
                | "stress"
                | "load"
                | "roster"
                | "agents"
                | "tasks"
                | "board"
                | "accounts"
                | "theme"
                | "links"
                | "transfer"
                | "hosts"
                | "remote")
        ) {
            probe::run(cx);
        }
    });
}
