//! Characters: a named persona (name, role, animal face) assigned to sessions
//! (port of `characters-store.ts`, `characters/animals.ts`,
//! `characters/display-title.ts`; fixtures `characters.json`,
//! `display-title.json`; CHAR-001, CHAR-005…CHAR-007).
//!
//! Stored in the same JSON shape the Electron store persists
//! (`agent-studio.characters`: `{ state: { characters, assignments }, version: 3 }`),
//! so the Electron data can be imported as is (PLAN §2.4) and older versions
//! migrate exactly as there.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// The 54 animal faces, in the sheet's order (`ANIMALS`).
pub const ANIMALS: [&str; 54] = [
    "horse",
    "cow",
    "duck",
    "chicken",
    "hippo",
    "bear",
    "alpaca",
    "frog",
    "lion",
    "chick",
    "fox",
    "raccoon",
    "sheep",
    "zebra",
    "hamster",
    "pig",
    "penguin",
    "polar-bear",
    "giraffe",
    "rhino",
    "meerkat",
    "yak",
    "monkey",
    "llama",
    "bat",
    "eagle",
    "panda",
    "capybara",
    "bison",
    "beaver",
    "squirrel",
    "otter",
    "sunflower-lion",
    "parrot",
    "red-squirrel",
    "elephant",
    "deer",
    "moose",
    "koala",
    "fennec",
    "leopard",
    "owl",
    "serval",
    "sloth",
    "turkey",
    "crocodile",
    "turtle",
    "alligator",
    "rabbit",
    "mouse",
    "mandrill",
    "orangutan",
    "ostrich",
    "peacock",
];

/// The generic character's face (CHAR-005).
pub const GENERIC_LOOK: &str = "owl";
pub const GENERIC_ID: &str = "generic";

pub fn is_animal(v: &str) -> bool {
    ANIMALS.contains(&v)
}

/// `animalLabel`: "polar-bear" → "Polar bear".
pub fn animal_label(a: &str) -> String {
    let s = a.replace('-', " ");
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// FNV-1a over UTF-16 code units (`hash` in animals.ts).
fn fnv1a_utf16(s: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for u in s.encode_utf16() {
        h = (h ^ u32::from(u)).wrapping_mul(0x0100_0193);
    }
    h
}

/// JS `String(v)` for JSON values.
fn js_string(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => match n.as_f64() {
            Some(f) if f.fract() == 0.0 && f.abs() < 1e21 => format!("{}", f as i64),
            _ => n.to_string(),
        },
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(|x| if x.is_null() { String::new() } else { js_string(x) }).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

/// `toAnimal`: any stored look as an animal. An animal id as is; a 3D look
/// `{body, head}` (characters saved before the animals) and anything else map
/// deterministically, so a character keeps its face on every machine.
pub fn to_animal(look: &Value) -> &'static str {
    if let Some(a) = look.as_str().and_then(|s| ANIMALS.iter().find(|x| **x == s)) {
        return a;
    }
    let key = match look.as_object() {
        Some(o) if o.contains_key("body") && o.contains_key("head") => format!("{}|{}", js_string(&o["body"]), js_string(&o["head"])),
        _ => serde_json::to_string(look).unwrap_or_default(),
    };
    ANIMALS[(fnv1a_utf16(&key) % ANIMALS.len() as u32) as usize]
}

/// The agent a character is the face of (`{ id, host }`, host None = local).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRef {
    pub id: String,
    #[serde(default)]
    pub host: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Character {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub role: String,
    #[serde(default = "generic_look")]
    pub look: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentRef>,
    /// Fields this version doesn't know, kept on save.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn generic_look() -> String {
    GENERIC_LOOK.into()
}

impl Character {
    /// `GENERIC_CHARACTER`: shown for every session without one.
    pub fn generic() -> Character {
        Character { id: GENERIC_ID.into(), look: GENERIC_LOOK.into(), ..Default::default() }
    }

    pub fn is_generic(&self) -> bool {
        self.id == GENERIC_ID
    }

    /// The trimmed name ("" for the generic character).
    pub fn named(&self) -> &str {
        self.name.trim()
    }

    /// `characterLabel`.
    pub fn label(&self) -> String {
        let n = self.name.trim();
        if !n.is_empty() {
            n.to_string()
        } else if self.is_generic() {
            "Generic".into()
        } else {
            "Unnamed".into()
        }
    }

    /// `characterTitle` (CharacterAvatar.tsx): the avatar's tooltip.
    pub fn title(&self) -> String {
        if self.is_generic() {
            return "No character assigned".into();
        }
        let role = self.role.trim();
        if role.is_empty() {
            self.label()
        } else {
            format!("{} · {role}", self.label())
        }
    }

    /// The face to draw: the look if it's an animal, else its mapping.
    pub fn animal(&self) -> &'static str {
        to_animal(&Value::String(self.look.clone()))
    }
}

