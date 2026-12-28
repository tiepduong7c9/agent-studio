//! P2-M1 shared fixtures: needs-you.json (ROSTER-011/012, NAV-018),
//! roster-groups.json (ROSTER-005…007), recent-sessions.json (ROSTER-013,
//! PREF-003), display-title.json (CHAR-006), roster.json (ROSTER-003…010,
//! WIN-007, WIN-010…012, NAV-007) and characters.json (CHAR-001, CHAR-005,
//! CHAR-007, AGENT-007's adoption).

use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use studio_core::attention::{statuses, Attention, Viewing};
use studio_core::characters::{display_title, to_animal, Character, CharacterStore};
use studio_core::recent::{pick_recent, stamp_viewed};
use studio_core::roster::*;
use studio_core::session::{lane_of, SessionMeta};

fn fixture(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/rewrite/fixtures").join(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

/// Runs every case through `f`; returns how many ran (all must).
fn each(name: &str, mut f: impl FnMut(&str, &[Value], f64) -> Value) -> usize {
    let fx = fixture(name);
    let cases = fx["cases"].as_array().unwrap();
    for c in cases {
        let args = c["args"].as_array().unwrap();
        // Cases without `now` don't read the clock; any value will do.
        let now = c.get("now").and_then(Value::as_f64).unwrap_or(0.0);
        let got = f(c["fn"].as_str().unwrap(), args, now);
        assert_eq!(got, c["expected"], "{name}: {} / {}", c["fn"], c["name"]);
    }
    cases.len()
}

fn de<T: for<'de> serde::Deserialize<'de>>(v: &Value) -> T {
    serde_json::from_value(v.clone()).unwrap()
}

fn sessions(v: &Value) -> Vec<SessionMeta> {
    de(v)
}

fn ids(list: &[&SessionMeta]) -> Value {
    json!(list.iter().map(|s| s.id.clone()).collect::<Vec<_>>())
}

fn chars(v: &Value) -> CharacterStore {
    CharacterStore { characters: de(&v["characters"]), assignments: de(&v["assignments"]) }
}

#[test]
fn needs_you_fixture() {
    let n = each("needs-you.json", |f, a, _| match f {
        "laneOf" => json!(lane_of(&de(&a[0]), a[1].as_bool().unwrap(), a[2].as_bool().unwrap())),
        "needsYouList" => ids(&de::<Attention>(&a[1]).needs_you_list(&sessions(&a[0]))),
        "markViewed" => {
            let mut at: Attention = de(&a[0]);
            at.mark_viewed(a[1].as_str().unwrap(), &sessions(&a[2]));
            json!(at)
        }
        "pruneAttention" => {
            let mut at: Attention = de(&a[0]);
            let live: HashSet<String> = de(&a[1]);
            at.prune(&live);
            json!(at)
        }
        "applySessions" => {
            let mut at = Attention::default();
            let mut prev: HashMap<String, Option<String>> = HashMap::new();
            let out: Vec<Value> = a[0]
                .as_array()
                .unwrap()
                .iter()
                .map(|st| {
                    let list = sessions(&st["sessions"]);
                    let viewing = Viewing { sid: st["viewing"]["sid"].as_str(), focused: st["viewing"]["focused"].as_bool().unwrap() };
                    at.apply_sessions(&prev, &list, viewing, st["now"].as_i64().unwrap());
                    prev.extend(statuses(&list));
                    json!(at)
                })
                .collect();
            json!(out)
        }
        other => panic!("unknown fn {other}"),
    });
    assert_eq!(n, 19);
}

fn head_json(h: &TeamHead) -> Value {
    match h {
        TeamHead::Sessions(s) => json!({ "kind": "sessions", "sessions": ids(s) }),
        TeamHead::Elsewhere(s, lane) => json!({ "kind": "elsewhere", "session": s.id, "lane": lane }),
        TeamHead::Agent => json!({ "kind": "agent" }),
        TeamHead::Label => json!({ "kind": "label" }),
    }
}

#[test]
fn roster_groups_fixture() {
    let n = each("roster-groups.json", |f, a, _| {
        assert_eq!(f, "buildTeamGroups");
        let input = &a[0];
        let list = sessions(&input["sessions"]);
        let active: HashMap<String, ActiveLane> = input["active"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p[0].as_str().unwrap().to_string(), if p[1] == "needs" { ActiveLane::Needs } else { ActiveLane::Scheduled }))
            .collect();
        let characters: Vec<Character> = de(&input["characters"]);
        let assignments: BTreeMap<String, String> = de(&input["assignments"]);
        let groups = build_team_groups(&list, &active, &characters, &assignments);
        json!({
            "count": team_count(&groups),
            "groups": groups.iter().map(|g| json!({ "characterId": g.character_id, "head": head_json(&g.head), "tasks": ids(&g.tasks) })).collect::<Vec<_>>(),
        })
    });
    assert_eq!(n, 3);
}

