//! P3-M1 (SSH-002, D27): who answers ssh's questions during a connect.
//!
//! For each host's connect attempt:
//! - a **password**: first the one typed in the Connect dialog (if any), then
//!   the saved one from the Keychain (if any), then the app asks; a second
//!   question after a saved one means it was wrong, so it is deleted;
//! - a **key passphrase**: the saved one, then the app asks (a key loaded in
//!   ssh-agent is never asked about — ssh uses the agent first);
//! - an **unknown host key**: always the app (its fingerprint, D27); "yes" makes
//!   ssh write it to known_hosts itself; a changed key never gets here (ssh
//!   refuses it);
//! - anything else (a PIN, a one-time code): the app asks.
//!
//! A secret the user typed is saved only after the connect succeeded, and only
//! when they asked to (the Connect dialog's password always, like Electron's
//! saved password). No secret is ever logged.

use crate::askpass::{AskRequest, Handler};
use crate::secrets::SecretStore;
use crate::ssh::Ssh;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use studio_core::ssh::{classify_prompt, secret_account, Prompt};

/// A question for the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiRequest {
    pub host: String,
    pub label: String,
    pub prompt: Prompt,
    /// The previous answer to the same question was refused.
    pub retry: bool,
    /// "Remember in Keychain" may be offered.
    pub can_remember: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiAnswer {
    Cancel,
    /// A host key or yes / no question: yes.
    Yes,
    Text {
        value: String,
        remember: bool,
    },
}

/// Asks the user (blocking until they answer).
pub type Ui = Arc<dyn Fn(UiRequest) -> UiAnswer + Send + Sync>;

#[derive(Default)]
struct Attempt {
    label: String,
    typed: Option<String>,
    typed_used: bool,
    /// Accounts whose saved secret was given.
    stored_used: Vec<String>,
    /// Accounts asked so far (a second time = retry).
    asked: HashMap<String, u32>,
    /// To save once connected.
    save: HashMap<String, String>,
    /// The user cancelled a question: ssh's further ones (it asks for a
    /// password up to three times) are refused without asking again.
    cancelled: bool,
    /// P3-M2: a reconnect nobody started (launch, background retry, a dead
    /// master): saved secrets are given, nothing is asked — a question
    /// refuses and the host shows as lost until the user clicks Reconnect.
    quiet: bool,
}

pub struct Broker {
    store: Option<Arc<dyn SecretStore>>,
    ui: Ui,
    attempts: Mutex<HashMap<String, Attempt>>,
}

impl Broker {
    pub fn new(store: Option<Arc<dyn SecretStore>>, ui: Ui) -> Broker {
        Broker { store, ui, attempts: Mutex::new(HashMap::new()) }
    }

    pub fn store(&self) -> Option<&Arc<dyn SecretStore>> {
        self.store.as_ref()
    }

    /// Before a connect: the dialog's password (if typed).
    pub fn begin(&self, host: &str, label: &str, typed_password: Option<String>) {
        if let Ok(mut m) = self.attempts.lock() {
            m.insert(
                host.to_string(),
                Attempt { label: label.into(), typed: typed_password.filter(|p| !p.is_empty()), ..Default::default() },
            );
        }
    }

    /// Before a connect nobody is waiting for (P3-M2): no questions.
    pub fn begin_quiet(&self, host: &str, label: &str) {
        if let Ok(mut m) = self.attempts.lock() {
            m.insert(host.to_string(), Attempt { label: label.into(), quiet: true, ..Default::default() });
        }
    }

    /// After a connect: on success the secrets to remember are saved.
    /// Returns a note when saving failed.
    pub fn finish(&self, host: &str, ok: bool) -> Option<String> {
        let a = self.attempts.lock().ok()?.remove(host)?;
        if !ok {
            return None;
        }
        let store = self.store.as_ref()?;
        let mut err = None;
        for (account, secret) in a.save {
            if let Err(e) = store.set(&account, &secret) {
                err = Some(e);
            }
        }
        err
    }

    /// The askpass handler's decision for one question.
    pub fn answer(&self, req: &AskRequest) -> Option<String> {
        let prompt = classify_prompt(&req.prompt, req.confirm);
        let account = secret_account(&prompt, &req.host);
        // Decide what to do under the lock; ask the user (slow) outside it.
        let (label, retry, auto, quiet) = {
            let mut m = self.attempts.lock().ok()?;
            let a = m.entry(req.host.clone()).or_insert_with(|| Attempt { label: req.host.clone(), quiet: true, ..Default::default() });
            if a.cancelled {
                return None;
            }
            let key = account.clone().unwrap_or_else(|| format!("{prompt:?}").chars().take(40).collect());
            let n = a.asked.entry(key).or_insert(0);
            *n += 1;
            let retry = *n > 1;
            let mut auto = None;
            if let Some(acct) = &account {
                if retry && a.stored_used.contains(acct) {
                    // The saved one was refused: forget it.
                    if let Some(s) = &self.store {
                        s.delete(acct);
                    }
                    a.save.remove(acct);
                }
                if matches!(prompt, Prompt::Password { .. }) && !a.typed_used {
                    if let Some(t) = a.typed.clone() {
                        a.typed_used = true;
                        a.save.insert(acct.clone(), t.clone());
                        auto = Some(t);
                    }
                }
                if auto.is_none() && !a.stored_used.contains(acct) {
                    if let Some(s) = self.store.as_ref().and_then(|s| s.get(acct)) {
                        a.stored_used.push(acct.clone());
                        auto = Some(s);
                    }
                }
                if retry && auto.is_none() {
                    // A typed password that was refused isn't saved.
                    a.save.remove(acct);
                }
            }
            (a.label.clone(), retry, auto, a.quiet)
        };
        if auto.is_some() {
            return auto;
        }
        if quiet {
            // Nobody is waiting for this connect: refuse instead of asking.
            return None;
        }
        let can_remember = self.store.is_some() && account.is_some();
        let ans = (self.ui)(UiRequest { host: req.host.clone(), label, prompt: prompt.clone(), retry, can_remember });
        match ans {
            UiAnswer::Cancel => {
                if let Ok(mut m) = self.attempts.lock() {
                    if let Some(a) = m.get_mut(&req.host) {
                        a.cancelled = true;
                    }
                }
                None
            }
            UiAnswer::Yes => Some("yes".into()),
            UiAnswer::Text { value, remember } => {
                if let (Some(acct), true) = (&account, remember && can_remember) {
                    if let Ok(mut m) = self.attempts.lock() {
                        if let Some(a) = m.get_mut(&req.host) {
                            a.save.insert(acct.clone(), value.clone());
                        }
                    }
                }
                Some(value)
            }
        }
    }
}