/// The characters store (`useCharactersStore`): characters + session → character id.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CharacterStore {
    pub characters: Vec<Character>,
    pub assignments: BTreeMap<String, String>,
}

pub const STORE_VERSION: u64 = 3;

impl CharacterStore {
    /// Load the persisted JSON (`{ state, version }`) through the store's
    /// migrations: before v3, an old accent colour is dropped and every look is
    /// mapped to an animal. Anything unreadable → an empty store.
    pub fn from_json(text: &str) -> CharacterStore {
        let Ok(v) = serde_json::from_str::<Value>(text) else { return CharacterStore::default() };
        Self::from_value(&v)
    }

    pub fn from_value(v: &Value) -> CharacterStore {
        let version = v.get("version").and_then(Value::as_u64).unwrap_or(0);
        let state = v.get("state").cloned().unwrap_or(Value::Null);
        let mut chars: Vec<Value> = state.get("characters").and_then(Value::as_array).cloned().unwrap_or_default();
        if version < STORE_VERSION {
            for c in &mut chars {
                if let Some(o) = c.as_object_mut() {
                    o.remove("accent");
                    let look = o.get("look").cloned().unwrap_or(Value::Null);
                    o.insert("look".into(), Value::String(to_animal(&look).into()));
                }
            }
        }
        let characters = chars
            .into_iter()
            .filter_map(|c| {
                // A non-string look in a v3 store: map it rather than drop the character.
                let mut c = c;
                if let Some(o) = c.as_object_mut() {
                    if !o.get("look").is_some_and(Value::is_string) {
                        let look = o.get("look").cloned().unwrap_or(Value::Null);
                        o.insert("look".into(), Value::String(to_animal(&look).into()));
                    }
                }
                serde_json::from_value::<Character>(c).ok()
            })
            .collect();
        let assignments = state
            .get("assignments")
            .and_then(Value::as_object)
            .map(|o| o.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect())
            .unwrap_or_default();
        CharacterStore { characters, assignments }
    }

    /// The persisted shape (what the Electron store writes).
    pub fn to_value(&self) -> Value {
        json!({ "state": { "characters": self.characters, "assignments": self.assignments }, "version": STORE_VERSION })
    }

    pub fn to_json(&self) -> String {
        self.to_value().to_string()
    }

    pub fn get(&self, id: &str) -> Option<&Character> {
        self.characters.iter().find(|c| c.id == id)
    }

    /// `useSessionCharacter`: the assigned character, or the generic one.
    pub fn session_character(&self, sid: &str) -> Character {
        self.assignments.get(sid).and_then(|id| self.get(id)).cloned().unwrap_or_else(Character::generic)
    }

    /// `assign`: None reverts the session to the generic character.
    pub fn assign(&mut self, sid: &str, character: Option<&str>) {
        match character {
            Some(c) => {
                self.assignments.insert(sid.to_string(), c.to_string());
            }
            None => {
                self.assignments.remove(sid);
            }
        }
    }

    /// `pruneAssignments`: drop assignments of sessions that are gone. True when changed.
    pub fn prune_assignments(&mut self, live: &std::collections::HashSet<String>) -> bool {
        let n = self.assignments.len();
        self.assignments.retain(|sid, _| live.contains(sid));
        n != self.assignments.len()
    }

    /// `addCharacter`: appends `c` (the caller gives it a fresh id, see
    /// [`new_character_id`], and a look, see [`random_look`]); returns its id.
    pub fn add_character(&mut self, c: Character) -> String {
        let id = c.id.clone();
        self.characters.push(c);
        id
    }

    /// `updateCharacter` with the fields the dialogs edit (None = unchanged).
    pub fn update_character(&mut self, id: &str, name: Option<&str>, role: Option<&str>, look: Option<&str>) -> bool {
        let Some(c) = self.characters.iter_mut().find(|c| c.id == id) else { return false };
        if let Some(n) = name {
            c.name = n.to_string();
        }
        if let Some(r) = role {
            c.role = r.to_string();
        }
        if let Some(l) = look {
            c.look = l.to_string();
        }
        true
    }

    /// `removeCharacter`: drops it and unassigns it everywhere (those sessions
    /// show the generic character again).
    pub fn remove_character(&mut self, id: &str) {
        self.characters.retain(|c| c.id != id);
        self.assignments.retain(|_, cid| cid != id);
    }

