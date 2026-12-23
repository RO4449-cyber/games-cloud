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
    /// One of `THEMES`. Empty only when the stored settings predate themes; `load` fills it in.
    #[serde(default)]
    pub theme: String,
    /// Translucent, reflective surfaces. Off = solid panels.
    #[serde(default = "yes")]
    pub glass: bool,
    /// Tint the window with the artwork of the game in view. Needs `glass`.
    #[serde(default = "yes")]
    pub live_background: bool,
    /// Ask GitHub for a newer version when the app starts.
    #[serde(default = "yes")]
    pub check_updates: bool,
    /// One of `ACCENTS`. "auto" uses the theme's own accent; the others override it.
    #[serde(default = "default_accent")]
    pub accent: String,
}

fn yes() -> bool {
    true
}

fn default_theme() -> String {
    "midnight".into()
}

fn default_accent() -> String {
    "auto".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LibrarySettings {
    /// Look for newly installed Steam / GOG / Epic games each time the app starts.
    pub auto_scan_on_startup: bool,
    /// Look up and add save locations for games that have none (downloads the Ludusavi database).
    pub auto_find_saves: bool,
    /// Show the hours Steam recorded on this computer.
    pub steam_playtime: bool,
    /// Library order: "recent", "name" or "playtime". The UI treats anything else as "recent".
    pub sort: String,
}

impl Default for LibrarySettings {
    fn default() -> Self {
        Self { auto_scan_on_startup: true, auto_find_saves: true, steam_playtime: true, sort: "recent".into() }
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
    /// Google granted `drive.file`. `None` for sign-ins from before this was recorded.
    pub google_folder_access: Option<bool>,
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
            google_folder_access: None,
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
                theme: default_theme(),
                glass: true,
                live_background: true,
                check_updates: true,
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
            // Before themes, "cobalt" was simply the default accent. Follow the theme from now
            // on: Midnight Navy's accent is cobalt, so nothing changes until a theme is picked.
            if s.ui.theme.is_empty() && s.ui.accent == "cobalt" {
                s.ui.accent = default_accent();
            }
            if !THEMES.contains(&s.ui.theme.as_str()) {
                s.ui.theme = default_theme();
            }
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

pub const THEMES: &[&str] = &["midnight", "obsidian", "slate", "nordic", "crimson"];
pub const ACCENTS: &[&str] = &["auto", "cobalt", "indigo", "emerald", "amber", "rose"];

pub fn save(conn: &Connection, s: &Settings) -> AppResult<()> {
    if !THEMES.contains(&s.ui.theme.as_str()) {
        return Err(crate::error::AppError::Msg(format!("Unknown theme '{}'", s.ui.theme)));
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at TEXT)").unwrap();
        conn
    }

    /// Store settings as an older version would have: no `theme` key.
    fn store_without_theme(conn: &Connection, accent: &str) {
        let mut v = serde_json::to_value(Settings::default()).unwrap();
        let ui = v["ui"].as_object_mut().unwrap();
        ui.remove("theme");
        ui.remove("glass");
        ui.insert("accent".into(), accent.into());
        conn.execute("INSERT INTO settings (key, value) VALUES (?1, ?2)", params![KEY, v.to_string()]).unwrap();
    }

    #[test]
    fn theme_persists_and_unknown_values_are_rejected() {
        let conn = db();
        let mut s = load(&conn).unwrap();
        assert_eq!((s.ui.theme.as_str(), s.ui.accent.as_str()), ("midnight", "auto"));
        for t in THEMES {
            s.ui.theme = t.to_string();
            save(&conn, &s).unwrap();
            assert_eq!(load(&conn).unwrap().ui.theme, *t);
        }
        s.ui.theme = "vaporwave".into();
        assert!(save(&conn, &s).is_err());
        assert_eq!(load(&conn).unwrap().ui.theme, "crimson", "a rejected save changes nothing");
    }

    #[test]
    fn settings_from_before_themes_keep_their_look() {
        let conn = db();
        store_without_theme(&conn, "cobalt");
        let s = load(&conn).unwrap();
        assert_eq!((s.ui.theme.as_str(), s.ui.accent.as_str()), ("midnight", "auto"));
        assert!(s.ui.glass);

        let conn = db();
        store_without_theme(&conn, "rose");
        let s = load(&conn).unwrap();
        assert_eq!((s.ui.theme.as_str(), s.ui.accent.as_str()), ("midnight", "rose"), "a chosen accent stays an override");
    }

    #[test]
    fn cobalt_chosen_over_a_theme_is_kept() {
        let conn = db();
        let mut s = load(&conn).unwrap();
        s.ui.theme = "nordic".into();
        s.ui.accent = "cobalt".into();
        save(&conn, &s).unwrap();
        assert_eq!(load(&conn).unwrap().ui.accent, "cobalt");
    }
}
