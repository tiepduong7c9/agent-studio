//! P2-M4 shared fixtures: board.json (BOARD-002…013, BOARD-008 filters,
//! PREF-002, NAV-002's board button, the view-prefs store) and
//! navigation.json (NAV-011…013: palette commands, ranking, step keys,
//! placeholder / crumb, the session switcher).

use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use studio_core::attention::Attention;
use studio_core::board::*;
use studio_core::characters::CharacterStore;
use studio_core::navigation::*;
use studio_core::session::SessionMeta;
use studio_core::view_prefs::ViewPrefs;

fn fixture(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/rewrite/fixtures").join(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

fn each(name: &str, mut f: impl FnMut(&str, &[Value], f64) -> Value) -> usize {
    let fx = fixture(name);
    let cases = fx["cases"].as_array().unwrap();
    for c in cases {
        let args = c["args"].as_array().unwrap();
        let now = c.get("now").and_then(Value::as_f64).unwrap_or(0.0);
        let got = f(c["fn"].as_str().unwrap(), args, now);
        assert_eq!(got, c["expected"], "{name}: {} / {}", c["fn"], c["name"]);
    }
    cases.len()
}

fn de<T: for<'de> serde::Deserialize<'de>>(v: &Value) -> T {
    serde_json::from_value(v.clone()).unwrap()
}

fn chars(v: &Value) -> CharacterStore {
    CharacterStore { characters: de(&v["characters"]), assignments: de(&v["assignments"]) }
}

/// The view prefs as the fixture's store state.
fn prefs_of(state: &Value) -> ViewPrefs {
    ViewPrefs::from_json(&json!({ "state": state, "version": 2 }).to_string())
}

fn prefs_state(p: &ViewPrefs) -> Value {
    let get = |k: &str| p.other.get(k).cloned().unwrap_or(json!({}));
    json!({
        "pinnedSessions": get("pinnedSessions"),
        "pinnedMeta": get("pinnedMeta"),
        "unreadSessions": get("unreadSessions"),
        "lastViewed": p.last_viewed,
    })
}

#[test]
fn board_fixture() {
    let n = each("board.json", |f, a, now| match f {
        "countsLabel" => json!(a[0].as_array().unwrap().iter().map(|c| counts_label(&de(c))).collect::<Vec<_>>()),
        "boardModel" => {
            let mut input: BoardInput = de(&a[0]);
            input.chars = chars(&a[0]["chars"]);
            json!(board_model(&input, now))
        }
        "idleSplit" => {
            json!(a[0].as_array().unwrap().iter().map(|c| idle_split(de(&c[0]), de(&c[1]), de(&c[2]), de(&c[3]))).collect::<Vec<_>>())
        }
        "pinsLimit" => json!(a[0].as_array().unwrap().iter().map(|c| pins_limit(de(&c[0]), de(&c[1]), de(&c[2]))).collect::<Vec<_>>()),
        "fitCount" => json!(a[0]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| fit_count(&de::<Vec<f64>>(&c[0]), de(&c[1]), de(&c[2]), de(&c[3])))
            .collect::<Vec<_>>()),
        "boardFilters" => json!(board_filters(&de::<Vec<SessionMeta>>(&a[0]), &de::<Attention>(&a[1]))),
        "boardButtonTitle" => json!(a[0].as_array().unwrap().iter().map(|c| board_button_title(de(&c[0]), de(&c[1]))).collect::<Vec<_>>()),
        "pinnedMetas" => {
            let metas = pinned_metas(&de::<Vec<SessionMeta>>(&a[0]), &de::<BTreeMap<String, bool>>(&a[1]));
            json!(metas.into_iter().map(|(id, m)| json!({ "id": id, "name": m.name, "cwd": m.cwd, "host": m.host })).collect::<Vec<_>>())
        }
        "viewPrefsOps" => {
            let mut p = prefs_of(&a[0]);
            for op in a[1].as_array().unwrap() {
                match op[0].as_str().unwrap() {
                    "togglePin" => p.toggle_pin(op[1].as_str().unwrap()),
                    "toggleUnread" => p.toggle_unread(op[1].as_str().unwrap()),
                    "rememberPinned" => {
                        let metas: Vec<(String, PinnedMeta)> =
                            op[1].as_array().unwrap().iter().map(|m| (m["id"].as_str().unwrap().to_string(), de(m))).collect();
                        p.remember_pinned(&metas);
                    }
                    "pruneSessions" => {
                        let live: HashSet<String> = de(&op[1]);
                        // Electron's prune exactly; the app keeps remote pins (keep_remote).
                        p.prune_sessions(&live, false);
                    }
                    o => panic!("op {o}"),
                }
            }
            prefs_state(&p)
        }
        other => panic!("unknown fn {other}"),
    });
    assert_eq!(n, 18);
}

