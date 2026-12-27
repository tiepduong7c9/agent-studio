//! Mode / model / effort pickers (MODEL-001…MODEL-005): the state the
//! composer toolbar reads and what each picker shows. Port of the store's
//! `acp_mode` / `acp_model` / `acp_effort` handling and `set*Local`
//! (`acp/store.ts`) and of `AcpThread.tsx`'s inline toolbar logic
//! (`isLegacyModel`, `ModelMenu`, `ModeMenu`, `EffortMenu`). Shared fixture:
//! `pickers.json`.

use crate::thread::model_label;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One choice of a picker (`{id, name, description?}`).
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Choice {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModeState {
    pub current_mode_id: String,
    #[serde(default)]
    pub available_modes: Vec<Choice>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModelState {
    pub current_model_id: String,
    #[serde(default)]
    pub available_models: Vec<Choice>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EffortState {
    pub current_effort_id: String,
    #[serde(default)]
    pub available_efforts: Vec<Choice>,
}

/// What the toolbar knows about the session's pickers (the store's fields).
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PickerState {
    pub mode_state: Option<ModeState>,
    pub model: Option<String>,
    pub model_state: Option<ModelState>,
    /// None also when the model has no effort levels (MODEL-004 hides it).
    pub effort_state: Option<EffortState>,
    pub pending_model_id: Option<String>,
    pub pending_effort_id: Option<String>,
}

fn parse<T: for<'de> Deserialize<'de>>(v: Option<&Value>) -> Option<T> {
    v.filter(|v| !v.is_null()).and_then(|v| serde_json::from_value(v.clone()).ok())
}

impl PickerState {
    /// `setHistory`: the snapshot's picker fields replace everything.
    pub fn from_snapshot(snap: &Value) -> Self {
        PickerState {
            mode_state: parse(snap.get("modeState")),
            model: snap.get("model").and_then(Value::as_str).map(str::to_string),
            model_state: parse(snap.get("modelState")),
            effort_state: parse(snap.get("effortState")),
            pending_model_id: None,
            pending_effort_id: None,
        }
    }

    /// `reduceEvent` for the picker events. Returns true if it was one of them.
    pub fn apply_event(&mut self, e: &Value) -> bool {
        match e.get("type").and_then(Value::as_str) {
            Some("acp_mode") => self.mode_state = parse(e.get("modeState")),
            Some("acp_model") => {
                self.model = e.get("model").and_then(Value::as_str).map(str::to_string);
                // `event.modelState ?? prev.modelState ?? null`
                if let Some(ms) = parse(e.get("modelState")) {
                    self.model_state = Some(ms);
                }
                self.pending_model_id = None;
            }
            Some("acp_effort") => {
                self.effort_state = parse(e.get("effortState"));
                self.pending_effort_id = None;
            }
            // A new conversation forgets the model label (the store's acp_reset).
            Some("acp_reset") => {
                self.model = None;
                return false;
            }
            _ => return false,
        }
        true
    }

    /// `setModeLocal`: optimistic (only with a mode state).
    pub fn set_mode_local(&mut self, id: &str) {
        if let Some(m) = self.mode_state.as_mut() {
            m.current_mode_id = id.to_string();
        }
    }

    /// `setModelLocal`: the label waits for the engine's `acp_model`.
    pub fn set_model_local(&mut self, id: &str) {
        self.pending_model_id = Some(id.to_string());
    }

    pub fn set_effort_local(&mut self, id: &str) {
        self.pending_effort_id = Some(id.to_string());
    }

    pub fn toolbar(&self) -> Toolbar {
        toolbar(self.mode_state.as_ref(), self.model_state.as_ref(), self.effort_state.as_ref(), self.model.as_deref())
    }
}

/// A version-pinned family id (`claude-opus-4-6…`, not `…[1m]`) goes under
/// "More models" (MODEL-002).
pub fn is_legacy_model(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    if lower.ends_with("[1m]") {
        return false;
    }
    ["claude-opus-", "claude-sonnet-", "claude-haiku-"]
        .iter()
        .any(|p| lower.strip_prefix(p).is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit())))
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct MenuRow {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub checked: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Picker {
    pub label: String,
    /// The menu's heading.
    pub title: &'static str,
    pub items: Vec<MenuRow>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ModelPicker {
    Menu {
        label: String,
        title: &'static str,
        items: Vec<MenuRow>,
        /// Ids shown at the top level, in order.
        primary: Vec<String>,
        /// Ids under "More models".
        legacy: Vec<String>,
        /// "More models" starts open (the current model is in it).
        start_open: bool,
    },
    /// MODEL-003: a model id but no list.
    Pill { label: String },
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Toolbar {
    /// MODEL-005: dimmed "Mode" / "Model" placeholders until anything is known.
    pub placeholders: bool,
    pub mode: Option<Picker>,
    pub model: Option<ModelPicker>,
    pub effort: Option<Picker>,
}

fn rows(list: &[Choice], current: &str) -> Vec<MenuRow> {
    list.iter()
        .map(|c| MenuRow {
            id: c.id.clone(),
            name: c.name.clone(),
            description: c.description.clone().filter(|d| !d.is_empty()),
            checked: c.id == current,
        })
        .collect()
}

fn name_of<'a>(list: &'a [Choice], id: &str) -> Option<&'a str> {
    list.iter().find(|c| c.id == id).map(|c| c.name.as_str())
}

pub fn toolbar(mode: Option<&ModeState>, model_state: Option<&ModelState>, effort: Option<&EffortState>, model: Option<&str>) -> Toolbar {
    let label = model_label(model);
    let mode_picker = mode.map(|m| Picker {
        label: name_of(&m.available_modes, &m.current_mode_id).unwrap_or(&m.current_mode_id).to_string(),
        title: "Permission mode",
        items: rows(&m.available_modes, &m.current_mode_id),
    });
    let model_picker = match model_state {
        Some(ms) if !ms.available_models.is_empty() => {
            let (legacy, primary): (Vec<&Choice>, Vec<&Choice>) = ms.available_models.iter().partition(|c| is_legacy_model(&c.id));
            Some(ModelPicker::Menu {
                label: name_of(&ms.available_models, &ms.current_model_id)
                    .map(str::to_string)
                    .or_else(|| label.clone())
                    .unwrap_or_else(|| "Model".into()),
                title: "Model",
                items: rows(&ms.available_models, &ms.current_model_id),
                start_open: legacy.iter().any(|c| c.id == ms.current_model_id),
                primary: primary.iter().map(|c| c.id.clone()).collect(),
                legacy: legacy.iter().map(|c| c.id.clone()).collect(),
            })
        }
        _ => label.clone().map(|label| ModelPicker::Pill { label }),
    };
    let effort_picker = effort.filter(|e| !e.available_efforts.is_empty()).map(|e| Picker {
        label: name_of(&e.available_efforts, &e.current_effort_id).unwrap_or("Effort").to_string(),
        title: "Thinking effort",
        items: rows(&e.available_efforts, &e.current_effort_id),
    });
    Toolbar {
        placeholders: mode.is_none() && model_state.is_none() && label.is_none(),
        mode: mode_picker,
        model: model_picker,
        effort: effort_picker,
    }
}
