//! P2-M1 engine contract: the agent calls the roster uses (AGENT-006 open a
//! not-running agent's front chat, `listAgents` for the Team section, agent
//! and task sessions for ROSTER-006/007). A real sandboxed daemon with the fake
//! adapter, as in tests/engine/agents.contract.test.mjs. Needs engine/dist.

use engine_client::sandbox::Sandbox;
use engine_client::Client;
use std::time::{Duration, Instant};

fn until<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn setup() -> (Sandbox, Client) {
    let mut sb = Sandbox::new().expect("sandbox");
    let c = sb.connect("rust-agents-contract").expect("connect");
    (sb, c)
}

#[test]
fn agents_list_open_and_task_sessions() {
    let (sb, c) = setup();

    // createAgent: a home and a front chat named after the agent.
    let made = c.create_agent("Mia Tester", "Runs the – tiếng Việt – tests").unwrap();
    let agent = made.agent;
    assert!(agent.id.starts_with("mia-tester-"), "{}", agent.id);
    assert_eq!(agent.role, "Runs the – tiếng Việt – tests");
    assert_eq!(made.session.agent_id.as_deref(), Some(agent.id.as_str()));
    assert!(made.session.agent_task.is_none(), "the front chat is not a task");
    assert_eq!(agent.front_sid.as_deref(), Some(made.session.id.as_str()));
    assert!(!agent.setup_done, "no ROLE.md before the setup interview");

    // listAgents: what the Team section reads.
    let list = c.list_agents().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "Mia Tester");
    assert_eq!(list[0].front_sid.as_deref(), Some(made.session.id.as_str()));
    assert_eq!(list[0].open_tasks, Some(0));
    assert!(list[0].home.starts_with(sb.state_dir.to_str().unwrap()));

    // openAgent on a running agent: the same front chat.
    assert_eq!(c.open_agent(&agent.id).unwrap().id, made.session.id);
    let err = c.open_agent("nope-000000").unwrap_err();
    assert!(err.message.contains("Unknown agent nope-000000"), "{}", err.message);

    // A task session of the agent carries agentId + agentTask in the list
    // (the roster nests it under the agent, ROSTER-006).
    let home = agent.home.clone();
    let task = c.create_agent_session(&home, "Mia Tester · Port the roster", &agent.id, Some("t-1")).unwrap();
    let listed = until("task listed", || c.list_sessions().unwrap().into_iter().find(|m| m.id == task.id));
    assert_eq!(listed.agent_id.as_deref(), Some(agent.id.as_str()));
    assert_eq!(listed.agent_task.as_deref(), Some("t-1"));

    // The front chat closed → not running (ROSTER-007); openAgent starts a new one.
    assert!(c.kill(&made.session.id).unwrap());
    until("front chat gone", || c.list_agents().unwrap()[0].front_sid.is_none().then_some(()));
    let again = c.open_agent(&agent.id).unwrap();
    assert_ne!(again.id, made.session.id);
    assert_eq!(again.agent_id.as_deref(), Some(agent.id.as_str()));
    until("new front chat listed", || (c.list_agents().unwrap()[0].front_sid.as_deref() == Some(again.id.as_str())).then_some(()));
}

fn mode_of(c: &Client, sid: &str) -> Option<String> {
    let snap = c.snapshot(sid).ok().flatten()?;
    snap.mode_state?.get("currentModeId")?.as_str().map(str::to_string)
}

