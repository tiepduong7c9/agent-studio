//! P2-M5 engine contract: the account and usage calls (ACCT-002 createAccount,
//! ACCT-003 accountLoginCommand, ACCT-004…006 getUsage), as in
//! tests/engine/agents.contract.test.mjs "engine: accounts". A real sandboxed
//! daemon with the fake adapter and the fake `claude` CLI. Needs engine/dist.
//! The sign-in itself (the login run in a PTY) is host/tests/sign_in.rs.

use engine_client::sandbox::Sandbox;

#[test]
fn accounts_login_command_and_usage() {
    let mut sb = Sandbox::new().expect("sandbox");
    let c = sb.connect("rust-accounts-contract").expect("connect");

    // ACCT-002: a name is needed; the id is a slug + 4 characters.
    let err = c.create_account("  ").unwrap_err();
    assert!(err.message.contains("An account needs a name."), "{}", err.message);
    let acct = c.create_account("Work – tiếng Việt ⌘").unwrap();
    assert!(acct.id.starts_with("work-ti-ng-vi-t-"), "{}", acct.id);
    assert_eq!(acct.name, "Work – tiếng Việt ⌘");
    assert_eq!(acct.config_dir, sb.state_dir.join("accounts").join(&acct.id).to_string_lossy());
    assert!(!acct.logged_in && acct.email.is_none());
    let second = c.create_account("Personal").unwrap();
    // Listed oldest first.
    let ids: Vec<String> = c.list_accounts().unwrap().into_iter().map(|a| a.id).collect();
    assert_eq!(ids, vec![acct.id.clone(), second.id.clone()]);

    // ACCT-003: the login command for its config folder; unknown ids fail.
    let cmd = c.account_login_command(&acct.id).unwrap();
    assert_eq!(cmd, format!("CLAUDE_CONFIG_DIR='{}' 'claude' auth login --claudeai", acct.config_dir));
    let err = c.account_login_command("nope-0000").unwrap_err();
    assert!(err.message.contains("Unknown account nope-0000"), "{}", err.message);

    // ACCT-004: no credentials anywhere → nulls, for the own login, an account,
    // and an unknown account (= the own login).
    for id in [None, Some(acct.id.as_str()), Some("nope-0000")] {
        let u = c.get_usage(id).unwrap();
        assert!(u.account.is_none() && u.usage.is_none(), "{id:?}: {u:?}");
    }

    // A signed-in account (the fake login's files): `claude auth status` (the
    // fake CLI) gives the email and plan; still no numbers (no network).
    let dir = std::path::Path::new(&acct.config_dir);
    std::fs::write(dir.join(".claude.json"), r#"{"oauthAccount":{"emailAddress":"wörk@example.com"}}"#).unwrap();
    let u = c.get_usage(Some(&acct.id)).unwrap();
    let a = u.account.expect("account");
    assert_eq!(a.email.as_deref(), Some("wörk@example.com"));
    assert_eq!(a.subscription_type.as_deref(), Some("max"));
    assert!(u.usage.is_none());
    // The own login is still signed out.
    assert!(c.get_usage(None).unwrap().account.is_none());
    drop(c);
    sb.stop_daemon();
}