#[test]
fn recent_sessions_fixture() {
    let n = each("recent-sessions.json", |f, a, _| match f {
        "stampViewed" => {
            let mut lv: BTreeMap<String, i64> = de(&a[0]);
            stamp_viewed(&mut lv, a[1].as_str().unwrap(), a[2].as_i64().unwrap());
            json!(lv)
        }
        "pickRecent" => {
            let list = sessions(&a[0]);
            let lv: BTreeMap<String, i64> = de(&a[1]);
            let ex: HashSet<String> = de(&a[2]);
            ids(&pick_recent(&list, &lv, &ex, a[3].as_u64().map_or(3, |n| n as usize)))
        }
        other => panic!("unknown fn {other}"),
    });
    assert_eq!(n, 4);
}

#[test]
fn display_title_fixture() {
    let n = each("display-title.json", |f, a, _| {
        assert_eq!(f, "displayTitle");
        json!(display_title(a[0]["name"].as_str().unwrap(), a[1].as_str().unwrap()))
    });
    assert_eq!(n, 11);
}

#[test]
fn roster_fixture() {
    let n = each("roster.json", |f, a, now| match f {
        "activeSessions" => {
            let list = sessions(&a[0]);
            let r = active_sessions(&list, &de(&a[1]), a[2].as_str());
            json!({ "needs": ids(&r.needs), "running": ids(&r.running), "scheduled": ids(&r.scheduled) })
        }
        "statusOf" => json!(status_of(&de(&a[0]), a[1].as_bool().unwrap(), a[2].as_bool().unwrap(), now)),
        "rosterModel" => json!(roster_model(&sessions(&a[0]), &de(&a[1]), &chars(&a[2]), a[3].as_str(), now)),
        "reasonOf" => json!(reason_of(&de(&a[0]), a[1].as_bool().unwrap())),
        "runningBar" => {
            let lv: BTreeMap<String, i64> = de(&a[3]);
            json!(running_bar(&sessions(&a[0]), &de(&a[1]), &chars(&a[2]), &lv, a[4].as_str(), a[5].as_bool().unwrap(), now))
        }
        "recentCardsShown" => json!(a[0]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| recent_cards_shown(p[0].as_f64().unwrap(), p[1].as_u64().unwrap() as usize))
            .collect::<Vec<_>>()),
        "rosterToggle" => json!(roster_toggle(&sessions(&a[0]), &de(&a[1]), a[2].as_str(), a[3].as_bool().unwrap())),
        "clampRosterWidth" => json!(a[0]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| clamp_roster_width(p[0].as_f64().unwrap(), p[1].as_f64().unwrap()) as i64)
            .collect::<Vec<_>>()),
        "characterTitle" => json!(de::<Vec<Character>>(&a[0]).iter().map(Character::title).collect::<Vec<_>>()),
        other => panic!("unknown fn {other}"),
    });
    assert_eq!(n, 31);
}

