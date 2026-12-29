//! P2-M8 engine contract: the transfer calls the Rust app makes (AGENT-008
//! export, AGENT-009 import; AGENT-010 Copy is the same two halves) through
//! `engine_client::transfer`, and a round trip: export an agent in the
//! sandbox, import it as a new agent, compare. A real sandboxed daemon with
//! the fake adapter, as in tests/engine/transfer.contract.test.mjs (which
//! covers the archive rules in depth). Needs engine/dist.

use engine_client::api::{AgentEdit, ImportOptions};
use engine_client::sandbox::Sandbox;
use engine_client::transfer::{download_export, stage, upload_archive};
use engine_client::Client;
use serde_json::json;
use std::path::Path;
use std::time::{Duration, Instant};
use studio_core::transfer::{busy_reason, folder_rows, import_blockers, import_options, row_flagged, TOO_OLD};

fn until<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn put(home: &str, rel: &str, body: &str) {
    let p = Path::new(home).join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, body).unwrap();
}

fn read(home: &str, rel: &str) -> Option<String> {
    std::fs::read_to_string(Path::new(home).join(rel)).ok()
}

const NAME: &str = "Trợ lý – ⌘ 🚀";
const ROLE_MD: &str = "# Trợ lý\n## Job\nDời đồ – ⌘ 🚀\n";

#[test]
fn export_import_round_trip() {
    let mut sb = Sandbox::new().expect("sandbox");
    let c = sb.connect("rust-transfer-contract").expect("connect");

    // An agent with a non-ASCII name, a non-ASCII allowed folder and a face.
    let folder = sb.make_dir("dự-án – ⌘").unwrap();
    let gone = sb.make_dir("sẽ-xoá").unwrap();
    let settings = AgentEdit {
        folders: vec![folder.to_string_lossy().into(), gone.to_string_lossy().into()],
        allow_gh: true,
        account_id: None,
    };
    let made = c.create_agent_with(NAME, "Dời đồ giữa các máy", &settings).unwrap();
    let src = made.agent;
    // createAgent runs `git init` in the background.
    until("the home's git repo", || Path::new(&src.home).join(".git/HEAD").exists().then_some(()));
    put(&src.home, "ROLE.md", ROLE_MD);
    put(&src.home, "MEMORY.md", "- nhớ: ⌘K mở bảng\n");
    put(&src.home, "state/ghi chú.txt", "trạng thái 🚀\n");
    put(&src.home, "repos/clone/README.md", "a clone\n");
    put(&src.home, "state/.env", "SECRET=1\n");
    std::fs::remove_dir_all(&gone).unwrap();
    let app = json!({ "character": { "name": NAME, "role": "Phát hành", "look": "panda" } });

    // Export (with history) into a non-ASCII path on "this machine".
    let out_dir = sb.make_dir("Tải xuống").unwrap();
    let dest = out_dir.join(studio_core::transfer::export_file_name(NAME));
    let mut seen = Vec::new();
    let res = download_export(&c, &src.id, true, Some("máy-nguồn"), Some(&app), &dest, |off, total| seen.push((off, total))).unwrap();
    let bytes = std::fs::read(&dest).unwrap();
    assert_eq!(bytes.len() as u64, res.size);
    assert_eq!(&bytes[..2], &[0x1f, 0x8b], "gzip");
    assert_eq!(seen.last(), Some(&(res.size, res.size)));
    assert!(!out_dir.join(format!("{}.part", dest.file_name().unwrap().to_string_lossy())).exists());
    assert_eq!(res.manifest.agent.name, NAME);
    assert!(res.manifest.includes_history, "skipped {:?}", res.skipped);
    assert_eq!(res.manifest.source.label.as_deref(), Some("máy-nguồn"));
    assert_eq!(res.manifest.app.as_ref(), Some(&app));
    assert!(res.skipped.iter().any(|s| s.starts_with("repos")), "{:?}", res.skipped);
    assert!(res.skipped.iter().any(|s| s.contains(".env")), "{:?}", res.skipped);
    // The engine's transfer file is closed after the download.
    assert!(!c.close_transfer(&res.token).unwrap());

    // Stage it on the same host: the preview the dialog starts from.
    let st = stage(&c, &dest).unwrap();
    let p = &st.preview;
    assert_eq!(p.suggested_name, format!("{NAME} (2)"));
    assert!(p.name_taken);
    assert_eq!(p.manifest.agent.role, "Dời đồ giữa các máy");
    assert!(p.files > 0);
    assert_eq!(st.taken_names, vec![NAME.to_string()]);
    let mut rows = folder_rows(&p.folders);
    assert_eq!(rows.len(), 2);
    assert!(!row_flagged(&rows[0]), "the folder exists here");
    assert!(row_flagged(&rows[1]), "the deleted folder is flagged");
    assert_eq!(import_blockers(NAME, &st.taken_names, &rows).len(), 2, "name taken + a missing folder");
    rows[1].removed = true;
    assert!(import_blockers(&p.suggested_name, &st.taken_names, &rows).is_empty());

    // Import as a new agent and compare.
    let opts = import_options(&p.suggested_name, None, p.manifest.agent.allow_gh, &rows);
    let got = c.import_agent(&st.token, &opts).unwrap();
    assert_ne!(got.id, src.id);
    assert_eq!(got.name, format!("{NAME} (2)"));
    assert_eq!(got.role, src.role);
    assert_eq!(got.allowed_folders, vec![folder.to_string_lossy().to_string()]);
    assert!(got.allow_gh);
    assert!(got.setup_done, "it has a ROLE.md");
    assert!(got.front_sid.is_none(), "no front chat until opened");
    for rel in ["ROLE.md", "MEMORY.md", "state/ghi chú.txt", "CLAUDE.md"] {
        assert_eq!(read(&got.home, rel), read(&src.home, rel), "{rel}");
    }
    assert!(read(&got.home, "repos/clone/README.md").is_none(), "clones stay behind");
    assert!(read(&got.home, "state/.env").is_none(), "credentials stay behind");
    let settings = read(&got.home, ".claude/settings.json").expect("fresh settings");
    assert!(settings.contains("deny"), "{settings}");
    let list = c.list_agents().unwrap();
    assert_eq!(list.len(), 2);
    let orig = list.iter().find(|a| a.id == src.id).unwrap();
    assert_eq!(orig.name, NAME, "the original is untouched");
    // Opening it starts its front chat.
    let chat = c.open_agent(&got.id).unwrap();
    assert_eq!(chat.agent_id.as_deref(), Some(got.id.as_str()));

    // The staged copy can be closed afterwards (the dialog's discard).
    let _ = c.close_transfer(&st.token);

    // Without history: an export still round-trips.
    let dest2 = out_dir.join("không-lịch-sử.agent-studio-agent");
    let res2 = download_export(&c, &src.id, false, None, None, &dest2, |_, _| {}).unwrap();
    assert!(!res2.manifest.includes_history);
    let st2 = stage(&c, &dest2).unwrap();
    assert_eq!(st2.preview.suggested_name, format!("{NAME} (3)"));
    let _ = c.close_transfer(&st2.token);
}

