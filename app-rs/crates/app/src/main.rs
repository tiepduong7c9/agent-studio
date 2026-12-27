//! Agent Studio — GPUI spike. Connects to the local engine daemon, lists
//! sessions, attaches to one and streams its chat.
//!
//! Usage:
//!   agent-studio-gpui                 real local engine (see README: may retire a
//!                                     daemon of another engine build!)
//!   agent-studio-gpui --sandbox       throwaway daemon + fake Claude adapter under /tmp
//!   agent-studio-gpui --sandbox --demo   …seeded with a few sessions
//!
//! Env: AGENT_STUDIO_ENGINE_DIR (default: <repo>/engine), AGENT_STUDIO_NODE.

mod bench;
mod chrome;
mod composer;
mod images;
mod palette;
#[cfg(feature = "screenshot")]
mod probe;
mod thread_view;
mod workspace;

use anyhow::Result;
use engine_client::engine;
use engine_client::sandbox::{repo_root, Sandbox};
use engine_client::Client;
use gpui::{prelude::*, px, size, App, Bounds, KeyBinding, QuitMode, TaskExt, TitlebarOptions, WindowBounds, WindowOptions};
use gpui_platform::application;
use std::path::PathBuf;
use std::time::Instant;

gpui::actions!(app, [Quit]);

pub struct Startup {
    pub client: Client,
    pub engine_id: String,
    pub sandbox: Option<Sandbox>,
    pub demo: bool,
    pub select_first: bool,
    /// How to connect again after the transport drops (CHAT-003/005).
    pub connector: engine_client::hub::Connector,
}

fn connect(args: &[String]) -> Result<Startup> {
    let sandboxed = args.iter().any(|a| a == "--sandbox");
    let demo = args.iter().any(|a| a == "--demo");
    let select_first = args.iter().any(|a| a == "--select-first");
    if sandboxed {
        let mut sb = Sandbox::new()?;
        let client = sb.connect("agent-studio-gpui")?;
        let engine_id = sb.info.as_ref().map(|i| i.version.clone()).unwrap_or_default();
        eprintln!("sandbox engine {engine_id} at {}", sb.root.display());
        let connector = sb.connector("agent-studio-gpui");
        return Ok(Startup { client, engine_id, sandbox: Some(sb), demo, select_first, connector });
    }
    let engine_dir = std::env::var_os("AGENT_STUDIO_ENGINE_DIR").map(PathBuf::from).unwrap_or_else(|| repo_root().join("engine"));
    let node = engine::find_node()?;
    let info = engine::connect_info(&node, &engine_dir)?;
    let client = Client::connect(&info.socket, "agent-studio-gpui")?;
    let connector = engine_client::hub::local_connector(node, engine_dir, "agent-studio-gpui");
    Ok(Startup { client, engine_id: info.version, sandbox: None, demo: false, select_first, connector })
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

/// gpui-component's theme in the app's palette (only the composer uses it so far).
fn apply_theme(cx: &mut App) {
    use gpui::rgb;
    use gpui_component::{Theme, ThemeMode};
    use ui::theme::*;
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |t| {
        t.font_size = px(13.5);
        t.colors.background = rgb(SURFACE).into();
        t.colors.input = rgb(SURFACE).into();
        t.colors.foreground = rgb(TEXT).into();
        t.colors.muted_foreground = rgb(DIM).into();
        t.colors.caret = rgb(TEXT).into();
        t.colors.selection = gpui::rgba(SELECTION).into();
        t.colors.border = rgb(BORDER).into();
        t.colors.ring = rgb(ACCENT).into();
        t.colors.popover = rgb(PANEL).into();
        t.colors.popover_foreground = rgb(TEXT).into();
    });
}

fn main() {
    let t0 = Instant::now();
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
            std::process::exit(1);
        }
    };
    eprintln!("connected in {:?}", t0.elapsed());

    application().with_assets(ui::assets::Assets).with_quit_mode(QuitMode::LastWindowClosed).run(move |cx: &mut App| {
        gpui_component::init(cx);
        // Decompress the syntax definitions off the UI thread before the first code block.
        cx.background_executor().spawn(async { studio_core::highlight::warm_up() }).detach();
        apply_theme(cx);
        thread_view::bind_keys(cx);
        ui::menu::bind_keys(cx);
        crate::chrome::bind_keys(cx);
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        let bounds = Bounds::new(gpui::point(px(80.), px(80.)), size(px(1100.), px(820.)));
        let mut startup = Some(startup);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions { title: Some("Agent Studio (GPUI, M5)".into()), ..Default::default() }),
                focus: true,
                ..Default::default()
            },
            move |window, cx| {
                let s = startup.take().expect("one window");
                let ws = cx.new(|cx| workspace::Workspace::new(s, window, cx));
                // gpui-component's Root hosts its overlays (input context menu, popovers).
                cx.new(|cx| gpui_component::Root::new(ws, window, cx))
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
        #[cfg(feature = "screenshot")]
        screenshot_after_delay(cx);
        #[cfg(feature = "screenshot")]
        if matches!(std::env::var("AGENT_STUDIO_PROBE").as_deref(), Ok("composer" | "cards" | "media" | "m5")) {
            probe::run(cx);
        }
    });
}
