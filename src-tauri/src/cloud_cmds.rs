//! Tauri commands for Phase 4: Google sign-in, sync, the offline queue,
//! conflicts and Device Sync Pairs. Plus the background sync worker.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::backup::Ctx;
use crate::cloud::{self, Attention, GameSync, Latest, QueueItem, Resolution, SyncReport};
use crate::commands::backup_ctx;
use crate::error::{AppError, AppResult};
use crate::oauth::{self, OAuthClient, TokenStore, SCOPE_APPDATA, SCOPE_FILE};
use crate::pairs::{self, DryRun, Mapping, Pair, RootSuggestion};
use crate::settings::{self, AccountMode, StorageKind};
use crate::state::AppState;
use crate::storage::Cloud;

fn lock(state: &AppState) -> AppResult<std::sync::MutexGuard<'_, rusqlite::Connection>> {
    state.db.lock().map_err(|_| AppError::Msg("db lock poisoned".into()))
}

async fn blocking<T: Send + 'static>(app: AppHandle, f: impl FnOnce(&AppHandle, &AppState) -> AppResult<T> + Send + 'static) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(move || f(&app, &app.state::<AppState>())).await.map_err(|e| AppError::Msg(e.to_string()))?
}

fn cloud_of<'a>(ctx: &'a Ctx) -> AppResult<&'a Cloud> {
    ctx.cloud.as_ref().ok_or_else(|| AppError::Msg("Cloud sync needs Google Drive storage — choose it in Settings → Account & Cloud".into()))
}

// ------------------------------------------------------------------ Google account

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleStatus {
    /// GOOGLE_OAUTH_CLIENT_ID is available.
    pub configured: bool,
    pub config_error: Option<String>,
    pub signed_in: bool,
    pub email: Option<String>,
    /// Granted `drive.file`, needed for a visible Drive folder.
    pub folder_access: bool,
}

fn status(state: &AppState) -> AppResult<GoogleStatus> {
    let (configured, config_error) = match OAuthClient::load() {
        Ok(_) => (true, None),
        Err(e) => (false, Some(e.to_string())),
    };
    // Runs every time the UI shows the account, so it must not read any secret.
    let s = settings::load(&*lock(state)?)?;
    let folder_access = s.google_folder_access.unwrap_or(s.storage.kind == StorageKind::DriveFolder);
    Ok(GoogleStatus { configured, config_error, signed_in: crate::secrets::has("google_refresh_token"), email: s.google_email, folder_access })
}

#[tauri::command(async)]
pub fn google_status(state: State<AppState>) -> AppResult<GoogleStatus> {
    status(&state)
}

static SIGN_IN_CANCEL: AtomicBool = AtomicBool::new(false);
static SIGNING_IN: AtomicBool = AtomicBool::new(false);

/// Open Google's consent page in the browser and wait for the loopback redirect.
/// `folder_access` also asks for `drive.file` (a visible "Games Cloud" folder).
#[tauri::command]
pub async fn google_sign_in(app: AppHandle, folder_access: bool) -> AppResult<GoogleStatus> {
    if SIGNING_IN.swap(true, Ordering::SeqCst) {
        return Err(AppError::Msg("Sign-in is already open in your browser".into()));
    }
    SIGN_IN_CANCEL.store(false, Ordering::SeqCst);
    let result = blocking(app, move |app, state| {
        let client = OAuthClient::load()?;
        let scopes: Vec<&str> = if folder_access { vec![SCOPE_APPDATA, SCOPE_FILE] } else { vec![SCOPE_APPDATA] };
        let pending = oauth::begin(&client, &scopes)?;
        use tauri_plugin_opener::OpenerExt;
        app.opener().open_url(&pending.url, None::<&str>).map_err(|e| AppError::Msg(format!("Couldn't open the browser: {e}")))?;
        let code = oauth::wait_for_code(&pending, Duration::from_secs(300), &SIGN_IN_CANCEL)?;
        let http = oauth::http_client();
        let (access, refresh) = oauth::exchange(&http, &client, &code, &pending)?;
        if !access.has_scope(SCOPE_APPDATA) {
            return Err(AppError::Msg("Games Cloud needs permission to keep its own data in your Google Drive — tick that box on Google's screen".into()));
        }
        oauth::KeyringStore.save(&access, Some(&refresh))?;
        // Email for display (Drive's about.get, no extra scopes).
        let auth = Arc::new(oauth::GoogleAuth::new(client, Box::new(oauth::KeyringStore)));
        let email = crate::drive::DriveProvider::new(auth, crate::drive::DriveRoot::AppData).account_email().unwrap_or(None);
        let conn = lock(state)?;
        let mut s = settings::load(&conn)?;
        s.account_mode = AccountMode::Google;
        s.google_email = email;
        s.google_folder_access = Some(access.has_scope(SCOPE_FILE));
        settings::save(&conn, &s)?;
        drop(conn);
        status(state)
    })
    .await;
    SIGNING_IN.store(false, Ordering::SeqCst);
    result
}

