//! Tauri command surface for Phase 1. Every command returns `AppResult` so
//! errors reach the frontend as plain strings.

use std::collections::HashMap;
use std::sync::atomic::Ordering;

use rusqlite::params;
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_autostart::ManagerExt;

use crate::error::{AppError, AppResult};
use crate::games::{self, Game, GameUpdate, NewGame, PlaySession};
use crate::launcher::{self, RunningInfo};
use crate::metadata::{self, SgdbGame};
use crate::wine::{self, Bottle, DiscoveredApp};
use crate::scanner::{self, EnvScan};
use crate::secrets;
use crate::settings::{self, Settings};
use crate::state::AppState;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub os: &'static str,
    pub arch: &'static str,
    pub data_dir: String,
    pub db_path: String,
}

#[tauri::command]
pub fn get_app_info(app: AppHandle, state: State<AppState>) -> AppInfo {
    AppInfo {
        version: app.package_info().version.to_string(),
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        data_dir: state.data_dir.to_string_lossy().into(),
        db_path: state.db_path.to_string_lossy().into(),
    }
}

#[tauri::command]
pub fn get_settings(state: State<AppState>) -> AppResult<Settings> {
    let conn = state.db.lock().map_err(|_| AppError::Msg("db lock poisoned".into()))?;
    settings::load(&conn)
}

/// Persist settings and apply OS-level side effects (autostart, tray behaviour).
#[tauri::command]
pub fn update_settings(app: AppHandle, state: State<AppState>, mut settings: Settings) -> AppResult<Settings> {
    {
        let conn = state.db.lock().map_err(|_| AppError::Msg("db lock poisoned".into()))?;
        // The account and device identity belong to the backend: a stale copy from the UI
        // (the setup wizard's draft, say) must not wipe the signed-in address.
        let current = settings::load(&conn)?;
        settings.google_email = current.google_email;
        settings.device_id = current.device_id;
        settings.google_folder_access = current.google_folder_access;
        settings::save(&conn, &settings)?;
    }
    state.run_in_background.store(settings.ui.run_in_background, Ordering::Relaxed);
    apply_autostart(&app, settings.ui.launch_at_login);
    Ok(settings)
}

fn apply_autostart(app: &AppHandle, enabled: bool) {
    let al = app.autolaunch();
    let current = al.is_enabled().unwrap_or(false);
    let res = match (enabled, current) {
        (true, false) => al.enable(),
        (false, true) => al.disable(),
        _ => Ok(()),
    };
    if let Err(e) = res {
        log::warn!("autostart toggle failed: {e}");
    }
}

#[tauri::command]
pub fn list_games(state: State<AppState>) -> AppResult<Vec<Game>> {
    let conn = state.db.lock().map_err(|_| AppError::Msg("db lock poisoned".into()))?;
    games::list(&conn)
}

#[tauri::command]
pub fn add_game(app: AppHandle, state: State<AppState>, game: NewGame) -> AppResult<Game> {
    let game = games::add(&*lock(&state)?, game)?;
    autosaves::spawn(&app, Some(game.id.clone()));
    Ok(game)
}

#[tauri::command]
pub fn update_game(app: AppHandle, state: State<AppState>, id: String, update: GameUpdate) -> AppResult<Game> {
    let game = games::update(&*lock(&state)?, &id, update)?;
    // A corrected name, executable or bottle may be what the search needed.
    autosaves::spawn(&app, Some(id));
    Ok(game)
}

#[tauri::command]
pub fn delete_game(state: State<AppState>, id: String) -> AppResult<()> {
    let conn = state.db.lock().map_err(|_| AppError::Msg("db lock poisoned".into()))?;
    games::delete(&conn, &id)?;
    // Artwork copied from the Steam cache belongs to this game only.
    if !id.is_empty() && !id.contains(['/', '\\', '.']) {
        let _ = std::fs::remove_dir_all(state.data_dir.join("artwork").join(&id));
        let _ = std::fs::remove_dir_all(crate::library::shots_dir(&state.data_dir, &id));
    }
    Ok(())
}

#[tauri::command]
pub fn set_game_favorite(state: State<AppState>, id: String, favorite: bool) -> AppResult<Game> {
    let conn = state.db.lock().map_err(|_| AppError::Msg("db lock poisoned".into()))?;
    games::set_favorite(&conn, &id, favorite)
}

