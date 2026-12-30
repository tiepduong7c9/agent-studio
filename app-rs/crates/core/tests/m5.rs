//! M5 shared fixtures: pickers.json (MODEL-001…005), bookmarks.json (CHAT-020),
//! new-session.json (SESS-001/002), title-bar.json (WIN-005, CHAT-005), and the
//! parts of fuzzy.json / session-format.json the M5 UI uses.

use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use studio_core::bookmarks::{
    bookmark_label, previous_bookmark, reading_spot, visible_bookmarks, Bookmark, BookmarkStore, RowBounds, Spot,
};
use studio_core::fuzzy::fuzzy_match;
use studio_core::models::{is_legacy_model, toolbar, EffortState, ModeState, ModelState, PickerState};
use studio_core::new_session::{keeps_palette_open, new_session_targets, rank_targets, TargetInput};
use studio_core::session::{
    connection_banner, engine_status, host_label, lane_of, pill_status, project_label, reconnect_delay_ms, rel_time, session_activity,
    session_status, SessionMeta, MAX_RECONNECT_ATTEMPTS, RECONNECT_JITTER_MS,
};
use studio_core::thread::ThreadItem;

fn fixture(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/rewrite/fixtures").join(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

fn each(name: &str, mut f: impl FnMut(&str, &[Value], Option<f64>) -> Option<Value>) -> usize {
    let fx = fixture(name);
    let mut ran = 0;
    for c in fx["cases"].as_array().unwrap() {
        let args = c["args"].as_array().unwrap();
        let now = c.get("now").and_then(Value::as_f64);
        let Some(got) = f(c["fn"].as_str().unwrap(), args, now) else { continue };
        assert_eq!(got, c["expected"], "{name}: {} / {}", c["fn"], c["name"]);
        ran += 1;
    }
    ran
}

fn de<T: for<'de> serde::Deserialize<'de>>(v: &Value) -> Option<T> {
    (!v.is_null()).then(|| serde_json::from_value(v.clone()).unwrap())
}

#[test]
fn pickers_fixture() {
    let ran = each("pickers.json", |f, a, _| {
        Some(match f {
            "isLegacyModel" => json!(a[0].as_array().unwrap().iter().map(|v| is_legacy_model(v.as_str().unwrap())).collect::<Vec<_>>()),
            "toolbar" => {
                let s = &a[0];
                let mode: Option<ModeState> = s.get("modeState").and_then(de);
                let model_state: Option<ModelState> = s.get("modelState").and_then(de);
                let effort: Option<EffortState> = s.get("effortState").and_then(de);
                let tb = toolbar(mode.as_ref(), model_state.as_ref(), effort.as_ref(), s.get("model").and_then(Value::as_str));
                serde_json::to_value(tb).unwrap()
            }
            "pickerState" => {
                let mut st = PickerState::default();
                let out: Vec<Value> = a[0]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|step| {
                        if let Some(snap) = step.get("snapshot") {
                            st = PickerState::from_snapshot(snap);
                        } else if let Some(e) = step.get("event") {
                            st.apply_event(e);
                        } else {
                            let l = step["local"].as_array().unwrap();
                            let id = l[1].as_str().unwrap();
                            match l[0].as_str().unwrap() {
                                "mode" => st.set_mode_local(id),
                                "model" => st.set_model_local(id),
                                _ => st.set_effort_local(id),
                            }
                        }
                        serde_json::to_value(&st).unwrap()
                    })
                    .collect();
                json!(out)
            }
            other => panic!("unknown fn {other}"),
        })
    });
    assert_eq!(ran, 15);
}

/// The fixture's `{kind, id, text|title|message}` rows as thread items.
fn item(v: &Value) -> ThreadItem {
    let id = v["id"].as_str().unwrap().to_string();
    let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    match v["kind"].as_str().unwrap() {
        "user" => ThreadItem::User { id, text: s("text"), images: None, meta: None },
        "assistant" => ThreadItem::Assistant { id, text: s("text") },
        "thought" => ThreadItem::Thought { id, text: s("text"), started_at: None, ended_at: None },
        "tool" => ThreadItem::Tool {
            id,
            tool_call_id: "t".into(),
            title: s("title"),
            status: "completed".into(),
            tool_kind: None,
            content: vec![],
        },
        "plan" => ThreadItem::Plan { id, entries: vec![] },
        "permission" => ThreadItem::Permission { id, request_id: "r".into(), request: json!({}), resolved: None },
        "elicitation" => ThreadItem::Elicitation { id, request_id: "r".into(), request: json!({}), resolved: None },
        "notice" => ThreadItem::Notice { id, text: s("text"), notice: None },
        "interrupted" => ThreadItem::Interrupted { id },
        "error" => ThreadItem::Error { id, message: s("message") },
        k => panic!("kind {k}"),
    }
}

