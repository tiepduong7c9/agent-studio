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

/// `AcpUsageDetail` (`getUsage`) lives in `studio_core::accounts`.
pub use studio_core::accounts::UsageDetail;
/// `AgentInfo` / `ClaudeAccount` live in `studio_core::agents` (the dialogs' logic reads them).
pub use studio_core::agents::{AgentEdit, AgentInfo, ClaudeAccount};

/// The transfer calls' reply types live in `studio_core::transfer`.
pub use studio_core::transfer::{ExportResult, ImportOptions, ImportPreview};

/// Export / inspect / import walk a whole agent home (tar, gzip, git).
pub const TRANSFER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

/// `createAgent`'s reply.
#[derive(Clone, Debug, Deserialize)]
pub struct CreatedAgent {
    pub agent: AgentInfo,
    pub session: SessionMeta,
}

/// `updateAgent`'s reply: the agent as saved and its live idle sessions,
/// which the client restarts so they pick the settings up.
#[derive(Clone, Debug, Deserialize)]
pub struct UpdatedAgent {
    pub agent: AgentInfo,
    #[serde(default)]
    pub restart: Vec<String>,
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

    /// AGENT-001 with its settings (AGENT-002/003, ACCT-001). An empty role
    /// is left out. Errors: `An agent needs a name.`, folder errors as `update_agent`.
    pub fn create_agent_with(&self, name: &str, role: &str, settings: &AgentEdit) -> Result<CreatedAgent, EngineError> {
        let mut arg = json!({
            "name": name,
            "allowedFolders": settings.folders,
            "allowGh": settings.allow_gh,
            "accountId": settings.account_id,
        });
        if !role.is_empty() {
            arg["role"] = json!(role);
        }
        decode(self.call(SM, "createAgent", Some(arg))?)
    }

    /// AGENT-004: save an agent's settings. The caller restarts the returned
    /// sessions. Errors: `<dir> is not a folder on this host.`, `<dir> is too
    /// broad: pick a project folder.`, `That Claude account no longer exists.`,
    /// `Unknown agent <id>`.
    pub fn update_agent(&self, id: &str, settings: &AgentEdit) -> Result<UpdatedAgent, EngineError> {
        let arg = json!({
            "id": id,
            "settings": { "allowedFolders": settings.folders, "allowGh": settings.allow_gh, "accountId": settings.account_id },
        });
        decode(self.call(SM, "updateAgent", Some(arg))?)
    }

    /// AGENT-005: stops its sessions and moves its home to `agents/.trash`;
    /// false for an unknown id.
    pub fn delete_agent(&self, id: &str) -> Result<bool, EngineError> {
        Ok(self.call(SM, "deleteAgent", Some(json!(id)))?.as_bool().unwrap_or(false))
    }

    // ── moving agents (AGENT-008…010, ENGINE-PROTOCOL §3.3) ─────────────────
    // Older engines answer "unknown command" (`transfer::transfer_error`).

    /// AGENT-008: the agent's host writes its archive to a transfer file; read
    /// it with `read_transfer`, then `close_transfer`. Refused while the agent
    /// is busy. Commits the home first when history is included, so it may
    /// take a while for a big home.
    pub fn export_agent(
        &self,
        id: &str,
        include_history: bool,
        source_label: Option<&str>,
        app: Option<&Value>,
    ) -> Result<ExportResult, EngineError> {
        let arg = json!({ "id": id, "options": { "includeHistory": include_history, "sourceLabel": source_label, "app": app } });
        decode(self.call_wire_timeout(SM, "exportAgent", crate::wire::Wire::from_json(&arg), TRANSFER_TIMEOUT)?.into_json())
    }

    /// Up to `length` bytes (the engine caps it at 4 MB) from `offset`,
    /// base64; '' at the end.
    pub fn read_transfer(&self, token: &str, offset: u64, length: usize) -> Result<String, EngineError> {
        decode(self.call(SM, "readTransfer", Some(json!({ "token": token, "offset": offset, "length": length })))?)
    }

    /// Deletes the transfer file; false if it was already gone.
    pub fn close_transfer(&self, token: &str) -> Result<bool, EngineError> {
        Ok(self.call(SM, "closeTransfer", Some(json!(token)))?.as_bool().unwrap_or(false))
    }