/// Scan for Wine bottles / game folders and remember detected bottles.
#[tauri::command]
pub async fn scan_environment(state: State<'_, AppState>) -> AppResult<EnvScan> {
    let extra = {
        let conn = state.db.lock().map_err(|_| AppError::Msg("db lock poisoned".into()))?;
        settings::load(&conn)?.wine.extra_prefix_paths
    };
    let scan = tauri::async_runtime::spawn_blocking(move || scanner::scan(&extra))
        .await
        .map_err(|e| AppError::Msg(e.to_string()))?;

    let conn = state.db.lock().map_err(|_| AppError::Msg("db lock poisoned".into()))?;
    let now = chrono::Utc::now().to_rfc3339();
    for b in &scan.bottles {
        conn.execute(
            "INSERT INTO bottles (id, kind, name, path, detected_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(path) DO UPDATE SET name = excluded.name, kind = excluded.kind",
            params![uuid::Uuid::new_v4().to_string(), b.kind, b.name, b.path, now],
        )?;
    }
    Ok(scan)
}

/// Store a secret in the OS keychain. An empty value deletes it.
#[tauri::command(async)]
pub fn set_secret(name: String, value: String) -> AppResult<()> {
    if !secrets::UI_SETTABLE.contains(&name.as_str()) {
        return Err(AppError::Msg(format!("'{name}' can't be set from here")));
    }
    secrets::set(&name, &value)
}

/// Which secrets are present — never their values.
#[tauri::command(async)]
pub fn secret_status() -> HashMap<&'static str, bool> {
    secrets::ALLOWED.iter().map(|n| (*n, secrets::has(n))).collect()
}

pub(crate) fn lock<'a>(state: &'a State<AppState>) -> AppResult<std::sync::MutexGuard<'a, rusqlite::Connection>> {
    state.db.lock().map_err(|_| AppError::Msg("db lock poisoned".into()))
}

// ------------------------------------------------------------------ launcher

#[tauri::command]
pub fn launch_game(app: AppHandle, id: String) -> AppResult<String> {
    launcher::launch(&app, &id)
}

#[tauri::command]
pub fn stop_game(app: AppHandle, id: String) -> AppResult<()> {
    launcher::stop(&app, &id)
}

#[tauri::command]
pub fn running_games(app: AppHandle) -> Vec<RunningInfo> {
    launcher::list_running(&app)
}

#[tauri::command]
pub fn list_sessions(state: State<AppState>, game_id: String) -> AppResult<Vec<PlaySession>> {
    let conn = lock(&state)?;
    games::sessions(&conn, &game_id, 50)
}

/// Tail of a session's stdout/stderr log (last 32 KiB).
#[tauri::command]
pub fn read_session_log(state: State<AppState>, session_id: String) -> AppResult<String> {
    let path: Option<String> = {
        let conn = lock(&state)?;
        conn.query_row("SELECT log_path FROM play_sessions WHERE id = ?1", [&session_id], |r| r.get(0))?
    };
    let path = path.ok_or_else(|| AppError::Msg("This session has no log (store launches aren't captured)".into()))?;
    // Only read files inside our own logs directory.
    let logs = state.data_dir.join("logs");
    let p = std::path::PathBuf::from(&path);
    if !p.starts_with(&logs) {
        return Err(AppError::Msg("Log path is outside the app's log folder".into()));
    }
    launcher::log_tail(&p, 32 * 1024)
}

// ------------------------------------------------------------------ bottles

#[tauri::command]
pub fn list_bottles(state: State<AppState>) -> AppResult<Vec<Bottle>> {
    let conn = lock(&state)?;
    wine::list(&conn)
}

#[tauri::command]
pub fn set_bottle_backend(state: State<AppState>, id: String, backend: Option<String>) -> AppResult<Bottle> {
    let conn = lock(&state)?;
    wine::set_backend(&conn, &id, backend.as_deref().filter(|b| !b.is_empty()))
}

#[tauri::command]
pub async fn discover_bottle_apps(state: State<'_, AppState>, bottle_id: String) -> AppResult<Vec<DiscoveredApp>> {
    let path = {
        let conn = lock(&state)?;
        wine::get(&conn, &bottle_id)?.path
    };
    tauri::async_runtime::spawn_blocking(move || wine::discover_apps(std::path::Path::new(&path)))
        .await
        .map_err(|e| AppError::Msg(e.to_string()))
}

// ------------------------------------------------------------------ SteamGridDB

#[tauri::command]
pub async fn sgdb_search(term: String) -> AppResult<Vec<SgdbGame>> {
    metadata::Client::from_keychain()?.search(&term).await
}

#[tauri::command]
pub async fn sgdb_apply(state: State<'_, AppState>, game_id: String, sgdb_id: i64) -> AppResult<Game> {
    let art = metadata::Client::from_keychain()?.artwork(sgdb_id).await?;
    let conn = lock(&state)?;
    games::set_artwork(&conn, &game_id, Some(sgdb_id), art.cover, art.hero, art.logo)
}

