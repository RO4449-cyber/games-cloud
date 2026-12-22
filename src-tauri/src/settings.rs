//! App settings, stored as one JSON document in the `settings` table under key `app`.
//! Secrets (API keys, OAuth tokens, vault key) never live here — see `secrets.rs`.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::AppResult;

const KEY: &str = "app";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AccountMode {
    Offline,
    Google,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StorageKind {
    /// Hidden Google Drive `appDataFolder` (default when signed in).
    DriveAppData,
    /// A visible folder in the user's Google Drive.
    DriveFolder,
    /// A local directory or mounted NAS share.
    Local,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageSettings {
    pub kind: StorageKind,
    /// Drive folder name, or local/NAS path, depending on `kind`.
    pub location: Option<String>,
    pub sync_interval_minutes: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AiProvider {
    None,
    Openai,
    Anthropic,
    Gemini,
    Ollama,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSettings {
    pub provider: AiProvider,
    pub model: Option<String>,
    pub ollama_url: String,
    pub redact_secrets: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupSettings {
    pub encryption_enabled: bool,
    pub keep_last: u32,
    pub verify_sha256: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiSettings {
    pub run_in_background: bool,
    pub launch_at_login: bool,
    pub gamepad_navigation: bool,
    pub reduce_motion: bool,
    /// cobalt | indigo | emerald | amber | rose
    #[serde(default = "default_accent")]
    pub accent: String,
}

fn default_accent() -> String {
    "cobalt".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LibrarySettings {
    /// Look for newly installed Steam / GOG / Epic games each time the app starts.
    pub auto_scan_on_startup: bool,
}

impl Default for LibrarySettings {
    fn default() -> Self {
        Self { auto_scan_on_startup: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WineSettings {
    pub extra_prefix_paths: Vec<String>,
    pub default_bottle_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub onboarding_complete: bool,
    pub device_id: String,
    pub device_name: String,
    pub account_mode: AccountMode,
    pub google_email: Option<String>,
    pub storage: StorageSettings,
    pub ai: AiSettings,
    pub backup: BackupSettings,
    pub ui: UiSettings,
    pub wine: WineSettings,
    pub library: LibrarySettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            onboarding_complete: false,
            device_id: uuid::Uuid::new_v4().to_string(),
            device_name: default_device_name(),
            account_mode: AccountMode::Offline,
            google_email: None,
            storage: StorageSettings {
                kind: StorageKind::Local,
                location: None,
                sync_interval_minutes: 15,
            },
            ai: AiSettings {
                provider: AiProvider::None,
                model: None,
                ollama_url: "http://localhost:11434".into(),
                redact_secrets: true,
            },
            backup: BackupSettings { encryption_enabled: false, keep_last: 20, verify_sha256: true },
            ui: UiSettings {
                run_in_background: true,
                launch_at_login: false,
                gamepad_navigation: true,
                reduce_motion: false,
                accent: default_accent(),
            },
            wine: WineSettings { extra_prefix_paths: vec![], default_bottle_id: None },
            library: LibrarySettings::default(),
        }
    }
}

pub fn default_device_name() -> String {
    let raw = gethostname::gethostname().to_string_lossy().into_owned();
    let trimmed = raw.trim_end_matches(".local").trim_end_matches(".lan");
    if trimmed.is_empty() { "This device".into() } else { trimmed.to_string() }
}

/// Load settings, creating and persisting defaults on first run.
pub fn load(conn: &Connection) -> AppResult<Settings> {
    let raw: Option<String> = conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [KEY], |r| r.get(0))
        .optional()?;
    match raw {
        Some(json) => {
            let mut s: Settings = serde_json::from_str(&json)?;
            // "cyan" was the old default and is gone with the cyan/purple theme.
            if !ACCENTS.contains(&s.ui.accent.as_str()) {
                s.ui.accent = default_accent();
            }
            Ok(s)
        }
        None => {
            let s = Settings::default();
            save(conn, &s)?;
            Ok(s)
        }
    }
}

pub const ACCENTS: &[&str] = &["cobalt", "indigo", "emerald", "amber", "rose"];

pub fn save(conn: &Connection, s: &Settings) -> AppResult<()> {
    if !ACCENTS.contains(&s.ui.accent.as_str()) {
        return Err(crate::error::AppError::Msg(format!("Unknown accent '{}'", s.ui.accent)));
    }
    conn.execute(
        "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%fZ','now'))
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        params![KEY, serde_json::to_string(s)?],
    )?;
    Ok(())
}
