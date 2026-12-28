//! P2-M6 shared fixtures: theme.json (THEME-001…003: the VS Code colour
//! resolver, token rules, the stored-id fallback, color.js arithmetic) and
//! notifications.json (NOTIF-001…005, SESS-014, ROSTER-014, PREF-004).

use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use studio_core::attention::Attention;
use studio_core::notify::*;
use studio_core::session::SessionMeta;
use studio_core::signin::{self, SignInState, TurnItem};
use studio_core::theme::{self, builtin, css_var_name, Color};

fn fixture(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/rewrite/fixtures").join(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

fn each(name: &str, mut f: impl FnMut(&str, &[Value]) -> Value) -> usize {
    let fx = fixture(name);
    let cases = fx["cases"].as_array().unwrap();
    for c in cases {
        let got = f(c["fn"].as_str().unwrap(), c["args"].as_array().unwrap());
        if got != c["expected"] {
            // Big maps: name the first differing keys.
            if let (Some(g), Some(e)) = (got.as_object(), c["expected"].as_object()) {
                let diff: Vec<String> = e
                    .iter()
                    .filter(|(k, v)| g.get(*k) != Some(*v))
                    .map(|(k, v)| format!("{k}: want {v} got {:?}", g.get(k)))
                    .chain(g.keys().filter(|k| !e.contains_key(*k)).map(|k| format!("{k}: extra")))
                    .take(12)
                    .collect();
                panic!("{name}: {} / {}: {diff:#?}", c["fn"], c["name"]);
            }
            panic!("{name}: {} / {}: got {got} want {}", c["fn"], c["name"], c["expected"]);
        }
    }
    cases.len()
}

fn de<T: for<'de> serde::Deserialize<'de>>(v: &Value) -> T {
    serde_json::from_value(v.clone()).unwrap()
}

fn info(t: &theme::ThemeManifest) -> Value {
    json!({ "id": t.id, "label": t.label, "type": t.scheme.as_str() })
}

#[test]
fn theme_fixture() {
    let t = builtin();
    let n = each("theme.json", |f, a| match f {
        "resolveThemeVariables" => {
            let m = t.theme_for(a[0].as_str());
            let mut out = Map::new();
            for (id, c) in theme::resolve(m, &t.registry) {
                out.insert(css_var_name(&id), Value::String(c.css()));
            }
            Value::Object(out)
        }
        "toMonacoRules" => {
            let m = t.theme_for(a[0].as_str());
            Value::Array(
                theme::token_rules(&m.token_colors)
                    .into_iter()
                    .map(|r| {
                        let mut o = Map::new();
                        o.insert("token".into(), json!(r.token));
                        if let Some(f) = r.foreground {
                            o.insert("foreground".into(), json!(f));
                        }
                        if let Some(s) = r.font_style {
                            o.insert("fontStyle".into(), json!(s));
                        }
                        Value::Object(o)
                    })
                    .collect(),
            )
        }
        "themeFor" => info(t.theme_for(a[0].as_str())),
        "availableThemes" => {
            Value::Array(t.available().iter().map(|i| json!({ "id": i.id, "label": i.label, "type": i.scheme.as_str() })).collect())
        }
        "color" => {
            let op = a[0].as_str().unwrap();
            let c = Color::from_hex(a[1].as_str().unwrap());
            let other = || Color::from_hex(a[2].as_str().unwrap());
            let num = |i: usize| a[i].as_f64().unwrap();
            match op {
                "lighten" => json!(c.lighten(num(2)).hex_a()),
                "darken" => json!(c.darken(num(2)).hex_a()),
                "transparent" => json!(c.transparent(num(2)).hex_a()),
                "opaque" => json!(c.make_opaque(&other()).hex_a()),
                "mix" => json!(c.mix(&other(), num(3)).hex_a()),
                "lighter" => json!(Color::lighter_color(&c, &other(), num(3)).hex_a()),
                "darker" => json!(Color::darker_color(&c, &other(), num(3)).hex_a()),
                "toString" => json!(c.css()),
                "isDarker" => json!(c.is_darker_than(&other())),
                "luminance" => json!(c.relative_luminance()),
                _ => panic!("color op {op}"),
            }
        }
        _ => panic!("theme.json: no fn {f}"),
    });
    assert_eq!(n, 33);
}

#[test]
fn notifications_fixture() {
    let n = each("notifications.json", |f, a| match f {
        "notificationText" => {
            let kind = if a[1] == "done" { Kind::Done } else { Kind::Waiting };
            let (title, body) = notification_text(a[0].as_str().unwrap(), kind);
            json!({ "title": title, "body": body })
        }
        "watchStatuses" => {
            let mut w = Watcher::default();
            let steps = a[0].as_array().unwrap();
            Value::Array(
                steps
                    .iter()
                    .map(|st| {
                        let sessions: Vec<SessionMeta> = de(&st["sessions"]);
                        serde_json::to_value(w.watch(&sessions, st["focused"].as_bool().unwrap())).unwrap()
                    })
                    .collect(),
            )
        }
        "outstanding" => {
            let mut o = Outstanding::default();
            // The fixture names notifications; the Rust tags are generated.
            let mut tag_of: HashMap<String, String> = HashMap::new();
            let mut name_of: HashMap<String, String> = HashMap::new();
            let names =
                |tags: Vec<String>, name_of: &HashMap<String, String>| -> Vec<String> { tags.iter().map(|t| name_of[t].clone()).collect() };
            Value::Array(
                a[0].as_array()
                    .unwrap()
                    .iter()
                    .map(|step| {
                        let op = step[0].as_str().unwrap();
                        let id = step[1].as_str().unwrap_or_default().to_string();
                        match op {
                            "post" => {
                                let t = o.post(&format!("sid-{id}"));
                                tag_of.insert(id.clone(), t.clone());
                                name_of.insert(t, id);
                                json!({ "active": names(o.tags(), &name_of) })
                            }
                            "close" => {
                                o.close(&tag_of[&id]);
                                json!({ "active": names(o.tags(), &name_of) })
                            }
                            "click" => {
                                let (gone, sid) = o.click(&tag_of[&id]);
                                assert_eq!(sid, Some(format!("sid-{id}")));
                                json!({ "dismissed": names(gone, &name_of), "open": id, "active": names(o.tags(), &name_of) })
                            }
                            _ => {
                                let gone = o.dismiss_all();
                                json!({ "dismissed": names(gone, &name_of), "active": names(o.tags(), &name_of) })
                            }
                        }
                    })
                    .collect(),
            )
        }
        "badgeCount" => {
            let sessions: Vec<SessionMeta> = de(&a[0]);
            let att: Attention = de(&a[1]);
            json!(badge_count(&sessions, &att))
        }
        "mayPrune" => {
            let g = &a[0];
            let hosts: Vec<String> = de(&g["remoteHosts"]);
            let status: HashMap<String, String> = de(&g["engineStatus"]);
            json!(may_prune(&PruneGate {
                sessions_loaded: g["sessionsLoaded"].as_bool().unwrap(),
                saved_hosts_resolved: g["savedHostsResolved"].as_bool().unwrap(),
                remote_hosts: &hosts,
                engine_status: &status,
            }))
        }
        _ => panic!("notifications.json: no fn {f}"),
    });
    assert_eq!(n, 19);
}

#[test]
fn sign_in_fixture() {
    let n = each("sign-in.json", |f, a| match f {
        "loginProblem" => json!(signin::login_problem(a[0].as_str().unwrap())),
        "turnLoginProblem" => {
            let items: Vec<(String, String)> = a[0]
                .as_array()
                .unwrap()
                .iter()
                .map(|i| (i["kind"].as_str().unwrap().to_string(), i["text"].as_str().unwrap().to_string()))
                .collect();
            let turn = items.iter().map(|(k, t)| match k.as_str() {
                "user" => TurnItem::User,
                "assistant" => TurnItem::Assistant(t),
                "error" => TurnItem::Error(t),
                _ => TurnItem::Other,
            });
            json!(signin::turn_login_problem(turn.collect::<Vec<_>>().into_iter()))
        }
        "signInView" => {
            let s = &a[0];
            let links: Vec<String> = de(&s["links"]);
            let exited = match &s["exited"] {
                Value::String(r) if r == "running" => None,
                Value::Null => Some(None),
                v => Some(v.as_i64()),
            };
            let st = SignInState {
                text: s["text"].as_str().unwrap(),
                links: &links,
                started: s["started"].as_bool().unwrap(),
                exited,
                sent: s["sent"].as_bool().unwrap(),
                error: s["error"].as_str(),
            };
            serde_json::to_value(signin::sign_in_view(&st)).unwrap()
        }
        "signedOutCard" => {
            serde_json::to_value(signin::signed_out_card(a[0].as_str(), a[1].as_str().unwrap(), a[2].as_bool().unwrap())).unwrap()
        }
        "ownLoginCommand" => json!(signin::own_login_command(a[0].as_str().unwrap())),
        _ => panic!("sign-in.json: no fn {f}"),
    });
    assert_eq!(n, 34);
}
