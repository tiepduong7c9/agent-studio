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