    /// CharactersDialog "Duplicate": everything but the id, named
    /// "<name> 2" (or nameless). Returns the copy's id.
    pub fn duplicate(&mut self, id: &str, new_id: String) -> Option<String> {
        let src = self.get(id)?.clone();
        let name = if src.name.is_empty() { String::new() } else { format!("{} 2", src.name) };
        Some(self.add_character(Character { id: new_id, name, ..src }))
    }

    /// DeleteAgentDialog `forget()`: every character that is the agent's face
    /// (by agent id and host) leaves the team. Returns how many went.
    pub fn remove_agent(&mut self, agent_id: &str, host: Option<&str>) -> usize {
        let ids: Vec<String> = self
            .characters
            .iter()
            .filter(|c| c.agent.as_ref().is_some_and(|a| a.id == agent_id && a.host.as_deref() == host))
            .map(|c| c.id.clone())
            .collect();
        for id in &ids {
            self.remove_character(id);
        }
        ids.len()
    }

    /// Sessions assigned to `id` (the Characters dialog's count badge).
    pub fn assigned_count(&self, id: &str) -> usize {
        self.assignments.values().filter(|c| *c == id).count()
    }

    /// `adoptAgentSessions`: an agent's session without a character (its task
    /// sessions, or a front chat it started itself) gets the agent's character,
    /// matched by agent id and host. `(sid, agentId, host)`. True when changed.
    pub fn adopt_agent_sessions<'a>(&mut self, sessions: impl IntoIterator<Item = (&'a str, Option<&'a str>, Option<&'a str>)>) -> bool {
        let mut changed = false;
        for (sid, agent, host) in sessions {
            let Some(agent) = agent.filter(|a| !a.is_empty()) else { continue };
            if self.assignments.contains_key(sid) {
                continue;
            }
            let found = self
                .characters
                .iter()
                .find(|c| c.agent.as_ref().is_some_and(|a| a.id == agent && a.host.as_deref() == host))
                .map(|c| c.id.clone());
            if let Some(cid) = found {
                self.assignments.insert(sid.to_string(), cid);
                changed = true;
            }
        }
        changed
    }
}

/// `randomLook`: an animal other than the generic owl, from a random number.
pub fn random_look(r: u64) -> &'static str {
    let choices: Vec<&'static str> = ANIMALS.iter().copied().filter(|a| *a != GENERIC_LOOK).collect();
    choices[(r % choices.len() as u64) as usize]
}

/// A fresh character id in the TS shape (`char-<ms base 36>-<5 base-36 chars>`).
pub fn new_character_id(now_ms: u64, r: u64) -> String {
    fn b36(mut n: u64) -> String {
        const D: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
        let mut s = Vec::new();
        loop {
            s.push(D[(n % 36) as usize]);
            n /= 36;
            if n == 0 {
                break;
            }
        }
        s.reverse();
        String::from_utf8(s).unwrap_or_default()
    }
    let tail = b36(r % 60_466_176); // 36^5
    format!("char-{}-{:0>5}", b36(now_ms), tail)
}

/// An agent as the roster needs it (from `listAgents`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentFace<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub role: &'a str,
    pub host: Option<&'a str>,
}

/// Interim (P2-M1, until the Electron data is imported — PLAN D10): every
/// agent the engine lists that no character points at gets a character for
/// this run only, named after the agent, with a face derived from its id
/// (FNV-1a, never the generic owl), so the Team section lists it and its
/// sessions nest under it. Not saved; ids are `agent:<host>:<id>`.
pub fn interim_agent_characters(store: &CharacterStore, agents: &[AgentFace]) -> Vec<Character> {
    agents
        .iter()
        .filter(|a| !store.characters.iter().any(|c| c.agent.as_ref().is_some_and(|r| r.id == a.id && r.host.as_deref() == a.host)))
        .map(|a| {
            let mut look = to_animal(&Value::String(format!("agent:{}", a.id)));
            if look == GENERIC_LOOK {
                look = ANIMALS[(fnv1a_utf16(a.id) % ANIMALS.len() as u32) as usize];
                if look == GENERIC_LOOK {
                    look = "fox";
                }
            }
            Character {
                id: format!("agent:{}:{}", a.host.unwrap_or(""), a.id),
                name: a.name.to_string(),
                role: a.role.to_string(),
                look: look.into(),
                agent: Some(AgentRef { id: a.id.to_string(), host: a.host.map(str::to_string) }),
                extra: Map::new(),
            }
        })
        .collect()
}

/// `displayTitle`: how a session title shows next to its character's name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DisplayTitle {
    /// The name to show before the title ("" when not shown).
    pub name: String,
    pub title: String,
    /// Where the shown title starts in the full one, in UTF-16 units (as JS).
    pub offset: usize,
}

