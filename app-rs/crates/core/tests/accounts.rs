//! P2-M5 shared fixtures: accounts.json (ACCT-002…007, STATUS-001,
//! STATUS-004…006) and login-code.json (ACCT-003's code field).

use serde_json::{json, Value};
use std::path::PathBuf;
use studio_core::accounts::*;

fn fixture(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/rewrite/fixtures").join(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

fn each(name: &str, mut f: impl FnMut(&str, &[Value], f64) -> Value) -> usize {
    let fx = fixture(name);
    let cases = fx["cases"].as_array().unwrap();
    for c in cases {
        let now = c["now"].as_f64().unwrap_or(0.);
        let got = f(c["fn"].as_str().unwrap(), c["args"].as_array().unwrap(), now);
        assert_eq!(got, c["expected"], "{name}: {} / {}", c["fn"], c["name"]);
    }
    cases.len()
}

fn de<T: for<'de> serde::Deserialize<'de>>(v: &Value) -> T {
    serde_json::from_value(v.clone()).unwrap()
}

/// "unfetched" = undefined, null = loading, else the detail.
fn state(v: &Value) -> UsageState {
    match v {
        Value::String(s) if s == "unfetched" => UsageState::Unfetched,
        Value::Null => UsageState::Loading,
        d => UsageState::Loaded(Box::new(de(d))),
    }
}

/// A number as JSON from JS holds it (integers without a fraction).
fn num(x: f64) -> Value {
    if x == x.trunc() {
        json!(x as i64)
    } else {
        json!(x)
    }
}

fn usage(v: &Value) -> Option<UsageData> {
    (!v.is_null()).then(|| de(v))
}

fn session(v: &Value) -> (Option<String>, Option<String>) {
    (v["host"].as_str().map(str::to_string), v["accountId"].as_str().map(str::to_string))
}

#[test]
fn accounts_fixture() {
    let n = each("accounts.json", |f, a, now| match f {
        "usageKey" => json!(usage_key(a[0].as_str(), a[1].as_str())),
        "usageTargetOf" => {
            let s = (!a[0].is_null()).then(|| session(&a[0]));
            json!(usage_target_of(s.as_ref().map(|(h, x)| (h.as_deref(), x.as_deref())), a[1].as_str()))
        }
        "shortEmail" => json!(short_email(a[0].as_str().unwrap(), a[1].as_u64().map_or(24, |m| m as usize))),
        "peakUtil" => num(peak_util(usage(&a[0]).as_ref())),
        "peakWindowLabel" => json!(peak_window_label(usage(&a[0]).as_ref())),
        "level" => json!(level(a[0].as_f64().unwrap())),
        "fmtResets" => json!(fmt_resets(a[0].as_str(), now)),
        "planLabel" => json!(plan_label(a[0].as_str())),
        "usageButton" => json!(usage_button(&state(&a[0]))),
        "usagePopover" => json!(usage_popover(&state(&a[0]), now)),
        "usageWarnings" => {
            let mut w = UsageWarnings::default();
            let steps = a[0].as_array().unwrap();
            json!(steps
                .iter()
                .map(|step| {
                    let pairs: Vec<(String, Option<UsageDetail>)> = step
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|p| (p[0].as_str().unwrap().to_string(), (!p[1].is_null()).then(|| de(&p[1]))))
                        .collect();
                    let toasts = w.check(pairs.iter().map(|(k, d)| (k.as_str(), d.as_ref())));
                    json!({ "warned": w.warned, "toasts": toasts })
                })
                .collect::<Vec<_>>())
        }
        "pollTargets" => {
            let remotes: Vec<String> = de(&a[0]);
            let sessions: Vec<(Option<String>, Option<String>)> = a[1].as_array().unwrap().iter().map(session).collect();
            json!(poll_targets(&remotes, sessions.iter().map(|(h, x)| (h.as_deref(), x.as_deref()))))
        }
        "loginDialog" => json!(login_dialog(a[0].as_str(), a[1]["name"].as_str().unwrap())),
        "loginCodeState" => json!(login_code_state(a[0].as_str().unwrap(), a[1].as_bool().unwrap(), a[2].as_bool().unwrap())),
        "addAccount" => json!(add_account(a[0].as_str().unwrap())),
        "accountError" => json!(account_error(a[0].as_str().unwrap())),
        other => panic!("unknown fn {other}"),
    });
    assert!(n >= 60, "{n} cases");
}

#[test]
fn login_code_fixture() {
    let n = each("login-code.json", |f, a, _| match f {
        "loginCodeInput" => json!(login_code_input(a[0].as_str().unwrap())),
        "looksLikeLoginCode" => json!(looks_like_login_code(a[0].as_str().unwrap())),
        other => panic!("unknown fn {other}"),
    });
    assert_eq!(n, 7);
}
