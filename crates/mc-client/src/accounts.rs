//! The accounts the port has signed in with, and the launcher's accounts
//! CheatBreaker's account list shows.
//!
//! `MainMenuBase.loadAccounts` lists the accounts in the launcher's
//! `launcher_accounts.json`, and choosing one logs it in again with the
//! access token stored there (`YggdrasilUserAuthentication.logIn`). The
//! launcher no longer stores a usable token in that file (it keeps
//! Microsoft tokens encrypted elsewhere) and Yggdrasil is gone, so the port
//! keeps the accounts it signs in with ([`crate::auth`]) in a file of its
//! own beside it, `mc-client-accounts.json`, with the tokens encrypted for
//! the Windows user (DPAPI). The launcher's file is only read.

use crate::auth::{self, AuthError, SignedIn};
use crate::http::Client;
use crate::session::{Session, undashed_uuid};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The port's account file in the game directory.
pub const FILE: &str = "mc-client-accounts.json";
/// `MainMenuBase.launcherAccounts`.
pub const LAUNCHER_FILE: &str = "launcher_accounts.json";

/// A Minecraft token this close to running out is renewed first.
const RENEW_MARGIN_MS: i64 = 5 * 60 * 1000;

/// An account the port signed in with.
#[derive(Clone, PartialEq, Eq)]
pub struct Account {
    /// The profile's UUID, without dashes.
    pub uuid: String,
    pub name: String,
    /// The Minecraft access token, and when it runs out (ms since the
    /// epoch).
    pub access_token: String,
    pub expires_at: i64,
    /// Microsoft's refresh token; empty once it stopped working.
    pub refresh_token: String,
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account")
            .field("uuid", &self.uuid)
            .field("name", &self.name)
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

impl Account {
    pub fn from_sign_in(s: &SignedIn) -> Self {
        Account {
            uuid: s.profile.id.clone(),
            name: s.profile.name.clone(),
            access_token: s.minecraft.access_token.clone(),
            expires_at: s.minecraft.expires_at,
            refresh_token: s.msa.refresh_token.clone(),
        }
    }

    /// The session the game plays as (`new Session(name, id, token,
    /// "mojang")`, as CheatBreaker makes them).
    pub fn session(&self) -> Session {
        Session::new(
            self.name.clone(),
            Some(self.uuid.clone()),
            Some(self.access_token.clone()),
            "mojang".into(),
        )
    }

    /// The Minecraft token has run out, or is about to.
    pub fn needs_renewal(&self, now_ms: i64) -> bool {
        self.expires_at - now_ms < RENEW_MARGIN_MS
    }

    /// Microsoft's refresh token can still get new tokens.
    pub fn can_renew(&self) -> bool {
        !self.refresh_token.is_empty()
    }
}

/// `mc-client-accounts.json`.
#[derive(Debug, Default)]
pub struct AccountStore {
    /// Where it is saved; nowhere for a store made in memory.
    path: Option<PathBuf>,
    pub accounts: Vec<Account>,
    /// The account last played as (`activeAccountLocalId`).
    pub active: Option<String>,
}

impl AccountStore {
    /// A store that is never written.
    pub fn in_memory() -> Self {
        AccountStore::default()
    }

    /// The store in `game_dir`; empty when there is none or it cannot be
    /// read.
    pub fn load(game_dir: &Path) -> Self {
        let path = game_dir.join(FILE);
        let mut store = AccountStore {
            path: Some(path.clone()),
            ..AccountStore::default()
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            return store;
        };
        let Ok(v) = serde_json::from_str::<Value>(&text) else {
            tracing::warn!("Could not read {}", path.display());
            return store;
        };
        if let Some(accounts) = v.get("accounts").and_then(Value::as_object) {
            for (key, a) in in_file_order(&text, accounts) {
                let profile = a.get("minecraftProfile");
                let field = |v: Option<&Value>, k: &str| {
                    v.and_then(|v| v.get(k))
                        .and_then(Value::as_str)
                        .map(str::to_string)
                };
                let uuid = field(profile, "id")
                    .and_then(|id| undashed_uuid(&id))
                    .or_else(|| undashed_uuid(key));
                let (Some(uuid), Some(name)) = (uuid, field(profile, "name")) else {
                    continue;
                };
                let token = |k: &str| field(Some(a), k).and_then(|t| unprotect(&t));
                store.accounts.push(Account {
                    uuid,
                    name,
                    access_token: token("accessToken").unwrap_or_default(),
                    expires_at: a
                        .get("accessTokenExpiresAt")
                        .and_then(Value::as_i64)
                        .unwrap_or(0),
                    refresh_token: token("refreshToken").unwrap_or_default(),
                });
            }
        }
        store.active = v
            .get("activeAccountLocalId")
            .and_then(Value::as_str)
            .and_then(undashed_uuid);
        store
    }

