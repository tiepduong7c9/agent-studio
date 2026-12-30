//! P3-M1 shared fixture ssh.json (from the Electron code: ssh-exec.ts
//! `shellQuote`, SshDialog's port rule, remote-hosts.ts `keyFor` and its
//! saved-host records, ipc.ts `expandRemote`, providers/ssh.ts `joinPosix` and
//! the New-folder check).

use serde_json::{json, Value};
use std::path::PathBuf;
use studio_core::ssh;

fn fixture(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/rewrite/fixtures").join(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

#[test]
fn ssh_fixture() {
    let fx = fixture("ssh.json");
    let cases = fx["cases"].as_array().unwrap();
    for c in cases {
        let a = c["args"].as_array().unwrap();
        let s = |i: usize| a[i].as_str().unwrap();
        let got = match c["fn"].as_str().unwrap() {
            "shellQuote" => json!(ssh::shell_quote(s(0))),
            "portOf" => json!(ssh::port_of(s(0))),
            "keyFor" => json!(ssh::key_for(a[0]["username"].as_str().unwrap(), a[0]["host"].as_str().unwrap())),
            "expandRemote" => json!(ssh::expand_remote(s(0), s(1))),
            "joinPosix" => json!(ssh::join_posix(s(0), s(1))),
            "folderNameOk" => json!(ssh::folder_name_ok(s(0))),
            "savedHosts" => serde_json::to_value(ssh::parse_saved_hosts(s(0))).unwrap(),
            f => panic!("ssh.json: no fn {f}"),
        };
        assert_eq!(got, c["expected"], "ssh.json: {} / {}", c["fn"], c["name"]);
    }
    assert_eq!(cases.len(), 41);
}

#[test]
fn electron_port_22_keeps_electrons_key() {
    // Pins and board columns imported from Electron carry "user@host".
    for h in ssh::parse_saved_hosts(r#"[{"host":"agent-vm1","port":22,"username":"tiep"},{"host":"vm","username":"u"}]"#) {
        assert_eq!(h.id(), ssh::key_for(&h.username, &h.host));
    }
}
