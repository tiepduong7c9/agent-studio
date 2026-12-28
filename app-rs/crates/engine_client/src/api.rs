//! Typed `sessionManager` facade (ENGINE-PROTOCOL.md §3–4). Only what the
//! spike needs; events and snapshots stay `serde_json::Value`-based so the
//! thread builder can consume them exactly like the JS one.

use crate::client::{Client, EngineError, Subscription};
use serde::Deserialize;
use serde_json::{json, Value};
pub use studio_core::composer::{Command, SkillRef};
/// A past Claude conversation in the session's folder (`AcpConversation`).
pub use studio_core::resume::ResumeEntry as Conversation;

pub const SM: &str = "sessionManager";

/// `SessionMeta` lives in `studio_core::session` (the app's pure logic reads it).
pub use studio_core::new_session::ProjectRef as ProjectConversations;
pub use studio_core::session::SessionMeta;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    #[serde(default)]
    pub events: Vec<Value>,
    #[serde(default)]
    pub claude_status: Option<String>,
    #[serde(default)]
    pub acp_session_id: Option<String>,
    #[serde(default)]
    pub mode_state: Option<Value>,
    #[serde(default)]
    pub model: Option<String>,
    /// `{currentModelId, availableModels}` (MODEL-002).
    #[serde(default)]
    pub model_state: Option<Value>,
    /// `{currentEffortId, availableEfforts}`; null when the model has none (MODEL-004).
    #[serde(default)]
    pub effort_state: Option<Value>,
    #[serde(default)]
    pub loading: Option<bool>,
    #[serde(default)]
    pub seq_base: Option<i64>,
    /// Slash commands the agent advertises (`acp_commands`).
    #[serde(default)]
    pub available_commands: Option<Vec<Command>>,
    /// Context-window occupancy (`acp_usage`).
    #[serde(default)]
    pub usage: Option<Usage>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
pub struct Usage {
    #[serde(default)]
    pub used: f64,
    #[serde(default)]
    pub size: f64,
}

impl Usage {
    /// COMP-009: "N% context" (rounded, capped at 100); None without a size.
    pub fn percent(&self) -> Option<u32> {
        (self.size > 0.0).then(|| ((self.used / self.size) * 100.0).round().min(100.0) as u32)
    }
}

/// `AgentInfo` (ENGINE-PROTOCOL §5), the fields the app uses so far.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// One line given at creation ('' when none).
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub home: String,
    #[serde(default)]
    pub created_at: String,
    /// Its front chat, when one exists.
    #[serde(default)]
    pub front_sid: Option<String>,
    #[serde(default)]
    pub setup_done: bool,
    #[serde(default)]
    pub allowed_folders: Vec<String>,
    #[serde(default)]
    pub allow_gh: bool,
    #[serde(default)]
    pub account_id: Option<String>,
    /// Unfinished tasks (older engines omit it).
    #[serde(default)]
    pub open_tasks: Option<u32>,
}

/// `createAgent`'s reply.
#[derive(Clone, Debug, Deserialize)]
pub struct CreatedAgent {
    pub agent: AgentInfo,
    pub session: SessionMeta,
}

/// How a `snapshot` call spent its time (load timing).
#[derive(Clone, Copy, Debug)]
pub struct SnapshotTiming {
    pub call: crate::client::CallTiming,
    /// Wire value → JSON → `Snapshot`.
    pub convert: std::time::Duration,
}

impl SnapshotTiming {
    /// Wire decode on the reader thread + conversion here.
    pub fn decode(&self) -> std::time::Duration {
        self.call.frame.map_or(std::time::Duration::ZERO, |f| f.decode) + self.convert
    }
    pub fn bytes(&self) -> usize {
        self.call.frame.map_or(0, |f| f.bytes)
    }
}

fn decode<T: for<'de> Deserialize<'de>>(v: Value) -> Result<T, EngineError> {
    serde_json::from_value(v).map_err(|e| EngineError { kind: 0, message: format!("bad engine reply: {e}"), name: None, data: Value::Null })
}

/// Text-only prompt blocks.
pub fn text_blocks(text: &str) -> Value {
    json!([{ "type": "text", "text": text }])
}

impl Client {
    pub fn ping(&self) -> Result<String, EngineError> {
        Ok(self.call("ping", "ping", None)?.as_str().unwrap_or_default().to_string())
    }