    /// Write the store out (through a temporary file, so a failed write
    /// leaves the old one).
    pub fn save(&self) -> std::io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let mut accounts = serde_json::Map::new();
        for a in &self.accounts {
            accounts.insert(
                a.uuid.clone(),
                json!({
                    "accessToken": protect(&a.access_token),
                    "accessTokenExpiresAt": a.expires_at,
                    "refreshToken": protect(&a.refresh_token),
                    "minecraftProfile": { "id": a.uuid, "name": a.name },
                    "type": "Xbox",
                }),
            );
        }
        let mut root = json!({ "accounts": accounts });
        if let Some(active) = &self.active {
            root["activeAccountLocalId"] = Value::String(active.clone());
        }
        let text = serde_json::to_string_pretty(&root).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)
    }

    pub fn get(&self, uuid: &str) -> Option<&Account> {
        self.accounts.iter().find(|a| a.uuid == uuid)
    }

    /// Add an account, or replace the one with its UUID.
    pub fn put(&mut self, account: Account) {
        match self.accounts.iter_mut().find(|a| a.uuid == account.uuid) {
            Some(a) => *a = account,
            None => self.accounts.push(account),
        }
    }

    /// The account last played as.
    pub fn active_account(&self) -> Option<&Account> {
        self.active.as_deref().and_then(|u| self.get(u))
    }
}

/// The entries of `map` in the order they appear in `text` (Gson keeps a
/// file's order; serde_json's map sorts its keys).
fn in_file_order<'a>(
    text: &str,
    map: &'a serde_json::Map<String, Value>,
) -> Vec<(&'a String, &'a Value)> {
    let mut entries: Vec<_> = map.iter().collect();
    entries.sort_by_key(|(k, _)| text.find(&format!("\"{k}\"")).unwrap_or(usize::MAX));
    entries
}

/// Renew an account's Minecraft token when it has run out (or is about
/// to), through Microsoft's refresh token, and save the store. The account
/// as it is when nothing needed doing.
pub fn renew(
    store: &Mutex<AccountStore>,
    uuid: &str,
    http: &Client,
    now_ms: i64,
) -> Result<Account, AuthError> {
    let lock = || store.lock().unwrap_or_else(|e| e.into_inner());
    let account = lock()
        .get(uuid)
        .cloned()
        .ok_or_else(|| AuthError::Refused("This account is not signed in.".into()))?;
    if !account.needs_renewal(now_ms) {
        return Ok(account);
    }
    if !account.can_renew() {
        return Err(AuthError::Refused(
            "The sign-in has run out: choose the account to sign in again.".into(),
        ));
    }
    let signed = auth::refresh(http, &account.refresh_token)
        .and_then(|msa| auth::sign_in(http, msa, now_ms, |_| {}));
    match signed {
        Ok(s) => {
            let renewed = Account::from_sign_in(&s);
            let mut st = lock();
            st.put(renewed.clone());
            if let Err(e) = st.save() {
                tracing::warn!("Could not save the accounts: {e}");
            }
            Ok(renewed)
        }
        Err(e) => {
            if matches!(e, AuthError::Refused(_)) {
                // Microsoft no longer takes the refresh token: the next
                // choice of this account signs in again.
                let mut st = lock();
                if let Some(a) = st.accounts.iter_mut().find(|a| a.uuid == uuid) {
                    a.refresh_token.clear();
                }
                let _ = st.save();
            }
            Err(e)
        }
    }
}

/// A launcher account, as `CBAccount` keeps it for the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LauncherAccount {
    /// `minecraftProfile.name`.
    pub display_name: String,
    /// `minecraftProfile.id`, without dashes.
    pub uuid: String,
}

/// `MainMenuBase.loadAccounts`: the accounts in the launcher's file that
/// have a Minecraft profile. Read only; tokens are not taken from it.
pub fn launcher_accounts(game_dir: &Path) -> Vec<LauncherAccount> {
    let Ok(text) = std::fs::read_to_string(game_dir.join(LAUNCHER_FILE)) else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    let Some(accounts) = v.get("accounts").and_then(Value::as_object) else {
        return Vec::new();
    };
    in_file_order(&text, accounts)
        .into_iter()
        .filter_map(|(_, a)| {
            let p = a.get("minecraftProfile")?;
            Some(LauncherAccount {
                display_name: p.get("name")?.as_str()?.to_string(),
                uuid: undashed_uuid(p.get("id")?.as_str()?)?,
            })
        })
        .collect()
}

// --- Token protection ------------------------------------------------------

fn base64_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = u32::from(b[0]) << 16 | u32::from(b[1]) << 8 | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A token as the file keeps it: encrypted for this Windows user, or as
/// it is elsewhere.
fn protect(token: &str) -> String {
    if token.is_empty() {
        return String::new();
    }
    #[cfg(windows)]
    if let Some(blob) = dpapi::protect(token.as_bytes()) {
        return format!("dpapi:{}", base64_encode(&blob));
    }
    format!("plain:{token}")
}

/// A token read back from the file; none when it cannot be decrypted (the
/// file came from another user or machine).
fn unprotect(stored: &str) -> Option<String> {
    if let Some(b64) = stored.strip_prefix("dpapi:") {
        #[cfg(windows)]
        {
            let blob = crate::gui::widgets::base64_decode(b64)?;
            return String::from_utf8(dpapi::unprotect(&blob)?).ok();
        }
        #[cfg(not(windows))]
        {
            let _ = b64;
            return None;
        }
    }
    Some(stored.strip_prefix("plain:").unwrap_or(stored).to_string())
}