/// The askpass server's handler: the broker's answer, with the host's connect
/// timeout paused while the question is open.
pub fn handler(ssh: Arc<Ssh>, broker: Arc<Broker>) -> Handler {
    Arc::new(move |req: AskRequest| {
        ssh.prompt_open(&req.host, true);
        let r = broker.answer(&req);
        ssh.prompt_open(&req.host, false);
        r
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::MemoryStore;

    fn req(p: &str) -> AskRequest {
        AskRequest { host: "u@h".into(), prompt: p.into(), confirm: false }
    }

    #[test]
    fn typed_then_saved_then_asked() {
        let store = Arc::new(MemoryStore::default());
        let asked = Arc::new(Mutex::new(Vec::<UiRequest>::new()));
        let a2 = asked.clone();
        let b = Broker::new(
            Some(store.clone()),
            Arc::new(move |r: UiRequest| {
                a2.lock().unwrap().push(r);
                UiAnswer::Text { value: "from dialog".into(), remember: true }
            }),
        );
        // 1. The typed password goes first and is saved on success.
        b.begin("u@h", "h", Some("typed".into()));
        assert_eq!(b.answer(&req("u@h's password: ")).as_deref(), Some("typed"));
        assert_eq!(b.finish("u@h", true), None);
        assert_eq!(store.get("password u@h").as_deref(), Some("typed"));
        assert!(asked.lock().unwrap().is_empty());
        // 2. Next time the saved one is used without asking.
        b.begin("u@h", "h", None);
        assert_eq!(b.answer(&req("u@h's password: ")).as_deref(), Some("typed"));
        // 3. ssh asks again: it was wrong → forgotten, the user is asked (retry).
        assert_eq!(b.answer(&req("u@h's password: ")).as_deref(), Some("from dialog"));
        assert_eq!(store.get("password u@h"), None);
        assert!(asked.lock().unwrap()[0].retry);
        b.finish("u@h", true);
        assert_eq!(store.get("password u@h").as_deref(), Some("from dialog"));
        // A failed connect saves nothing.
        store.delete("password u@h");
        b.begin("u@h", "h", Some("bad".into()));
        b.answer(&req("u@h's password: "));
        b.finish("u@h", false);
        assert!(store.is_empty());
    }

    #[test]
    fn host_keys_always_ask_and_cancel_is_none() {
        let b = Broker::new(
            None,
            Arc::new(|r: UiRequest| match r.prompt {
                Prompt::HostKey(_) => UiAnswer::Yes,
                _ => UiAnswer::Cancel,
            }),
        );
        let hk = "The authenticity of host 'h (1.2.3.4)' can't be established.\nED25519 key fingerprint is SHA256:abc.\nAre you sure you want to continue connecting (yes/no/[fingerprint])? ";
        b.begin("u@h", "h", None);
        assert_eq!(b.answer(&req(hk)).as_deref(), Some("yes"));
        assert_eq!(b.answer(&req("Enter passphrase for key '/k': ")), None);
    }

    /// P3-M2: reconnects nobody started (launch, background, a dead master)
    /// use saved secrets but never ask.
    #[test]
    fn quiet_attempts_never_ask() {
        let store = Arc::new(MemoryStore::default());
        let asked = Arc::new(Mutex::new(0));
        let a2 = asked.clone();
        let b = Broker::new(
            Some(store.clone()),
            Arc::new(move |_r: UiRequest| {
                *a2.lock().unwrap() += 1;
                UiAnswer::Yes
            }),
        );
        let hk = "The authenticity of host 'h (1.2.3.4)' can't be established.\nED25519 key fingerprint is SHA256:abc.\nAre you sure you want to continue connecting (yes/no/[fingerprint])? ";
        b.begin_quiet("u@h", "h");
        assert_eq!(b.answer(&req(hk)), None, "an unknown host key is refused, not asked");
        assert_eq!(b.answer(&req("u@h's password: ")), None);
        // Without any begin (ssh reconnecting on its own) it is quiet too.
        b.finish("u@h", false);
        assert_eq!(b.answer(&req("u@h's password: ")), None);
        assert_eq!(*asked.lock().unwrap(), 0);
        // A saved secret is still given.
        store.set("password u@h", "kept").unwrap();
        b.begin_quiet("u@h", "h");
        assert_eq!(b.answer(&req("u@h's password: ")).as_deref(), Some("kept"));
    }
}