#[test]
fn navigation_fixture() {
    let n = each("navigation.json", |f, a, _| match f {
        "paletteCommands" => json!(palette_commands(de(&a[0]))),
        "rankPalette" => {
            let items: Vec<PaletteItem> = a[1]
                .as_array()
                .unwrap()
                .iter()
                .map(|i| PaletteItem {
                    key: de(&i["key"]),
                    icon: "add",
                    label: de(&i["label"]),
                    detail: i["detail"].as_str().unwrap_or("").into(),
                    badge: i["badge"].as_str().unwrap_or("").into(),
                })
                .collect();
            json!(rank_palette(a[0].as_str().unwrap(), &items)
                .into_iter()
                .map(|(i, p)| json!({ "key": items[i].key, "positions": p }))
                .collect::<Vec<_>>())
        }
        "keepsOpen" => json!(a[0].as_array().unwrap().iter().map(|k| keeps_open(k.as_str().unwrap())).collect::<Vec<_>>()),
        "paletteKey" => json!(a[0]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                let step = if c[0] == "targets" { Step::Targets } else { Step::Commands };
                palette_key(step, c[1].as_str().unwrap(), c[2].as_str().unwrap())
            })
            .collect::<Vec<_>>()),
        "paletteChrome" => json!(a[0]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                let step = if c[0] == "targets" { Step::Targets } else { Step::Commands };
                let scope = c[1].as_object().map(|o| o.get("host").and_then(Value::as_str));
                palette_chrome(step, scope)
            })
            .collect::<Vec<_>>()),
        "switcher" => {
            let caps: HashMap<String, Vec<Capture>> = de(&a[1]);
            json!(switcher(&de::<Vec<SessionMeta>>(&a[0]), &caps, a[2].as_str().unwrap()))
        }
        other => panic!("unknown fn {other}"),
    });
    assert_eq!(n, 22);
}

/// The app's prune keeps pins cached on a remote host (no SSH before Phase 3).
#[test]
fn prune_keeps_remote_pins() {
    let mut p = prefs_of(&json!({
        "pinnedSessions": { "a": true, "r": true, "gone": true },
        "pinnedMeta": { "r": { "name": "Phiên – ⌘", "cwd": "/x", "host": "me@vm1" }, "gone": { "name": "g", "cwd": "/g", "host": null } },
        "unreadSessions": { "r": true, "gone": true },
        "sessionTag": { "r": "bug" }
    }));
    // D21: tags are dropped — an old saved sessionTag is gone on load.
    assert!(!p.other.contains_key("sessionTag"));
    assert!(p.prune_sessions(&["a".to_string()].into_iter().collect(), true));
    assert_eq!(p.pinned().keys().collect::<Vec<_>>(), ["a", "r"]);
    assert_eq!(p.unread().keys().collect::<Vec<_>>(), ["r"]);
    assert_eq!(p.pinned_meta().keys().collect::<Vec<_>>(), ["r"]);
}