#[tauri::command]
pub fn google_cancel_sign_in() {
    SIGN_IN_CANCEL.store(true, Ordering::SeqCst);
}

/// Revoke Google's grant, delete the tokens, and fall back to local storage so
/// backups keep working. Cloud copies stay in Drive.
#[tauri::command]
pub async fn google_sign_out(app: AppHandle) -> AppResult<GoogleStatus> {
    blocking(app, |_, state| {
        crate::secrets::retry_refused();
        // Signing out must work even if the keychain refuses to hand over the token to revoke.
        let (access, refresh) = oauth::KeyringStore.load().unwrap_or((oauth::cached_access(), None));
        if let (Ok(client), Some(token)) = (OAuthClient::load(), refresh.or(access.map(|a| a.token))) {
            oauth::revoke(&oauth::http_client(), &client, &token);
        }
        oauth::KeyringStore.clear()?;
        let conn = lock(state)?;
        let mut s = settings::load(&conn)?;
        s.account_mode = AccountMode::Offline;
        s.google_email = None;
        s.google_folder_access = None;
        if s.storage.kind != StorageKind::Local {
            s.storage.kind = StorageKind::Local;
            s.storage.location = None;
        }
        settings::save(&conn, &s)?;
        drop(conn);
        status(state)
    })
    .await
}

// ------------------------------------------------------------------ sync

fn running_ids(app: &AppHandle) -> HashSet<String> {
    crate::launcher::list_running(app).into_iter().map(|r| r.game_id).collect()
}

fn run_sync(app: &AppHandle, state: &AppState) -> AppResult<SyncReport> {
    let ctx = backup_ctx(state)?;
    let rep = cloud::sync_all(&ctx, cloud_of(&ctx)?, &running_ids(app))?;
    if ctx.settings.google_email.is_none() {
        // The address couldn't be read at sign-in (offline, say): fill it in now that Drive answered.
        if let Ok(Some(email)) = crate::storage::drive(&ctx.settings).and_then(|d| d.account_email()) {
            let conn = lock(state)?;
            let mut s = settings::load(&conn)?;
            s.google_email = Some(email);
            settings::save(&conn, &s)?;
        }
    }
    let _ = app.emit("sync://done", &rep);
    Ok(rep)
}