#[test]
fn characters_fixture() {
    let n = each("characters.json", |f, a, _| match f {
        "toAnimal" => json!(a[0].as_array().unwrap().iter().map(to_animal).collect::<Vec<_>>()),
        "characterLabel" => json!(de::<Vec<Character>>(&a[0]).iter().map(Character::label).collect::<Vec<_>>()),
        "migrate" => {
            let store = CharacterStore::from_value(&a[0]);
            json!({ "characters": store.characters, "assignments": store.assignments, "stored": store.to_value() })
        }
        "adoptAgentSessions" => {
            let mut store = chars(&a[0]);
            let list: Vec<(String, Option<String>, Option<String>)> = a[1]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| {
                    (
                        s["id"].as_str().unwrap().to_string(),
                        s["agentId"].as_str().map(str::to_string),
                        s["host"].as_str().map(str::to_string),
                    )
                })
                .collect();
            store.adopt_agent_sessions(list.iter().map(|(i, a, h)| (i.as_str(), a.as_deref(), h.as_deref())));
            json!(store.assignments)
        }
        // P2-M2 (CHAR-003/004, AGENT-001/005): the store's actions; new ids are
        // "new-N" and an add without a look gets a random one ("<random>").
        "storeOps" => {
            let mut store = chars(&a[0]);
            let mut random = std::collections::HashSet::new();
            let mut fresh = 0;
            for op in a[1].as_array().unwrap() {
                let op = op.as_array().unwrap();
                let s = |i: usize| op.get(i).and_then(Value::as_str);
                match s(0).unwrap() {
                    "add" => {
                        fresh += 1;
                        let id = format!("new-{fresh}");
                        let init = op.get(1).cloned().unwrap_or(json!({}));
                        let look = init["look"].as_str().map(str::to_string).unwrap_or_else(|| {
                            random.insert(id.clone());
                            studio_core::characters::random_look(fresh * 7919).to_string()
                        });
                        let mut c: Character = de(
                            &json!({ "id": id, "name": init["name"].as_str().unwrap_or(""), "role": init["role"].as_str().unwrap_or(""), "look": look }),
                        );
                        if !init["agent"].is_null() {
                            c.agent = Some(de(&init["agent"]));
                        }
                        store.add_character(c);
                    }
                    "update" => {
                        let p = &op[2];
                        store.update_character(s(1).unwrap(), p["name"].as_str(), p["role"].as_str(), p["look"].as_str());
                        if p["look"].is_string() {
                            random.remove(s(1).unwrap());
                        }
                    }
                    "remove" => store.remove_character(s(1).unwrap()),
                    "assign" => store.assign(s(1).unwrap(), s(2)),
                    "duplicate" => {
                        fresh += 1;
                        let id = format!("new-{fresh}");
                        if random.contains(s(1).unwrap()) {
                            random.insert(id.clone());
                        }
                        store.duplicate(s(1).unwrap(), id);
                    }
                    "removeAgent" => {
                        store.remove_agent(s(1).unwrap(), s(2));
                    }
                    other => panic!("op {other}"),
                }
            }
            let characters: Vec<Value> = store
                .characters
                .iter()
                .map(|c| {
                    let mut v = json!(c);
                    if random.contains(&c.id) {
                        assert_ne!(c.look, "owl");
                        v["look"] = json!("<random>");
                    }
                    v
                })
                .collect();
            json!({ "characters": characters, "assignments": store.assignments })
        }
        other => panic!("unknown fn {other}"),
    });
    assert_eq!(n, 10);
}

#[test]
fn store_round_trip_keeps_unknown_fields() {
    let text = r#"{"state":{"characters":[{"id":"c1","name":"Mia","role":"","look":"fox","future":{"x":1}}],"assignments":{"s":"c1"}},"version":3}"#;
    let store = CharacterStore::from_json(text);
    assert_eq!(store.characters[0].extra["future"], json!({ "x": 1 }));
    assert_eq!(CharacterStore::from_json(&store.to_json()), store);
    assert_eq!(CharacterStore::from_json("not json"), CharacterStore::default());
}