/// Best-effort automatic match: Steam App ID first, else the top name search hit.
/// Returns None when there's no key or no match, so callers can fire and forget.
#[tauri::command]
pub async fn sgdb_auto(state: State<'_, AppState>, game_id: String) -> AppResult<Option<Game>> {
    let Ok(client) = metadata::Client::from_keychain() else { return Ok(None) };
    let game = {
        let conn = lock(&state)?;
        games::get(&conn, &game_id)?
    };
    let Some((sgdb_id, art)) = sgdb_lookup(&client, &game).await? else { return Ok(None) };
    let conn = lock(&state)?;
    Ok(Some(games::set_artwork(&conn, &game_id, Some(sgdb_id), art.cover, art.hero, art.logo)?))
}

async fn sgdb_lookup(client: &metadata::Client, game: &Game) -> AppResult<Option<(i64, metadata::Artwork)>> {
    let mut hit = None;
    if let Some(app_id) = &game.steam_app_id {
        hit = client.by_steam_id(app_id).await?;
    }
    if hit.is_none() {
        hit = client.search(&game.name).await?.into_iter().next();
    }
    let Some(hit) = hit else { return Ok(None) };
    let art = client.artwork(hit.id).await?;
    Ok(Some((hit.id, art)))
}

// ------------------------------------------------------------------ store library scan (Phase 3.5)

static SCANNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Scan Steam / GOG / Epic, merge new games, and give them artwork. Without a
/// SteamGridDB key, Steam games use Steam's local library cache (or its CDN).
/// With a key, artwork is fetched in the background and `library://artwork`
/// is emitted per game.
pub async fn run_library_scan(app: AppHandle) -> AppResult<stores::ScanReport> {
    use std::sync::atomic::Ordering;
    if SCANNING.swap(true, Ordering::SeqCst) {
        return Err(AppError::Msg("A library scan is already running".into()));
    }
    let result = blocking(app.clone(), |state| {
        let roots = stores::default_roots();
        let found = stores::scan_all(&roots);
        let conn = state.db.lock().map_err(|_| AppError::Msg("db lock poisoned".into()))?;
        let mut rep = stores::import(&conn, &found)?;
        let has_key = crate::secrets::has("steamgriddb_api_key");
        for g in rep.added.iter_mut() {
            if g.source != "steam" || has_key {
                continue;
            }
            let id = g.store_id.clone().unwrap_or_default();
            let local = found.iter().find(|f| f.source == "steam" && f.store_id == id).map(|f| f.art.clone()).unwrap_or_default();
            let (c, h, l) = stores::stash_art(&state.data_dir, &g.id, &local);
            let (cdn_c, cdn_h, cdn_l) = stores::steam_cdn_art(&id);
            *g = games::set_artwork(&conn, &g.id, None, c.or(Some(cdn_c)), h.or(Some(cdn_h)), l.or(Some(cdn_l)))?;
        }
        Ok((rep, has_key, found))
    })
    .await;
    SCANNING.store(false, Ordering::SeqCst);
    let (rep, has_key, found) = result?;

    if has_key && !rep.added.is_empty() {
        let added = rep.added.clone();
        tauri::async_runtime::spawn(async move {
            let Ok(client) = metadata::Client::from_keychain() else { return };
            let state = app.state::<AppState>();
            for g in added {
                let art = match sgdb_lookup(&client, &g).await {
                    Ok(Some((sid, a))) => Some((Some(sid), a.cover, a.hero, a.logo)),
                    _ if g.source == "steam" => {
                        // No SteamGridDB match: fall back to Steam's own artwork.
                        let id = g.store_id.clone().unwrap_or_default();
                        let local = found.iter().find(|f| f.store_id == id).map(|f| f.art.clone()).unwrap_or_default();
                        let (c, h, l) = stores::stash_art(&state.data_dir, &g.id, &local);
                        let (cc, ch, cl) = stores::steam_cdn_art(&id);
                        Some((None, c.or(Some(cc)), h.or(Some(ch)), l.or(Some(cl))))
                    }
                    _ => None,
                };
                let Some((sid, c, h, l)) = art else { continue };
                let updated = state.db.lock().ok().and_then(|conn| games::set_artwork(&conn, &g.id, sid, c, h, l).ok());
                if let Some(u) = updated {
                    let _ = app.emit("library://artwork", u);
                }
            }
        });
    }
    Ok(rep)
}

