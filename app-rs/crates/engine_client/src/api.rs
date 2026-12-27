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

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionMeta {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub title_locked: Option<bool>,
    pub cwd: String,
    pub status: String,
    #[serde(default)]
    pub claude_status: Option<String>,
    #[serde(default)]
    pub acp_session_id: Option<String>,
    pub created_at: String,
    #[serde(default)]
    pub last_attached_at: Option<String>,
    #[serde(default)]
    pub agent_id: Option<String>,
    #[serde(default)]
    pub agent_task: Option<String>,
}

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
    #[serde(default)]
    pub home: String,
    #[serde(default)]
    pub allowed_folders: Vec<String>,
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

    /// None for an unknown sid. Resumes a suspended session.
    pub fn snapshot(&self, sid: &str) -> Result<Option<Snapshot>, EngineError> {
        let v = self.call(SM, "snapshot", Some(json!(sid)))?;
        if v.is_null() {
            return Ok(None);
        }
        decode(v).map(Some)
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
