//! P3-M1 (D27): where SSH passwords and key passphrases are remembered.
//!
//! macOS: the login Keychain through the system `security` tool — a generic
//! password per secret under the service "Agent Studio SSH". The secret is
//! written through `security -i`'s stdin, never on a command line (`ps` would
//! show it), and read back from `find-generic-password -g`. Linux keeps
//! nothing until P3-M6 (`secret-tool`). The sandbox and the tests use
//! [`MemoryStore`] (or a throw-away keychain file), never the login Keychain.

use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use studio_core::ssh::{parse_security_password, security_add_line, KEYCHAIN_SERVICE};

pub trait SecretStore: Send + Sync {
    fn get(&self, account: &str) -> Option<String>;
    fn set(&self, account: &str, secret: &str) -> Result<(), String>;
    fn delete(&self, account: &str);
    /// How the UI names it ("Keychain").
    fn label(&self) -> &'static str;
}

/// The macOS Keychain (`keychain`: a keychain file; None = the default search
/// list, i.e. the login keychain).
pub struct Keychain {
    pub keychain: Option<PathBuf>,
    pub service: String,
}

impl Keychain {
    pub fn login() -> Keychain {
        Keychain { keychain: None, service: KEYCHAIN_SERVICE.into() }
    }

    pub fn file(path: PathBuf) -> Keychain {
        Keychain { keychain: Some(path), service: KEYCHAIN_SERVICE.into() }
    }

    fn tool() -> Command {
        Command::new("/usr/bin/security")
    }
}

impl SecretStore for Keychain {
    fn get(&self, account: &str) -> Option<String> {
        let mut c = Self::tool();
        c.args(["find-generic-password", "-a", account, "-s", &self.service, "-g"]);
        if let Some(k) = &self.keychain {
            c.arg(k);
        }
        let out = c.stdin(Stdio::null()).output().ok()?;
        if !out.status.success() {
            return None;
        }
        // -g prints the password on stderr.
        parse_security_password(&String::from_utf8_lossy(&out.stderr))
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        let k = self.keychain.as_ref().map(|p| p.to_string_lossy().into_owned());
        let line = security_add_line(&self.service, account, secret, k.as_deref())
            .ok_or_else(|| "This secret has a line break, so it can't be saved in the Keychain.".to_string())?;
        let mut child = Self::tool()
            .arg("-i")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("security: {e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(line.as_bytes());
            let _ = stdin.write_all(b"\n");
        }
        let out = child.wait_with_output().map_err(|e| format!("security: {e}"))?;
        // `security -i` exits 0 even when a command failed: check by reading.
        if self.get(account).as_deref() == Some(secret) {
            return Ok(());
        }
        let err = String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("").to_string();
        Err(if err.is_empty() { "The Keychain didn't save it.".into() } else { format!("Keychain: {err}") })
    }

    fn delete(&self, account: &str) {
        let mut c = Self::tool();
        c.args(["delete-generic-password", "-a", account, "-s", &self.service]);
        if let Some(k) = &self.keychain {
            c.arg(k);
        }
        let _ = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }

    fn label(&self) -> &'static str {
        "Keychain"
    }
}

/// Kept in memory only (the sandbox, tests).
#[derive(Default)]
pub struct MemoryStore(Mutex<HashMap<String, String>>);

impl MemoryStore {
    pub fn len(&self) -> usize {
        self.0.lock().map(|m| m.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl SecretStore for MemoryStore {
    fn get(&self, account: &str) -> Option<String> {
        self.0.lock().ok()?.get(account).cloned()
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        self.0.lock().map_err(|_| "poisoned".to_string())?.insert(account.into(), secret.into());
        Ok(())
    }

    fn delete(&self, account: &str) {
        if let Ok(mut m) = self.0.lock() {
            m.remove(account);
        }
    }

    fn label(&self) -> &'static str {
        "Keychain (sandbox: memory only)"
    }
}

/// The real app's store: the login Keychain on macOS, none elsewhere (yet).
pub fn platform_store() -> Option<std::sync::Arc<dyn SecretStore>> {
    if cfg!(target_os = "macos") && std::path::Path::new("/usr/bin/security").is_file() {
        return Some(std::sync::Arc::new(Keychain::login()));
    }
    None
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    /// A throw-away keychain file (not added to the search list; the login
    /// keychain is never touched).
    struct TempKeychain(PathBuf);

    impl TempKeychain {
        fn new() -> Option<TempKeychain> {
            let p = std::env::temp_dir().join(format!("as-test-{}.keychain-db", std::process::id()));
            let _ = std::fs::remove_file(&p);
            let ok = Command::new("/usr/bin/security")
                .args(["create-keychain", "-p", "throwaway"])
                .arg(&p)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
            ok.then_some(TempKeychain(p))
        }
    }

    impl Drop for TempKeychain {
        fn drop(&mut self) {
            let _ = Command::new("/usr/bin/security").arg("delete-keychain").arg(&self.0).stderr(Stdio::null()).status();
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn keychain_round_trip_in_a_temp_keychain() {
        let Some(tk) = TempKeychain::new() else {
            eprintln!("skipped: couldn't create a temp keychain");
            return;
        };
        let k = Keychain::file(tk.0.clone());
        let acct = "password tiep@127.0.0.1:2222";
        assert_eq!(k.get(acct), None);
        for secret in ["plain-pw", r#"p a"ss\ word ✓ Việt 🎉"#, "deadbeef"] {
            k.set(acct, secret).unwrap();
            assert_eq!(k.get(acct).as_deref(), Some(secret));
        }
        assert!(k.set(acct, "two\nlines").is_err());
        k.delete(acct);
        assert_eq!(k.get(acct), None);
    }
}