#[tauri::command]
pub async fn scan_libraries(app: AppHandle) -> AppResult<stores::ScanReport> {
    let rep = run_library_scan(app.clone()).await?;
    autosaves::spawn(&app, None);
    Ok(rep)
}

#[tauri::command]
pub fn scan_ignored_count(state: State<AppState>) -> AppResult<i64> {
    stores::ignored_count(&*lock(&state)?)
}

#[tauri::command]
pub fn clear_scan_ignores(state: State<AppState>) -> AppResult<()> {
    stores::clear_ignored(&*lock(&state)?)
}

// ------------------------------------------------------------------ saves & backups (Phase 3)

use crate::stores;
use crate::autosaves::{self, AutoReport};
use crate::backup::{self, ActivityItem, BackupOutcome, BackupRequest, RestoreReport, Snapshot, VerifyReport};
use crate::ludusavi::{self, Detection, ManifestStatus};
use crate::savepaths::{self, GamePath};
use tauri::Manager;

/// Build a backup context from current settings. Call inside spawn_blocking.
pub fn backup_ctx(state: &AppState) -> AppResult<backup::Ctx<'_>> {
    let settings = {
        let conn = state.db.lock().map_err(|_| AppError::Msg("db lock poisoned".into()))?;
        settings::load(&conn)?
    };
    let stores = crate::storage::open(&settings, &state.data_dir)?;
    let readers = crate::storage::readers(&settings, &state.data_dir);
    let mut ctx = backup::Ctx::new(&state.db, &state.data_dir, settings, stores.primary);
    ctx.readers = readers;
    ctx.cloud = stores.cloud;
    Ok(ctx)
}

/// Run blocking backup work off the async runtime with access to AppState.
pub(crate) async fn blocking<T: Send + 'static>(app: AppHandle, f: impl FnOnce(&AppState) -> AppResult<T> + Send + 'static) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(move || f(&app.state::<AppState>()))
        .await
        .map_err(|e| AppError::Msg(e.to_string()))?
}

#[tauri::command]
pub fn list_game_paths(state: State<AppState>, game_id: String) -> AppResult<Vec<GamePath>> {
    savepaths::list(&*lock(&state)?, &game_id)
}

#[tauri::command]
pub fn add_game_path(state: State<AppState>, game_id: String, kind: String, path: String, origin: Option<String>) -> AppResult<Vec<GamePath>> {
    let conn = lock(&state)?;
    let game = games::get(&conn, &game_id)?;
    let platform = if game.source == "wine" { "wine" } else { savepaths::current_platform() };
    savepaths::add(&conn, &game_id, &kind, &path, platform, origin.as_deref().unwrap_or("manual"))?;
    savepaths::list(&conn, &game_id)
}

#[tauri::command]
pub fn set_game_path_kind(state: State<AppState>, id: String, kind: String) -> AppResult<()> {
    savepaths::set_kind(&*lock(&state)?, &id, &kind)
}

#[tauri::command]
pub fn remove_game_path(state: State<AppState>, id: String) -> AppResult<()> {
    savepaths::remove(&*lock(&state)?, &id)
}

#[tauri::command]
pub fn ludusavi_status(state: State<AppState>) -> ManifestStatus {
    ludusavi::status(&state.data_dir)
}

#[tauri::command]
pub async fn ludusavi_update(state: State<'_, AppState>) -> AppResult<ManifestStatus> {
    ludusavi::update(&state.data_dir).await
}

#[tauri::command]
pub async fn detect_save_paths(app: AppHandle, game_id: String) -> AppResult<Detection> {
    {
        // The user asked, so fetch the database if it isn't here yet instead of sending them to Settings.
        let state = app.state::<AppState>();
        if ludusavi::status(&state.data_dir).downloaded_at.is_none() {
            ludusavi::update(&state.data_dir).await?;
        }
    }
    blocking(app, move |state| {
        let (game, bottle) = {
            let conn = state.db.lock().map_err(|_| AppError::Msg("db lock poisoned".into()))?;
            let g = games::get(&conn, &game_id)?;
            let b = autosaves::bottle_of(&conn, &g)?;
            (g, b)
        };
        Ok(autosaves::detect(&*ludusavi::load(&state.data_dir)?, &game, bottle.as_ref()))
    })
    .await
}

/// "Find saves now": the automatic search, on request (so it runs even when the setting is off).
#[tauri::command]
pub async fn find_saves(app: AppHandle) -> AppResult<AutoReport> {
    autosaves::run(&app, None).await
}

#[tauri::command]
pub fn play_history(state: State<AppState>) -> AppResult<Vec<crate::stats::PlaySpan>> {
    crate::stats::history(&*lock(&state)?)
}