/// P2-M2: the dialogs' calls — createAgent with settings (AGENT-001…003,
/// ACCT-001), updateAgent + restart list (AGENT-004), deleteAgent (AGENT-005),
/// listAccounts / createAccount (ACCT-001), and PERM-006 (agent sessions run
/// in auto mode, others keep the adapter's choice).
#[test]
fn agent_dialog_calls() {
    let (sb, c) = setup();
    let folder = sb.root.join("proj-allowed – tiếng Việt");
    std::fs::create_dir_all(&folder).unwrap();
    let folder = folder.to_string_lossy().into_owned();

    // ACCT-001: no accounts yet; then one (not signed in).
    assert!(c.list_accounts().unwrap().is_empty());
    let acct = c.create_account("Work").unwrap();
    assert!(acct.id.starts_with("work-"), "{}", acct.id);
    assert!(!acct.logged_in);
    let accounts = c.list_accounts().unwrap();
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].name, "Work");

    // AGENT-001 with folders, gh and an account.
    let settings = engine_client::api::AgentEdit { folders: vec![folder.clone()], allow_gh: true, account_id: Some(acct.id.clone()) };
    let made = c.create_agent_with("Ticket Assistant", "", &settings).unwrap();
    assert_eq!(made.agent.allowed_folders, vec![folder.clone()]);
    assert!(made.agent.allow_gh);
    assert_eq!(made.agent.account_id.as_deref(), Some(acct.id.as_str()));
    assert_eq!(made.agent.role, "");
    // Errors show inline in the dialog: a name is required; a broad folder is refused.
    assert!(c.create_agent_with("  ", "", &Default::default()).unwrap_err().message.contains("An agent needs a name."));
    let broad = engine_client::api::AgentEdit { folders: vec!["/".into()], ..Default::default() };
    assert!(c.create_agent_with("X", "", &broad).unwrap_err().message.contains("too broad"));

    // PERM-006: the agent's front chat is switched to auto; a plain session isn't.
    let plain = c.create_session(sb.root.to_str().unwrap(), Some("plain")).unwrap();
    until("agent session in auto mode", || (mode_of(&c, &made.session.id).as_deref() == Some("auto")).then_some(()));
    until("plain session started", || mode_of(&c, &plain.id));
    assert_eq!(mode_of(&c, &plain.id).as_deref(), Some("default"));

    // AGENT-004: save settings; the reply lists the live idle sessions to restart.
    until("front chat idle", || {
        c.snapshot(&made.session.id).ok().flatten().filter(|s| s.claude_status.as_deref() != Some("working") && s.acp_session_id.is_some())
    });
    let edit = engine_client::api::AgentEdit { folders: vec![], allow_gh: false, account_id: None };
    let up = c.update_agent(&made.agent.id, &edit).unwrap();
    assert!(up.agent.allowed_folders.is_empty() && !up.agent.allow_gh && up.agent.account_id.is_none());
    assert!(up.restart.contains(&made.session.id), "restart {:?}", up.restart);
    let again = c.list_agents().unwrap().into_iter().find(|a| a.id == made.agent.id).unwrap();
    assert!(again.allowed_folders.is_empty() && !again.allow_gh, "saved");
    // AGENT-003 round trip.
    let gh = engine_client::api::AgentEdit { allow_gh: true, ..edit.clone() };
    assert!(c.update_agent(&made.agent.id, &gh).unwrap().agent.allow_gh);
    assert!(c.list_agents().unwrap().iter().any(|a| a.id == made.agent.id && a.allow_gh));
    // Errors: not a folder, unknown account, unknown agent.
    let missing = engine_client::api::AgentEdit { folders: vec![format!("{folder}/nope")], ..edit.clone() };
    assert!(c.update_agent(&made.agent.id, &missing).unwrap_err().message.contains("is not a folder on this host."));
    let ghost = engine_client::api::AgentEdit { account_id: Some("ghost-0000".into()), ..edit.clone() };
    assert!(c.update_agent(&made.agent.id, &ghost).unwrap_err().message.contains("That Claude account no longer exists."));
    assert!(c.update_agent("nope-000000", &edit).unwrap_err().message.contains("Unknown agent nope-000000"));

    // AGENT-005: delete → its sessions go, its home moves to agents/.trash.
    let home = std::path::PathBuf::from(&made.agent.home);
    assert!(c.delete_agent(&made.agent.id).unwrap());
    until("agent sessions gone", || {
        (!c.list_sessions().unwrap().iter().any(|m| m.agent_id.as_deref() == Some(made.agent.id.as_str()))).then_some(())
    });
    assert!(c.list_agents().unwrap().iter().all(|a| a.id != made.agent.id));
    assert!(!home.exists(), "home moved");
    let trash = home.parent().unwrap().join(".trash");
    assert!(std::fs::read_dir(&trash).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with(&made.agent.id)));
    assert_eq!(studio_core::agents::trash_of(&made.agent.home), trash.to_string_lossy());
    // Unknown → false (the dialog then offers "Remove from team").
    assert!(!c.delete_agent(&made.agent.id).unwrap());
}