#[test]
fn errors_the_dialogs_show() {
    let mut sb = Sandbox::new().expect("sandbox");
    let c: Client = sb.connect("rust-transfer-errors").expect("connect");
    let dir = sb.make_dir("out").unwrap();

    // An unknown agent: nothing written.
    let dest = dir.join("x.agent-studio-agent");
    let e = download_export(&c, "nope-000000", true, None, None, &dest, |_, _| {}).unwrap_err();
    assert!(e.contains("nope-000000"), "{e}");
    assert!(!dest.exists());

    // Not an archive (AGENT-009 step 5): refused, nothing created.
    let junk = dir.join("ảnh.agent-studio-agent");
    std::fs::write(&junk, "not a tarball – ⌘").unwrap();
    let e = stage(&c, &junk).unwrap_err();
    assert!(e.contains("Not an Agent Studio agent file"), "{e}");
    assert!(c.list_agents().unwrap().is_empty());

    // A missing file.
    let e = upload_archive(&c, &dir.join("không-có.agent-studio-agent")).unwrap_err();
    assert!(e.starts_with("Couldn't read"), "{e}");

    // Closed / unknown tokens.
    assert!(c.read_transfer("bogus", 0, 10).is_err());
    assert!(!c.close_transfer("bogus").unwrap_or(false));
    let opts = ImportOptions { name: "X".into(), ..Default::default() };
    assert!(c.import_agent("bogus", &opts).is_err());

    // Busy: a turn running in its front chat (the app checks first, the engine refuses too).
    let made = c.create_agent("Bận – ⌘", "").unwrap();
    let front = made.session.id.clone();
    // The front chat's first (setup) turn first.
    until("front chat started and idle", || {
        c.snapshot(&front).ok().flatten().filter(|s| s.claude_status.as_deref() != Some("working") && s.acp_session_id.is_some())
    });
    c.prompt_text(&front, "slow").unwrap();
    let sessions = until("working", || {
        let l = c.list_sessions().unwrap();
        l.iter().any(|s| s.id == front && s.claude_status.as_deref() == Some("working")).then_some(l)
    });
    let why = busy_reason(&made.agent.id, &made.agent.name, None, &sessions).expect("busy");
    assert_eq!(why, "Bận – ⌘ is busy (its chat is running). Wait until it is idle, then try again.");
    let e = download_export(&c, &made.agent.id, true, None, None, &dest, |_, _| {}).unwrap_err();
    assert!(e.contains("is busy"), "{e}");
    assert!(!dest.exists());
    let _ = c.cancel(&front);

    // An engine without the commands answers "unknown command" → the "too old" text.
    let e = c.call(engine_client::api::SM, "noSuchTransferCommand", None).unwrap_err();
    assert_eq!(studio_core::transfer::transfer_error(&e.message), TOO_OLD);
}