    /// AGENT-009: an empty transfer file to write an archive into.
    pub fn begin_import(&self) -> Result<String, EngineError> {
        decode(self.call(SM, "beginImport", None)?)
    }

    /// Appends base64 `data`; returns the size so far (refused past 512 MB).
    pub fn write_import(&self, token: &str, data: &str) -> Result<u64, EngineError> {
        decode(self.call(SM, "writeImport", Some(json!({ "token": token, "data": data })))?)
    }

    /// Checks the archive and previews importing it on this host.
    pub fn inspect_import(&self, token: &str) -> Result<ImportPreview, EngineError> {
        decode(self.call_wire_timeout(SM, "inspectImport", crate::wire::Wire::from_json(&json!(token)), TRANSFER_TIMEOUT)?.into_json())
    }

    /// A new agent from the archive (new id, never overwrites; no front chat yet).
    pub fn import_agent(&self, token: &str, options: &ImportOptions) -> Result<AgentInfo, EngineError> {
        let arg = json!({ "token": token, "options": options });
        decode(self.call_wire_timeout(SM, "importAgent", crate::wire::Wire::from_json(&arg), TRANSFER_TIMEOUT)?.into_json())
    }

    /// ACCT-001: the Claude accounts on this host (older engines: an error → treat as none).
    pub fn list_accounts(&self) -> Result<Vec<ClaudeAccount>, EngineError> {
        decode(self.call(SM, "listAccounts", None)?)
    }

    /// ACCT-002: a new Claude account on this host (not signed in yet).
    /// `An account needs a name.`; older engines: `Unknown command`.
    pub fn create_account(&self, name: &str) -> Result<ClaudeAccount, EngineError> {
        decode(self.call(SM, "createAccount", Some(json!(name)))?)
    }

    /// ACCT-003: the shell command that signs an account in with Claude's own
    /// login (`CLAUDE_CONFIG_DIR='<dir>' '<claude>' auth login --claudeai`).
    /// `Unknown account <id>`.
    pub fn account_login_command(&self, id: &str) -> Result<String, EngineError> {
        decode(self.call(SM, "accountLoginCommand", Some(json!(id)))?)
    }

    /// ACCT-004…006: account + subscription usage of one of this host's Claude
    /// logins (None = the host user's own). Nulls without credentials or when
    /// the endpoint can't be reached. Can take a few seconds (it runs
    /// `claude auth status` and an https request on the host).
    pub fn get_usage(&self, account_id: Option<&str>) -> Result<UsageDetail, EngineError> {
        let arg = account_id.map(|a| json!(a));
        let v = self.call_wire_timeout(
            SM,
            "getUsage",
            arg.as_ref().map(crate::wire::Wire::from_json).unwrap_or(crate::wire::Wire::Undefined),
            std::time::Duration::from_secs(45),
        )?;
        decode(v.into_json())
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

    /// SESS-010: make `sid` the one controller session (None clears it).
    /// Returns the ids whose role changed; the caller restarts the live ones.
    /// `Unknown session <sid>` for an unknown id.
    pub fn set_controller(&self, sid: Option<&str>) -> Result<Vec<String>, EngineError> {
        decode(self.call(SM, "setController", Some(sid.map_or(Value::Null, |s| json!(s))))?)
    }

    /// STUDIO-001: claim a relayed request; only the first caller gets true.
    pub fn studio_claim(&self, id: &str) -> Result<bool, EngineError> {
        Ok(self.call(SM, "studioClaim", Some(json!(id)))?.as_bool().unwrap_or(false))
    }

    /// STUDIO-001: answer a claimed request (unknown ids are ignored).
    pub fn studio_respond(&self, id: &str, result: &crate::studio::StudioResult) -> Result<(), EngineError> {
        self.call(SM, "studioRespond", Some(json!({ "id": id, "result": result }))).map(|_| ())
    }

    /// What the controller's MCP server calls (tests stand in for it):
    /// resolves when an app answers.
    pub fn studio_request(
        &self,
        caller_sid: &str,
        tool: &str,
        args: Value,
        timeout: std::time::Duration,
    ) -> Result<crate::studio::StudioResult, EngineError> {
        let arg = crate::wire::Wire::from_json(&json!({ "callerSid": caller_sid, "tool": tool, "args": args }));
        decode(self.call_wire_timeout(SM, "studioRequest", arg, timeout)?.into_json())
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
