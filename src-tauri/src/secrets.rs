//! OS keychain wrapper (macOS Keychain / Windows Credential Manager).
//! Secret values flow frontend -> keychain only; they are never sent back to the UI.
//!
//! macOS asks for the login password whenever an app it doesn't recognise *reads* a
//! secret, and an unsigned build looks new after every rebuild. So:
//! * "is there a secret?" is answered from the item's attributes, which never prompts
//! * a secret is read at most once per run, only when it's really needed
//! * a refused prompt isn't repeated by background work, only by something the user does

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use crate::error::{AppError, AppResult};

const SERVICE: &str = "com.gamescloud.desktop";

/// Every secret the app may store. Anything else is rejected.
pub const ALLOWED: &[&str] = &[
    "steamgriddb_api_key",
    "openai_api_key",
    "anthropic_api_key",
    "gemini_api_key",
    "google_refresh_token",
    "google_access_token",
    "vault_key",
];

/// The subset the UI may write through `set_secret`. OAuth tokens and the Vault
/// Key are only written by their own flows (sign-in, vault import), which validate them.
pub const UI_SETTABLE: &[&str] = &["steamgriddb_api_key", "openai_api_key", "anthropic_api_key", "gemini_api_key"];

#[derive(Clone)]
enum Cached {
    Value(Option<String>),
    /// Reading failed (usually: the user pressed Deny).
    Refused(String),
}

/// Held while reading, so parallel callers share one prompt instead of stacking several.
static CACHE: Mutex<Option<HashMap<String, Cached>>> = Mutex::new(None);

fn cache() -> MutexGuard<'static, Option<HashMap<String, Cached>>> {
    // The map stays consistent even if a holder panicked.
    CACHE.lock().unwrap_or_else(|e| e.into_inner())
}

fn entry(name: &str) -> AppResult<keyring::Entry> {
    if !ALLOWED.contains(&name) {
        return Err(AppError::Msg(format!("unknown secret '{name}'")));
    }
    Ok(keyring::Entry::new(SERVICE, name)?)
}

pub fn set(name: &str, value: &str) -> AppResult<()> {
    let value = value.trim();
    if value.is_empty() {
        return delete(name);
    }
    let mut c = cache();
    entry(name)?.set_password(value)?;
    c.get_or_insert_default().insert(name.into(), Cached::Value(Some(value.into())));
    Ok(())
}

pub fn get(name: &str) -> AppResult<Option<String>> {
    let mut c = cache();
    let map = c.get_or_insert_default();
    match map.get(name) {
        Some(Cached::Value(v)) => return Ok(v.clone()),
        Some(Cached::Refused(e)) => return Err(AppError::Msg(e.clone())),
        None => {}
    }
    let result = match entry(name)?.get_password() {
        Ok(v) => Ok(Some(v)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("Games Cloud couldn't read its login from the system keychain ({e}). Try again and choose Always Allow.")),
    };
    map.insert(name.into(), result.clone().map_or_else(Cached::Refused, Cached::Value));
    result.map_err(AppError::Msg)
}

/// Whether a secret is stored. Never reads its value, so it never prompts.
pub fn has(name: &str) -> bool {
    // try_lock: while a prompt is open the cache is held, and status checks shouldn't wait for it.
    if let Ok(c) = CACHE.try_lock() {
        if let Some(Cached::Value(v)) = c.as_ref().and_then(|m| m.get(name)) {
            return v.is_some();
        }
    }
    ALLOWED.contains(&name) && exists(name)
}

#[cfg(target_os = "macos")]
fn exists(name: &str) -> bool {
    use security_framework::item::{ItemClass, ItemSearchOptions};
    ItemSearchOptions::new()
        .class(ItemClass::generic_password())
        .service(SERVICE)
        .account(name)
        .load_attributes(true)
        .limit(1)
        .search()
        .is_ok_and(|r| !r.is_empty())
}

#[cfg(not(target_os = "macos"))]
fn exists(name: &str) -> bool {
    // Windows Credential Manager doesn't prompt.
    matches!(get(name), Ok(Some(_)))
}

/// Call when the user explicitly asks for something that needs a secret, so an
/// earlier refusal doesn't block it.
pub fn retry_refused() {
    if let Some(m) = cache().as_mut() {
        m.retain(|_, v| matches!(v, Cached::Value(_)));
    }
}

pub fn delete(name: &str) -> AppResult<()> {
    let mut c = cache();
    match entry(name)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => {
            c.get_or_insert_default().insert(name.into(), Cached::Value(None));
            Ok(())
        }
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // These only touch the cache, never the real keychain.
    fn put(name: &str, v: Cached) {
        cache().get_or_insert_default().insert(name.into(), v);
    }

    #[test]
    fn cached_values_and_refusals_are_not_read_again() {
        put("openai_api_key", Cached::Value(Some("k".into())));
        assert_eq!(get("openai_api_key").unwrap().as_deref(), Some("k"));
        assert!(has("openai_api_key"));

        put("gemini_api_key", Cached::Refused("denied".into()));
        assert_eq!(get("gemini_api_key").unwrap_err().to_string(), "denied");
        retry_refused();
        let c = cache();
        let m = c.as_ref().unwrap();
        assert!(!m.contains_key("gemini_api_key"), "a user action may ask again");
        assert!(m.contains_key("openai_api_key"), "values stay cached");
    }

    #[test]
    fn unknown_names_are_rejected() {
        assert!(get("something_else").is_err());
        assert!(!has("something_else"));
    }
}
