//! OS keychain wrapper (macOS Keychain / Windows Credential Manager).
//! Secret values flow frontend -> keychain only; they are never sent back to the UI.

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
    entry(name)?.set_password(value)?;
    Ok(())
}

pub fn get(name: &str) -> AppResult<Option<String>> {
    match entry(name)?.get_password() {
        Ok(v) => Ok(Some(v)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn has(name: &str) -> bool {
    matches!(get(name), Ok(Some(_)))
}

pub fn delete(name: &str) -> AppResult<()> {
    match entry(name)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.into()),
    }
}