    pub fn list_sessions(&self) -> Result<Vec<SessionMeta>, EngineError> {
        decode(self.call(SM, "list", None)?)
    }

    pub fn create_session(&self, cwd: &str, name: Option<&str>) -> Result<SessionMeta, EngineError> {
        let mut arg = json!({ "cwd": cwd });
        if let Some(n) = name {
            arg["name"] = json!(n);
        }
        decode(self.call(SM, "create", Some(arg))?)
    }

    /// `create` with the internal agent fields: a session of agent `agent_id`,
    /// a task session when `agent_task` is set (the engine's own task tool does
    /// this; the demo seed and tests use it).
    pub fn create_agent_session(
        &self,
        cwd: &str,
        name: &str,
        agent_id: &str,
        agent_task: Option<&str>,
    ) -> Result<SessionMeta, EngineError> {
        let mut arg = json!({ "cwd": cwd, "name": name, "agentId": agent_id });
        if let Some(t) = agent_task {
            arg["agentTask"] = json!(t);
        }
        decode(self.call(SM, "create", Some(arg))?)
    }

    /// None for an unknown sid. Resumes a suspended session.
    pub fn snapshot(&self, sid: &str) -> Result<Option<Snapshot>, EngineError> {
        self.snapshot_timed(sid).0
    }

    /// [`Client::snapshot`] with its timing: engine / transfer / wire decode
    /// from the client, plus the JSON → `Snapshot` conversion here.
    pub fn snapshot_timed(&self, sid: &str) -> (Result<Option<Snapshot>, EngineError>, SnapshotTiming) {
        let arg = crate::wire::Wire::from_json(&json!(sid));
        let (r, call) = self.call_wire_timed(SM, "snapshot", arg, crate::client::DEFAULT_CALL_TIMEOUT);
        let t = std::time::Instant::now();
        let r = r.map(crate::wire::Wire::into_json).and_then(|v| if v.is_null() { Ok(None) } else { decode(v).map(Some) });
        (r, SnapshotTiming { call, convert: t.elapsed() })
    }

    pub fn prompt(&self, sid: &str, blocks: Value) -> Result<(), EngineError> {
        self.call(SM, "prompt", Some(json!({ "sid": sid, "blocks": blocks }))).map(|_| ())
    }

    pub fn prompt_text(&self, sid: &str, text: &str) -> Result<(), EngineError> {
        self.prompt(sid, text_blocks(text))
    }

    pub fn cancel(&self, sid: &str) -> Result<(), EngineError> {
        self.call(SM, "cancel", Some(json!(sid))).map(|_| ())
    }

    /// `option_id` None = cancelled.
    pub fn permission_response(&self, sid: &str, request_id: &str, option_id: Option<&str>) -> Result<(), EngineError> {
        self.call(SM, "permissionResponse", Some(json!({ "sid": sid, "requestId": request_id, "optionId": option_id }))).map(|_| ())
    }

    /// CMD-004: a fresh conversation in the same session (`acp_reset` follows).
    /// Answer a question form (PERM-005): `response` = `{action:'accept',content}`
    /// / `{action:'decline'}` / `{action:'cancel'}`.
    pub fn elicitation_response(&self, sid: &str, request_id: &str, response: Value) -> Result<(), EngineError> {
        self.call(SM, "elicitationResponse", Some(json!({ "sid": sid, "requestId": request_id, "response": response }))).map(|_| ())
    }

    pub fn new_conversation(&self, sid: &str) -> Result<(), EngineError> {
        self.call(SM, "newConversation", Some(json!(sid))).map(|_| ())
    }

    /// CMD-005: past conversations in the session's folder, newest first.
    pub fn list_conversations(&self, sid: &str) -> Result<Vec<Conversation>, EngineError> {
        decode(self.call(SM, "listConversations", Some(json!(sid)))?)
    }

    /// CMD-005/006: switch to another conversation (`acp_reset`, then replay).
    pub fn resume_conversation(&self, sid: &str, session_id: &str) -> Result<(), EngineError> {
        self.call(SM, "resumeConversation", Some(json!({ "sid": sid, "sessionId": session_id }))).map(|_| ())
    }

    /// Personal skills + every known project's (`extra_cwd` is scanned even
    /// without conversations). The app keeps the ones for its cwd
    /// (`studio_core::composer::skills_for_project`).
    pub fn list_skills(&self, extra_cwd: Option<&str>) -> Result<Vec<SkillRef>, EngineError> {
        decode(self.call(SM, "listSkills", extra_cwd.map(|c| json!(c)))?)
    }