#[test]
fn bookmarks_fixture() {
    let ran = each("bookmarks.json", |f, a, _| {
        Some(match f {
            "bookmarkLabel" => json!(a[0].as_array().unwrap().iter().map(|v| bookmark_label(&item(v))).collect::<Vec<_>>()),
            "visibleBookmarks" => {
                let stored: Vec<Bookmark> = de(&a[0]).unwrap();
                let items: Vec<ThreadItem> = a[1].as_array().unwrap().iter().map(item).collect();
                json!(visible_bookmarks(&stored, &items).iter().map(|b| b.item_id.clone()).collect::<Vec<_>>())
            }
            "readingSpot" => {
                let rows: Vec<RowBounds> = de(&a[0]).unwrap();
                serde_json::to_value(reading_spot(&rows, a[1].as_f64().unwrap())).unwrap()
            }
            "previousBookmark" => {
                let marks: Vec<Bookmark> = de(&a[0]).unwrap();
                let ids: Vec<&str> = a[1].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
                let spot: Option<Spot> = de(&a[2]);
                json!(previous_bookmark(&marks, &ids, spot.as_ref()).map(|b| b.item_id.clone()))
            }
            "store" => {
                let mut st = BookmarkStore::default();
                let out: Vec<Value> = a[0]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|op| {
                        let op = op.as_array().unwrap();
                        let sid = |i: usize| op[i].as_str().unwrap().to_string();
                        match op[0].as_str().unwrap() {
                            "add" => {
                                let order: HashMap<String, usize> = op[3]
                                    .as_array()
                                    .unwrap()
                                    .iter()
                                    .enumerate()
                                    .map(|(i, v)| (v.as_str().unwrap().to_string(), i))
                                    .collect();
                                st.add(&sid(1), de(&op[2]).unwrap(), &order);
                            }
                            "remove" => st.remove(&sid(1), &sid(2)),
                            _ => {
                                st.prune(&op[1].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect::<HashSet<_>>())
                            }
                        }
                        serde_json::to_value(&st.by_session).unwrap()
                    })
                    .collect();
                // The persisted form round-trips (agent-studio.bookmarks).
                assert_eq!(BookmarkStore::from_json(&st.to_json()), st);
                json!(out)
            }
            other => panic!("unknown fn {other}"),
        })
    });
    assert_eq!(ran, 13);
}

#[test]
fn new_session_fixture() {
    let ran = each("new-session.json", |f, a, _| {
        Some(match f {
            "newSessionTargets" => serde_json::to_value(new_session_targets(&de::<TargetInput>(&a[0]).unwrap())).unwrap(),
            "rankTargets" => {
                let targets = new_session_targets(&de::<TargetInput>(&a[1]).unwrap());
                let ranked = rank_targets(a[0].as_str().unwrap(), &targets);
                json!(ranked.into_iter().map(|(i, p)| json!({ "key": targets[i].key, "positions": p })).collect::<Vec<_>>())
            }
            "keepsPaletteOpen" => {
                json!(a[0].as_array().unwrap().iter().map(|k| keeps_palette_open(k.as_str().unwrap())).collect::<Vec<_>>())
            }
            other => panic!("unknown fn {other}"),
        })
    });
    assert_eq!(ran, 10);
}

#[test]
fn title_bar_fixture() {
    let ran = each("title-bar.json", |f, a, now| {
        let meta = || de::<SessionMeta>(&a[0]).unwrap();
        let now = now.unwrap_or(0.0);
        Some(match f {
            "sessionStatus" => serde_json::to_value(session_status(&meta(), a[1].as_bool().unwrap(), now)).unwrap(),
            "pillStatus" => serde_json::to_value(pill_status(&meta(), a[1].as_bool().unwrap(), a[2].as_str(), now)).unwrap(),
            "laneOf" => serde_json::to_value(lane_of(&meta(), a[1].as_bool().unwrap(), a[2].as_bool().unwrap())).unwrap(),
            "engineStatus" => json!(a[0]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| engine_status(p["connected"].as_bool().unwrap_or(false), p["permanent"].as_bool().unwrap_or(false)))
                .collect::<Vec<_>>()),
            "connectionBanner" => {
                let st = |s: &str| match s {
                    "connected" => engine_status(true, false),
                    "lost" => engine_status(false, true),
                    _ => engine_status(false, false),
                };
                json!(a[0].as_array().unwrap().iter().map(|s| connection_banner(st(s.as_str().unwrap()))).collect::<Vec<_>>())
            }
            "reconnectPlan" => {
                json!({ "delays": (0..MAX_RECONNECT_ATTEMPTS).map(reconnect_delay_ms).collect::<Vec<_>>(), "jitterMs": RECONNECT_JITTER_MS })
            }
            other => panic!("unknown fn {other}"),
        })
    });
    assert_eq!(ran, 21);
}

#[test]
fn fuzzy_fixture() {
    let ran = each("fuzzy.json", |f, a, _| {
        Some(match f {
            "fuzzyMatch" => serde_json::to_value(fuzzy_match(a[0].as_str().unwrap(), a[1].as_str().unwrap())).unwrap(),
            "rank" => {
                let q = a[0].as_str().unwrap();
                let mut m: Vec<(String, i64)> = a[1]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|p| fuzzy_match(q, p.as_str().unwrap()).map(|x| (p.as_str().unwrap().to_string(), x.score)))
                    .collect();
                m.sort_by_key(|x| std::cmp::Reverse(x.1));
                json!(m.into_iter().map(|x| x.0).collect::<Vec<_>>())
            }
            other => panic!("unknown fn {other}"),
        })
    });
    assert_eq!(ran, 7);
}

/// The session-format helpers the pill and bookmark list use (schedule labels come in Phase 2).
#[test]
fn session_format_fixture() {
    let ran = each("session-format.json", |f, a, now| match f {
        "sessionActivity" => Some(json!(session_activity(&de::<SessionMeta>(&a[0]).unwrap()).map(|ms| ms as i64))),
        "relTime" => Some(json!(rel_time(a[0].as_f64(), now.unwrap()))),
        "projectLabel" => Some(json!(project_label(a[0].as_str().unwrap()))),
        "hostLabel" => Some(json!(host_label(a[0].as_str()))),
        "scheduleLabel" => Some(json!(studio_core::session::schedule_label(&a[0], now.unwrap()))),
        "scheduleShort" => Some(json!(studio_core::session::schedule_short(&a[0], now.unwrap()))),
        _ => None,
    });
    assert_eq!(ran, 15);
}
