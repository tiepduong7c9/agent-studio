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

mod input;
mod markdown;
mod workspace;

use anyhow::Result;
use engine_client::engine;
use engine_client::sandbox::{repo_root, Sandbox};
use engine_client::Client;
use gpui::{prelude::*, px, size, App, Bounds, KeyBinding, QuitMode, TitlebarOptions, WindowBounds, WindowOptions};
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
}

fn connect(args: &[String]) -> Result<Startup> {
    let sandboxed = args.iter().any(|a| a == "--sandbox");
    let demo = args.iter().any(|a| a == "--demo");
    let select_first = demo || args.iter().any(|a| a == "--select-first");
    if sandboxed {
        let mut sb = Sandbox::new()?;
        let client = sb.connect("agent-studio-gpui")?;
        let engine_id = sb.info.as_ref().map(|i| i.version.clone()).unwrap_or_default();
        eprintln!("sandbox engine {engine_id} at {}", sb.root.display());
        return Ok(Startup { client, engine_id, sandbox: Some(sb), demo, select_first });
    }
    let engine_dir = std::env::var_os("AGENT_STUDIO_ENGINE_DIR").map(PathBuf::from).unwrap_or_else(|| repo_root().join("engine"));
    let node = engine::find_node()?;
    let info = engine::connect_info(&node, &engine_dir)?;
    let client = Client::connect(&info.socket, "agent-studio-gpui")?;
    Ok(Startup { client, engine_id: info.version, sandbox: None, demo: false, select_first })
}

fn main() {
    let t0 = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let startup = match connect(&args) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("agent-studio-gpui: {e:#}");
            std::process::exit(1);
        }
    };
    eprintln!("connected in {:?}", t0.elapsed());

    application().with_quit_mode(QuitMode::LastWindowClosed).run(move |cx: &mut App| {
        input::bind_keys(cx);
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        let bounds = Bounds::new(gpui::point(px(80.), px(80.)), size(px(1100.), px(720.)));
        let mut startup = Some(startup);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions { title: Some("Agent Studio (GPUI spike)".into()), ..Default::default() }),
                focus: true,
                ..Default::default()
            },
            move |window, cx| {
                let s = startup.take().expect("one window");
                cx.new(|cx| workspace::Workspace::new(s, window, cx))
            },
        )
        .expect("open window");
        cx.activate(true);
    });
}
