//! P2-M3 shared fixture studio-tools.json: the agent-studio MCP tools
//! (STUDIO-001…008) against the same fake world as tests/unit/studio-tools.mjs.

use engine_client::sandbox::repo_root;
use engine_client::studio::{StudioOps, StudioRequest, StudioTools, Watch};
use engine_client::SessionMeta;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;

fn fixture(name: &str) -> Value {
    let p = repo_root().join("docs/rewrite/fixtures").join(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

/// The fake engines (see tests/unit/studio-tools.mjs for the world's fields).
struct Fake {
    world: Value,
    sessions: Mutex<Vec<SessionMeta>>,
    events: Mutex<HashMap<String, Vec<Value>>>,
    watchers: Mutex<HashMap<String, Vec<Sender<Value>>>>,
    calls: Mutex<Vec<Value>>,
}

impl Fake {
    fn new(world: Value) -> Self {
        let sessions = serde_json::from_value(world["sessions"].clone()).unwrap();
        let events = world.get("snapshots").and_then(|s| serde_json::from_value(s.clone()).ok()).unwrap_or_default();
        Fake { world, sessions: Mutex::new(sessions), events: Mutex::new(events), watchers: Mutex::default(), calls: Mutex::default() }
    }

    fn fail(&self, op: &str) -> Result<(), String> {
        match self.world.pointer(&format!("/fail/{op}")).and_then(Value::as_str) {
            Some(m) => Err(m.to_string()),
            None => Ok(()),
        }
    }

    fn scripted(&self, key: &str, sid: &str) -> Vec<Value> {
        self.world.get(key).and_then(|m| m.get(sid)).and_then(Value::as_array).cloned().unwrap_or_default()
    }

    fn emit(&self, sid: &str, list: Vec<Value>) {
        for e in list {
            self.events.lock().unwrap().entry(sid.into()).or_default().push(e.clone());
            for tx in self.watchers.lock().unwrap().get(sid).into_iter().flatten() {
                let _ = tx.send(e.clone());
            }
        }
    }
}

impl StudioOps for Fake {
    fn list(&self) -> Result<Vec<SessionMeta>, String> {
        self.fail("list")?;
        Ok(self.sessions.lock().unwrap().clone())
    }
    fn host_keys(&self) -> Vec<String> {
        self.world.get("hostKeys").and_then(|k| serde_json::from_value(k.clone()).ok()).unwrap_or_else(|| vec!["local".into()])
    }
    fn snapshot(&self, sid: &str) -> Result<Option<Vec<Value>>, String> {
        self.fail("snapshot")?;
        if !self.sessions.lock().unwrap().iter().any(|s| s.id == sid) {
            return Ok(None);
        }
        Ok(Some(self.events.lock().unwrap().get(sid).cloned().unwrap_or_default()))
    }
    fn prompt(&self, sid: &str, blocks: Value) -> Result<(), String> {
        self.fail("prompt")?;
        self.calls.lock().unwrap().push(json!(["prompt", sid, blocks]));
        let mut list = vec![json!({ "type": "acp_user", "blocks": blocks })];
        list.extend(self.scripted("onPrompt", sid));
        self.emit(sid, list);
        Ok(())
    }
    fn cancel(&self, sid: &str) -> Result<(), String> {
        self.fail("cancel")?;
        self.calls.lock().unwrap().push(json!(["cancel", sid]));
        Ok(())
    }
    fn create(&self, host_key: &str, cwd: &str, name: Option<&str>) -> Result<SessionMeta, String> {
        self.fail("create")?;
        self.calls.lock().unwrap().push(json!(["create", host_key, cwd, name]));
        let mut m = self.world["created"].clone();
        m["cwd"] = json!(cwd);
        if let Some(n) = name {
            m["name"] = json!(n);
        }
        let m: SessionMeta = serde_json::from_value(m).unwrap();
        self.sessions.lock().unwrap().push(m.clone());
        Ok(m)
    }
    fn watch(&self, sid: &str) -> Result<Watch, String> {
        self.fail("watch")?;
        let (tx, rx) = channel();
        for e in self.scripted("onWatch", sid) {
            self.events.lock().unwrap().entry(sid.into()).or_default().push(e.clone());
            let _ = tx.send(e);
        }
        self.watchers.lock().unwrap().entry(sid.into()).or_default().push(tx);
        Ok(Watch::new(rx, ()))
    }
}

#[test]
fn studio_tools_fixture() {
    let fx = fixture("studio-tools.json");
    let cases = fx["cases"].as_array().unwrap();
    std::thread::scope(|scope| {
        // The waiting cases take up to ~1 s each: run them side by side.
        let handles: Vec<_> = cases
            .iter()
            .map(|c| {
                scope.spawn(move || {
                    let a = c["args"].as_array().unwrap();
                    let tools = StudioTools::new(Fake::new(a[0].clone()));
                    let req: StudioRequest = serde_json::from_value(a[1].clone()).unwrap();
                    let result = tools.run(&req);
                    let calls = tools.ops().calls.lock().unwrap().clone();
                    (c, json!({ "result": result, "calls": calls }))
                })
            })
            .collect();
        for h in handles {
            let (c, got) = h.join().unwrap();
            assert_eq!(got, c["expected"], "{}", c["name"]);
        }
    });
    assert_eq!(cases.len(), 49);
}