/// `CryptProtectData` / `CryptUnprotectData` for the current user.
#[cfg(windows)]
mod dpapi {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };

    fn run(
        data: &[u8],
        f: impl FnOnce(&CRYPT_INTEGER_BLOB, &mut CRYPT_INTEGER_BLOB) -> i32,
    ) -> Option<Vec<u8>> {
        let input = CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        };
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: null_mut(),
        };
        if f(&input, &mut out) == 0 || out.pbData.is_null() {
            return None;
        }
        // SAFETY: the call succeeded, so `out` holds `cbData` bytes it
        // allocated with LocalAlloc, which are copied and then freed.
        unsafe {
            let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            LocalFree(out.pbData as _);
            Some(bytes)
        }
    }

    pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
        run(data, |input, out| {
            // SAFETY: valid blobs; no description, entropy or prompt.
            unsafe {
                CryptProtectData(
                    input,
                    null(),
                    null(),
                    null(),
                    null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    out,
                )
            }
        })
    }

    pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
        run(data, |input, out| {
            // SAFETY: as in `protect`.
            unsafe {
                CryptUnprotectData(
                    input,
                    null_mut(),
                    null(),
                    null(),
                    null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    out,
                )
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("mc-client-accounts-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn base64_matches_the_rfc() {
        for (plain, encoded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64_encode(plain.as_bytes()), encoded);
        }
    }

    #[test]
    fn tokens_survive_protection() {
        let stored = protect("eyJhbGciOi.secret");
        assert!(!stored.contains("secret"), "{stored}");
        assert_eq!(unprotect(&stored).as_deref(), Some("eyJhbGciOi.secret"));
        assert_eq!(protect(""), "");
        assert_eq!(unprotect("plain:abc").as_deref(), Some("abc"));
    }

    #[test]
    fn the_store_round_trips_through_its_file() {
        let dir = temp_dir("store");
        let mut store = AccountStore::load(&dir);
        assert!(store.accounts.is_empty());
        let account = Account {
            uuid: "069a79f444e94726a5befca90e38aaf5".into(),
            name: "Notch".into(),
            access_token: "mc-token".into(),
            expires_at: 1_700_000_000_000,
            refresh_token: "M.R3_BAY".into(),
        };
        store.put(account.clone());
        store.active = Some(account.uuid.clone());
        store.save().unwrap();
        let text = std::fs::read_to_string(dir.join(FILE)).unwrap();
        assert!(!text.contains("mc-token") || !cfg!(windows), "{text}");
        let loaded = AccountStore::load(&dir);
        assert_eq!(loaded.accounts, vec![account.clone()]);
        assert_eq!(loaded.active_account(), Some(&account));
        // Replacing keeps one entry per profile.
        let mut store = loaded;
        store.put(Account {
            name: "Notch2".into(),
            ..account
        });
        assert_eq!(store.accounts.len(), 1);
        assert_eq!(store.accounts[0].name, "Notch2");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn launcher_accounts_are_listed_in_file_order() {
        let dir = temp_dir("launcher");
        std::fs::write(
            dir.join(LAUNCHER_FILE),
            r#"{
  "accounts" : {
    "zzz" : {
      "accessToken" : "",
      "minecraftProfile" : { "id" : "069a79f444e94726a5befca90e38aaf5", "name" : "Notch" },
      "username" : "someone@example.com"
    },
    "aaa" : {
      "minecraftProfile" : { "id" : "853c80ef-3c37-49fd-aa49-938b674adae6", "name" : "jeb_" }
    },
    "nop" : { "username" : "no profile" }
  },
  "activeAccountLocalId" : "zzz",
  "mojangClientToken" : "x"
}"#,
        )
        .unwrap();
        assert_eq!(
            launcher_accounts(&dir),
            vec![
                LauncherAccount {
                    display_name: "Notch".into(),
                    uuid: "069a79f444e94726a5befca90e38aaf5".into()
                },
                LauncherAccount {
                    display_name: "jeb_".into(),
                    uuid: "853c80ef3c3749fdaa49938b674adae6".into()
                },
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fresh_tokens_need_no_renewal() {
        let store = Mutex::new(AccountStore::in_memory());
        let account = Account {
            uuid: "a".repeat(32),
            name: "A".into(),
            access_token: "t".into(),
            expires_at: 10 * 60 * 1000,
            refresh_token: String::new(),
        };
        store.lock().unwrap().put(account.clone());
        let http = Client::new().unwrap();
        // Fresh: returned as it is, without a request.
        assert_eq!(renew(&store, &account.uuid, &http, 0), Ok(account.clone()));
        // Run out with nothing to renew it with.
        assert!(matches!(
            renew(&store, &account.uuid, &http, 9 * 60 * 1000),
            Err(AuthError::Refused(_))
        ));
        assert!(renew(&store, "missing", &http, 0).is_err());
    }
}