    /// The agents on this host (MEDIA-003 reads their home and allowed folders).
    pub fn list_agents(&self) -> Result<Vec<AgentInfo>, EngineError> {
        decode(self.call(SM, "listAgents", None)?)
    }

    /// AGENT-006: the agent's front chat, starting a new one if it is closed.
    /// `Unknown agent <id>` for an id this host doesn't have.
    pub fn open_agent(&self, id: &str) -> Result<SessionMeta, EngineError> {
        decode(self.call(SM, "openAgent", Some(json!(id)))?)
    }

    /// AGENT-001 (P2-M2's dialog; the demo seed uses it now): the agent's home
    /// and its front chat, which starts the setup interview.
    pub fn create_agent(&self, name: &str, role: &str) -> Result<CreatedAgent, EngineError> {
        decode(self.call(SM, "createAgent", Some(json!({ "name": name, "role": role })))?)
    }

    /// MODEL-001 (fire-and-forget; `acp_mode` follows).
    pub fn set_mode(&self, sid: &str, mode_id: &str) -> Result<(), EngineError> {
        self.call(SM, "setMode", Some(json!({ "sid": sid, "modeId": mode_id }))).map(|_| ())
    }

    /// MODEL-002: `acp_model`, `acp_effort` and a "Switched to …" notice follow.
    pub fn set_model(&self, sid: &str, model_id: &str) -> Result<(), EngineError> {
        self.call(SM, "setModel", Some(json!({ "sid": sid, "modelId": model_id }))).map(|_| ())
    }

    /// MODEL-004: `acp_effort` and an "Effort set to …" notice follow.
    pub fn set_effort(&self, sid: &str, effort_id: &str) -> Result<(), EngineError> {
        self.call(SM, "setEffort", Some(json!({ "sid": sid, "effortId": effort_id }))).map(|_| ())
    }

    /// SESS-007: rename (locks the title); None for an unknown sid.
    pub fn rename(&self, sid: &str, name: &str) -> Result<Option<SessionMeta>, EngineError> {
        let v = self.call(SM, "rename", Some(json!({ "sid": sid, "name": name })))?;
        if v.is_null() {
            return Ok(None);
        }
        decode(v).map(Some)
    }

    /// SESS-008: a title from the conversation; None without credentials or on failure.
    pub fn regenerate_title(&self, sid: &str) -> Result<Option<SessionMeta>, EngineError> {
        // Asks Claude out of band: allow more than the default call timeout.
        let v = self
            .call_wire_timeout(SM, "regenerateTitle", crate::wire::Wire::from_json(&json!(sid)), std::time::Duration::from_secs(90))?
            .into_json();
        if v.is_null() {
            return Ok(None);
        }
        decode(v).map(Some)
    }

    /// SESS-009: respawn the adapter (the conversation reloads). The caller
    /// must re-subscribe `onSessionEvent` and re-fetch the snapshot.
    pub fn restart(&self, sid: &str) -> Result<bool, EngineError> {
        Ok(self.call(SM, "restart", Some(json!(sid)))?.as_bool().unwrap_or(false))
    }

    /// SESS-001: every project under `~/.claude/projects` on this host.
    pub fn list_projects(&self) -> Result<Vec<ProjectConversations>, EngineError> {
        decode(self.call(SM, "listProjects", None)?)
    }

    pub fn kill(&self, sid: &str) -> Result<bool, EngineError> {
        Ok(self.call(SM, "kill", Some(json!(sid)))?.as_bool().unwrap_or(false))
    }

    /// Full session list on every change.
    pub fn on_did_change_sessions(&self, cb: impl Fn(Vec<SessionMeta>) + Send + Sync + 'static) -> Subscription {
        self.listen(SM, "onDidChangeSessions", None, move |v| {
            if let Ok(list) = serde_json::from_value::<Vec<SessionMeta>>(v) {
                cb(list);
            }
        })
    }

    /// Every event of one session (stored + transient).
    pub fn on_session_event(&self, sid: &str, cb: impl Fn(Value) + Send + Sync + 'static) -> Subscription {
        self.listen(SM, "onSessionEvent", Some(json!(sid)), cb)
    }
}