/// `displayTitle(c, title)`: a title that is just the name shows once (name
/// ""); one starting with the name and a separator (" · ", " - ", " – ",
/// " — ", ": ") loses that prefix; anything else shows in full.
pub fn display_title(name: &str, title: &str) -> DisplayTitle {
    let name = name.trim();
    let whole = || DisplayTitle { name: String::new(), title: title.to_string(), offset: 0 };
    if name.is_empty() {
        return whole();
    }
    let norm = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    if norm(title) == norm(name) {
        return whole();
    }
    match strip_name_prefix(name, title) {
        Some(at) => DisplayTitle { name: name.to_string(), title: title[at..].to_string(), offset: title[..at].encode_utf16().count() },
        None => DisplayTitle { name: name.to_string(), title: title.to_string(), offset: 0 },
    }
}

/// The byte length of `^\s*<words joined by \s+>(?:\s+[·\-–—]\s+|\s*:\s+)(?=\S)`
/// (case-insensitive) at the start of `title`, if it matches.
fn strip_name_prefix(name: &str, title: &str) -> Option<usize> {
    let chars: Vec<(usize, char)> = title.char_indices().collect();
    let mut i = 0;
    let ws = |i: &mut usize| -> usize {
        let start = *i;
        while *i < chars.len() && chars[*i].1.is_whitespace() {
            *i += 1;
        }
        *i - start
    };
    ws(&mut i);
    for (n, word) in name.split_whitespace().enumerate() {
        if n > 0 && ws(&mut i) == 0 {
            return None;
        }
        for wc in word.chars() {
            let tc = chars.get(i)?.1;
            if !tc.to_lowercase().eq(wc.to_lowercase()) {
                return None;
            }
            i += 1;
        }
    }
    let save = i;
    // \s+[·\-–—]\s+
    let sep = |i: &mut usize| -> bool {
        if ws(i) == 0 {
            return false;
        }
        if !chars.get(*i).is_some_and(|c| matches!(c.1, '·' | '-' | '–' | '—')) {
            return false;
        }
        *i += 1;
        ws(i) > 0
    };
    let colon = |i: &mut usize| -> bool {
        ws(i);
        if chars.get(*i).map(|c| c.1) != Some(':') {
            return false;
        }
        *i += 1;
        ws(i) > 0
    };
    let mut j = save;
    let ok = sep(&mut j) || {
        j = save;
        colon(&mut j)
    };
    if !ok || !chars.get(j).is_some_and(|c| !c.1.is_whitespace()) {
        return None;
    }
    Some(chars[j].0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        assert_eq!(animal_label("polar-bear"), "Polar bear");
        assert_eq!(Character::generic().title(), "No character assigned");
        assert_eq!(ANIMALS.len(), 54);
    }

    #[test]
    fn interim_faces_skip_known_agents_and_the_owl() {
        let mut store = CharacterStore::default();
        store.characters.push(Character {
            id: "c1".into(),
            name: "Mia".into(),
            look: "fox".into(),
            agent: Some(AgentRef { id: "mia".into(), host: None }),
            ..Default::default()
        });
        let agents: Vec<AgentFace> = (0..200)
            .map(|i| Box::leak(format!("a{i}").into_boxed_str()) as &str)
            .map(|id| AgentFace { id, name: "X", role: "", host: None })
            .chain([AgentFace { id: "mia", name: "Mia", role: "", host: None }])
            .collect();
        let got = interim_agent_characters(&store, &agents);
        assert_eq!(got.len(), 200);
        assert!(got.iter().all(|c| c.look != GENERIC_LOOK && is_animal(&c.look)));
        // Stable: the same agent gets the same face every run.
        assert_eq!(interim_agent_characters(&store, &agents), got);
    }

    #[test]
    fn random_looks_never_the_owl_and_ids_are_ts_shaped() {
        assert!((0..500u64).all(|r| random_look(r.wrapping_mul(2_654_435_761)) != GENERIC_LOOK));
        assert_eq!((0..53u64).map(random_look).collect::<std::collections::HashSet<_>>().len(), 53);
        let id = new_character_id(1_766_880_000_000, 7);
        assert!(id.starts_with("char-") && id.ends_with("-00007"), "{id}");
    }

    #[test]
    fn display_title_edges() {
        assert_eq!(display_title("Mia", "Mia · ").title, "Mia · ");
        assert_eq!(display_title("Mia", "Mia  ·  x").title, "x");
        assert_eq!(display_title("Mia", "MIA: done").title, "done");
        assert_eq!(display_title("Tiếng", "tiếng — việt").title, "việt");
        assert_eq!(display_title("Mia", "Mia·x").name, "Mia");
        assert_eq!(display_title("Mia", "Mia·x").title, "Mia·x");
    }
}