#[tauri::command]
pub async fn sync_now(app: AppHandle) -> AppResult<SyncReport> {
    blocking(app, |app, state| {
        crate::secrets::retry_refused();
        run_sync(app, state)
    })
    .await
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveCheck {
    pub location: String,
    pub millis: u64,
}

/// Write a small file, read it back, compare, delete it. Proves uploads and downloads work.
fn round_trip(remote: &dyn crate::storage::CloudProvider) -> AppResult<()> {
    let key = format!("connection-test-{}.txt", uuid::Uuid::new_v4());
    let body = format!("Games Cloud connection test {key}");
    remote.put_bytes(&key, body.as_bytes())?;
    let back = remote.get_bytes(&key);
    // Clean up even if reading failed.
    let deleted = remote.delete(&key);
    if back? != body.as_bytes() {
        return Err(AppError::Msg("Google Drive returned different data than was uploaded".into()));
    }
    deleted
}

#[tauri::command]
pub async fn test_drive(app: AppHandle) -> AppResult<DriveCheck> {
    blocking(app, |_, state| {
        crate::secrets::retry_refused();
        let s = settings::load(&*lock(state)?)?;
        let remote = crate::storage::drive(&s)?;
        let t = Instant::now();
        round_trip(remote.as_ref())?;
        Ok(DriveCheck { location: crate::storage::CloudProvider::describe(remote.as_ref()), millis: t.elapsed().as_millis() as u64 })
    })
    .await
}

#[tauri::command]
pub fn sync_queue(state: State<AppState>) -> AppResult<Vec<QueueItem>> {
    cloud::queue_list(&*lock(&state)?)
}

#[tauri::command]
pub async fn sync_retry_queue(app: AppHandle) -> AppResult<cloud::QueueReport> {
    blocking(app, |app, state| {
        crate::secrets::retry_refused();
        cloud::retry_now(&*lock(state)?)?;
        let ctx = backup_ctx(state)?;
        let rep = cloud::process_queue(&ctx, cloud_of(&ctx)?)?;
        let _ = app.emit("sync://queue", &rep);
        Ok(rep)
    })
    .await
}

#[tauri::command]
pub fn cloud_attention(state: State<AppState>, game_id: String) -> AppResult<Option<Attention>> {
    cloud::attention(&*lock(&state)?, &game_id)
}

#[tauri::command]
pub async fn resolve_conflict(app: AppHandle, game_id: String, choice: Resolution) -> AppResult<GameSync> {
    blocking(app, move |app, state| {
        if running_ids(app).contains(&game_id) {
            return Err(AppError::Msg("Quit the game before choosing which save to keep".into()));
        }
        let ctx = backup_ctx(state)?;
        let out = cloud::resolve(&ctx, cloud_of(&ctx)?, &game_id, choice)?;
        let _ = app.emit("sync://queue", ());
        Ok(out)
    })
    .await
}

/// Background worker: flushes the offline queue every 30 s and runs a full sync
/// every `syncIntervalMinutes` (and shortly after start-up). Also serves the
/// tray's "Sync Now".
pub fn start_worker(app: &AppHandle) {
    let kick = Arc::new(AtomicBool::new(false));
    {
        use tauri::Listener;
        let k = kick.clone();
        app.listen_any("tray://sync-now", move |_| k.store(true, Ordering::SeqCst));
    }
    let app = app.clone();
    std::thread::Builder::new()
        .name("cloud-sync".into())
        .spawn(move || {
            // None = not yet this run. (Subtracting from Instant::now() panics on Windows soon after boot.)
            let mut last_full: Option<Instant> = None;
            loop {
                for _ in 0..30 {
                    std::thread::sleep(Duration::from_secs(1));
                    if kick.load(Ordering::SeqCst) {
                        break;
                    }
                }
                let state = app.state::<AppState>();
                let Ok(s) = lock(&state).and_then(|c| settings::load(&c)) else { continue };
                if s.storage.kind == StorageKind::Local || !s.onboarding_complete {
                    crate::tray::set_status(&app, "Saves stay on this device");
                    // Answer the tray's Sync Now, or the UI would show "Syncing…" forever.
                    if kick.swap(false, Ordering::SeqCst) {
                        let _ = app.emit("sync://failed", "Nothing to sync to yet. Choose Google Drive in Settings → Account & Cloud.");
                    }
                    continue;
                }
                if cloud::is_syncing() {
                    continue;
                }
                // 0 = "on exit only": no periodic pulls; the queue still flushes and Sync Now works.
                let periodic = s.storage.sync_interval_minutes > 0 && last_full.is_none_or(|t| t.elapsed() >= Duration::from_secs(u64::from(s.storage.sync_interval_minutes) * 60));
                let asked = kick.swap(false, Ordering::SeqCst);
                if asked {
                    crate::secrets::retry_refused();
                }
                let full = asked || periodic;
                let result = if full {
                    last_full = Some(Instant::now());
                    crate::tray::set_status(&app, "Syncing…");
                    run_sync(&app, &state).map(|_| ())
                } else {
                    let pending = lock(&state).and_then(|c| Ok(c.query_row("SELECT count(*) FROM sync_queue", [], |r| r.get::<_, i64>(0))?)).unwrap_or(0);
                    if pending == 0 {
                        if last_full.is_none() {
                            crate::tray::set_status(&app, "Ready to sync");
                        }
                        continue;
                    }
                    backup_ctx(&state).and_then(|ctx| {
                        let rep = cloud::process_queue(&ctx, cloud_of(&ctx)?)?;
                        let _ = app.emit("sync://queue", &rep);
                        Ok(())
                    })
                };
                match result {
                    Ok(()) => {
                        let left = lock(&state).and_then(|c| Ok(c.query_row("SELECT count(*) FROM sync_queue", [], |r| r.get::<_, i64>(0))?)).unwrap_or(0);
                        crate::tray::set_status(&app, &match left {
                            0 => format!("Synced at {}", chrono::Local::now().format("%H:%M")),
                            1 => "1 backup waiting to upload".into(),
                            n => format!("{n} backups waiting to upload"),
                        });
                    }
                    Err(e) => {
                        log::warn!("background sync: {e}");
                        crate::tray::set_status(&app, "Last sync failed");
                        if asked {
                            let _ = app.emit("sync://failed", e.to_string());
                        }
                    }
                }
            }
        })
        .expect("spawn sync worker");
}

// ------------------------------------------------------------------ Sync Pairs

#[tauri::command]
pub async fn list_devices(app: AppHandle) -> AppResult<Vec<pairs::Device>> {
    blocking(app, |_, state| {
        // Refresh from the cloud manifest when it's reachable.
        if let Ok(ctx) = backup_ctx(state) {
            if let Some(c) = &ctx.cloud {
                if let Ok((m, _)) = cloud::read_manifest(c.remote.as_ref()) {
                    store_manifest_devices(&ctx, &m)?;
                }
            }
        }
        pairs::devices(&*lock(state)?)
    })
    .await
}

fn store_manifest_devices(ctx: &Ctx, m: &cloud::Manifest) -> AppResult<()> {
    let conn = ctx.conn()?;
    for (id, d) in &m.devices {
        conn.execute(
            "INSERT INTO devices (id, name, platform, is_self, last_seen) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET name = ?2, platform = ?3, is_self = ?4, last_seen = ?5",
            rusqlite::params![id, d.name, d.platform, (id == &ctx.settings.device_id) as i64, d.last_seen],
        )?;
    }
    Ok(())
}

#[tauri::command]
pub fn list_pairs(state: State<AppState>) -> AppResult<Vec<Pair>> {
    let conn = lock(&state)?;
    let me = settings::load(&conn)?.device_id;
    pairs::list_pairs(&conn, &me)
}

#[tauri::command]
pub fn create_pair(state: State<AppState>, device_id: String) -> AppResult<Vec<Pair>> {
    let conn = lock(&state)?;
    let s = settings::load(&conn)?;
    conn.execute(
        "INSERT INTO devices (id, name, platform, is_self) VALUES (?1, ?2, ?3, 1) ON CONFLICT(id) DO UPDATE SET name = ?2, is_self = 1",
        rusqlite::params![s.device_id, s.device_name, crate::savepaths::current_platform()],
    )?;
    pairs::create_pair(&conn, &s.device_id, &device_id)?;
    pairs::list_pairs(&conn, &s.device_id)
}

#[tauri::command]
pub fn delete_pair(state: State<AppState>, pair_id: String) -> AppResult<Vec<Pair>> {
    let conn = lock(&state)?;
    pairs::delete_pair(&conn, &pair_id)?;
    pairs::list_pairs(&conn, &settings::load(&conn)?.device_id)
}

#[tauri::command]
pub fn share_pair_game(state: State<AppState>, pair_id: String, game_id: String, cloud_key: Option<String>, mapping: Mapping) -> AppResult<Vec<Pair>> {
    let conn = lock(&state)?;
    pairs::share_game(&conn, &pair_id, &game_id, cloud_key.as_deref(), &mapping)?;
    pairs::list_pairs(&conn, &settings::load(&conn)?.device_id)
}

#[tauri::command]
pub fn unshare_pair_game(state: State<AppState>, pair_id: String, game_id: String) -> AppResult<Vec<Pair>> {
    let conn = lock(&state)?;
    pairs::unshare_game(&conn, &pair_id, &game_id)?;
    pairs::list_pairs(&conn, &settings::load(&conn)?.device_id)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudGame {
    pub key: String,
    pub name: String,
    pub devices: Vec<String>,
}

/// Games in the cloud manifest (to link a game whose name differs between devices).
#[tauri::command]
pub async fn cloud_games(app: AppHandle) -> AppResult<Vec<CloudGame>> {
    blocking(app, |_, state| {
        let ctx = backup_ctx(state)?;
        let (m, _) = cloud::read_manifest(cloud_of(&ctx)?.remote.as_ref())?;
        Ok(m.games
            .into_iter()
            .map(|(key, e)| CloudGame { key, name: e.name, devices: e.by_device.values().map(|l| l.device_name.clone()).collect() })
            .collect())
    })
    .await
}

/// The other device's newest snapshot of this game, indexed locally.
fn their_snapshot(ctx: &Ctx, game_id: &str, device_id: &str, key: Option<&str>) -> AppResult<String> {
    let cloud = cloud_of(ctx)?;
    let key = match key {
        Some(k) => k.to_string(),
        None => cloud::cloud_key(&*ctx.conn()?, game_id)?,
    };
    let (m, _) = cloud::read_manifest(cloud.remote.as_ref())?;
    let entry = m.games.get(&key).ok_or_else(|| AppError::Msg("This game isn't in the cloud yet — sync it on the other device first, or link it to a cloud game".into()))?;
    let l: &Latest = entry
        .by_device
        .get(device_id)
        .or(entry.latest.as_ref().filter(|l| l.device_id == device_id))
        .ok_or_else(|| AppError::Msg("The other device hasn't uploaded saves for this game yet".into()))?;
    cloud::index_remote(ctx, cloud, game_id, l)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MappingSuggestion {
    pub snapshot_id: String,
    pub device_name: String,
    pub created_at: String,
    pub roots: Vec<RootSuggestion>,
}

#[tauri::command]
pub async fn suggest_pair_mapping(app: AppHandle, game_id: String, device_id: String, cloud_key: Option<String>) -> AppResult<MappingSuggestion> {
    blocking(app, move |_, state| {
        let ctx = backup_ctx(state)?;
        let snap = their_snapshot(&ctx, &game_id, &device_id, cloud_key.as_deref())?;
        let meta = crate::backup::load_meta(&ctx, &snap)?;
        let local = crate::savepaths::list(&*ctx.conn()?, &game_id)?;
        Ok(MappingSuggestion { snapshot_id: snap, device_name: meta.device_name.clone(), created_at: meta.created_at.clone(), roots: pairs::suggest(&meta.roots, &meta.files, &local) })
    })
    .await
}

#[tauri::command]
pub async fn dry_run_pair(app: AppHandle, game_id: String, device_id: String, cloud_key: Option<String>, mapping: Mapping) -> AppResult<DryRun> {
    blocking(app, move |_, state| {
        let ctx = backup_ctx(state)?;
        let snap = their_snapshot(&ctx, &game_id, &device_id, cloud_key.as_deref())?;
        pairs::dry_run(&ctx, &snap, &mapping)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drive::{DriveProvider, DriveRoot};
    use crate::fake_drive::{AppDataOnly, FakeDrive};

    #[test]
    fn drive_check_leaves_nothing_behind() {
        let fake = FakeDrive::start(&["tok-1"]);
        let d = DriveProvider::with_api(Arc::new(AppDataOnly), DriveRoot::AppData, &fake.url);
        round_trip(&d).unwrap();
        assert!(!fake.names().iter().any(|n| n.starts_with("connection-test")));
        fake.set_offline(true);
        assert!(round_trip(&d).is_err());
    }
}