#[tauri::command]
pub async fn backup_now(app: AppHandle, game_id: String, tag: Option<String>, force: bool) -> AppResult<BackupOutcome> {
    blocking(app, move |state| {
        let ctx = backup_ctx(state)?;
        backup::backup(&ctx, BackupRequest { game_id: &game_id, kind: "manual", tag: tag.as_deref(), force })
    })
    .await
}

#[tauri::command]
pub fn list_snapshots(state: State<AppState>, game_id: String) -> AppResult<Vec<Snapshot>> {
    backup::list_snapshots(&*lock(&state)?, &game_id)
}

#[tauri::command]
pub fn recent_activity(state: State<AppState>, limit: Option<u32>) -> AppResult<Vec<ActivityItem>> {
    backup::recent(&*lock(&state)?, limit.unwrap_or(100))
}

#[tauri::command]
pub fn tag_snapshot(state: State<AppState>, id: String, tag: Option<String>) -> AppResult<Snapshot> {
    backup::set_tag(&*lock(&state)?, &id, tag.as_deref())
}

#[tauri::command]
pub async fn delete_snapshot(app: AppHandle, id: String) -> AppResult<()> {
    blocking(app, move |state| backup::delete_snapshot(&backup_ctx(state)?, &id)).await
}

#[tauri::command]
pub async fn restore_snapshot(app: AppHandle, id: String, include_configs: bool) -> AppResult<RestoreReport> {
    blocking(app, move |state| backup::restore(&backup_ctx(state)?, &id, include_configs)).await
}

#[tauri::command]
pub async fn export_snapshot_zip(app: AppHandle, id: String, dest: String) -> AppResult<usize> {
    blocking(app, move |state| backup::export_snapshot(&backup_ctx(state)?, &id, std::path::Path::new(&dest))).await
}

#[tauri::command]
pub async fn import_save_zip(app: AppHandle, game_id: String, zip_path: String, target: Option<String>) -> AppResult<RestoreReport> {
    blocking(app, move |state| {
        backup::import_zip(&backup_ctx(state)?, &game_id, std::path::Path::new(&zip_path), target.as_deref().map(std::path::Path::new))
    })
    .await
}

#[tauri::command]
pub async fn verify_snapshots(app: AppHandle) -> AppResult<VerifyReport> {
    blocking(app, |state| backup::verify_all(&backup_ctx(state)?)).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageInfo {
    pub provider: String,
    pub location: String,
}

#[tauri::command]
pub fn storage_info(state: State<AppState>) -> AppResult<StorageInfo> {
    let s = settings::load(&*lock(&state)?)?;
    Ok(match s.storage.kind {
        settings::StorageKind::Local => {
            let p = crate::storage::open(&s, &state.data_dir)?.primary;
            StorageInfo { provider: p.id().into(), location: p.describe() }
        }
        settings::StorageKind::DriveAppData => StorageInfo { provider: "gdrive".into(), location: "Google Drive (hidden app folder)".into() },
        settings::StorageKind::DriveFolder => StorageInfo {
            provider: "gdrive".into(),
            location: format!("Google Drive › {}", s.storage.location.as_deref().filter(|l| !l.trim().is_empty()).unwrap_or(crate::storage::DEFAULT_DRIVE_FOLDER)),
        },
    })
}

// ------------------------------------------------------------------ Vault Key

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultStatus {
    pub has_key: bool,
    pub fingerprint: Option<String>,
}

// Off the main thread: macOS may show a password prompt, and the window must not freeze behind it.
#[tauri::command(async)]
pub fn vault_status() -> AppResult<VaultStatus> {
    if !secrets::has("vault_key") {
        return Ok(VaultStatus { has_key: false, fingerprint: None });
    }
    secrets::retry_refused();
    let k = crate::vault::load_key()?;
    Ok(VaultStatus { has_key: k.is_some(), fingerprint: k.as_ref().map(crate::vault::fingerprint) })
}

/// Generate a key and return its export text once, so the user can store it safely.
#[tauri::command(async)]
pub fn vault_generate(replace: bool) -> AppResult<String> {
    Ok(crate::vault::encode(&crate::vault::generate(replace)?))
}

/// Only called from an explicit "Show / copy key" action in Settings.
#[tauri::command(async)]
pub fn vault_export() -> AppResult<String> {
    Ok(crate::vault::encode(&crate::vault::require_key()?))
}

#[tauri::command(async)]
pub fn vault_import(text: String, replace: bool) -> AppResult<VaultStatus> {
    let k = crate::vault::import(&text, replace)?;
    Ok(VaultStatus { has_key: true, fingerprint: Some(crate::vault::fingerprint(&k)) })
}
