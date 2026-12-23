//! Commands for collections, tags, notes, screenshots, save branches and "Copy to folder".

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::branches::{self, Branch};
use crate::commands::{backup_ctx, blocking, lock};
use crate::error::{AppError, AppResult};
use crate::library::{self, Organized, Screenshot};
use crate::state::AppState;

#[tauri::command]
pub fn organized(state: State<AppState>) -> AppResult<Organized> {
    library::organized(&*lock(&state)?)
}

#[tauri::command]
pub fn create_collection(state: State<AppState>, name: String, game_id: Option<String>) -> AppResult<Organized> {
    library::create_collection(&*lock(&state)?, &name, game_id.as_deref())
}

#[tauri::command]
pub fn rename_collection(state: State<AppState>, id: String, name: String) -> AppResult<Organized> {
    library::rename_collection(&*lock(&state)?, &id, &name)
}

#[tauri::command]
pub fn delete_collection(state: State<AppState>, id: String) -> AppResult<Organized> {
    library::delete_collection(&*lock(&state)?, &id)
}

#[tauri::command]
pub fn set_in_collection(state: State<AppState>, id: String, game_id: String, member: bool) -> AppResult<Organized> {
    library::set_in_collection(&*lock(&state)?, &id, &game_id, member)
}

#[tauri::command]
pub fn set_tags(state: State<AppState>, game_id: String, tags: Vec<String>) -> AppResult<Organized> {
    library::set_tags(&mut *lock(&state)?, &game_id, &tags)
}

#[tauri::command]
pub fn get_note(state: State<AppState>, game_id: String) -> AppResult<String> {
    library::note(&*lock(&state)?, &game_id)
}

#[tauri::command]
pub fn set_note(state: State<AppState>, game_id: String, body: String) -> AppResult<()> {
    library::set_note(&*lock(&state)?, &game_id, &body)
}

// ------------------------------------------------------------------ screenshots

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gallery {
    pub added: usize,
    pub shots: Vec<Screenshot>,
}

#[tauri::command]
pub fn list_screenshots(state: State<AppState>, game_id: String) -> AppResult<Vec<Screenshot>> {
    library::list_shots(&*lock(&state)?, &state.data_dir, &game_id)
}

#[tauri::command]
pub async fn add_screenshots(app: AppHandle, game_id: String, paths: Vec<PathBuf>) -> AppResult<Gallery> {
    blocking(app, move |state| {
        let conn = state.db.lock().map_err(|_| AppError::Msg("db lock poisoned".into()))?;
        let added = library::add_shots(&conn, &state.data_dir, &game_id, &paths)?;
        Ok(Gallery { added, shots: library::list_shots(&conn, &state.data_dir, &game_id)? })
    })
    .await
}

#[tauri::command]
pub async fn import_steam_screenshots(app: AppHandle, game_id: String) -> AppResult<Gallery> {
    blocking(app, move |state| {
        let root = crate::stores::default_roots().steam_root.ok_or_else(|| AppError::Msg("Steam isn't installed on this device".into()))?;
        let conn = state.db.lock().map_err(|_| AppError::Msg("db lock poisoned".into()))?;
        let added = library::import_steam(&conn, &state.data_dir, &root, &game_id)?;
        Ok(Gallery { added, shots: library::list_shots(&conn, &state.data_dir, &game_id)? })
    })
    .await
}

#[tauri::command]
pub fn delete_screenshot(state: State<AppState>, id: String) -> AppResult<()> {
    library::delete_shot(&*lock(&state)?, &state.data_dir, &id)
}

// ------------------------------------------------------------------ save branches

/// The game would write its own saves back over the other playthrough when it quits.
fn not_running(app: &AppHandle, game_id: &str) -> AppResult<()> {
    if crate::launcher::list_running(app).iter().any(|r| r.game_id == game_id) {
        return Err(AppError::Msg("Quit the game before changing playthroughs".into()));
    }
    Ok(())
}

#[tauri::command]
pub async fn list_branches(app: AppHandle, game_id: String) -> AppResult<Vec<Branch>> {
    blocking(app, move |state| branches::list(&backup_ctx(state)?, &game_id)).await
}

#[tauri::command]
pub async fn create_branch(app: AppHandle, game_id: String, name: String) -> AppResult<Vec<Branch>> {
    let handle = app.clone();
    blocking(app, move |state| {
        not_running(&handle, &game_id)?;
        let out = branches::create(&backup_ctx(state)?, &game_id, &name)?;
        let _ = handle.emit("sync://queue", ());
        Ok(out)
    })
    .await
}

#[tauri::command]
pub async fn switch_branch(app: AppHandle, game_id: String, id: String) -> AppResult<Vec<Branch>> {
    let handle = app.clone();
    blocking(app, move |state| {
        not_running(&handle, &game_id)?;
        let out = branches::switch(&backup_ctx(state)?, &id)?;
        let _ = handle.emit("sync://queue", ());
        Ok(out)
    })
    .await
}

#[tauri::command]
pub async fn rename_branch(app: AppHandle, id: String, name: String) -> AppResult<Vec<Branch>> {
    blocking(app, move |state| branches::rename(&backup_ctx(state)?, &id, &name)).await
}

#[tauri::command]
pub async fn delete_branch(app: AppHandle, id: String) -> AppResult<Vec<Branch>> {
    blocking(app, move |state| branches::delete(&backup_ctx(state)?, &id)).await
}

// ------------------------------------------------------------------ copy to folder

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Copied {
    pub path: String,
    pub files: usize,
}

/// Unpack a snapshot into a new folder in Downloads; the live saves aren't touched.
#[tauri::command]
pub async fn copy_snapshot_to_folder(app: AppHandle, id: String) -> AppResult<Copied> {
    let base: PathBuf = app.path().download_dir().map_err(|e| AppError::Msg(format!("Couldn't find your Downloads folder: {e}")))?;
    blocking(app, move |state| {
        let ctx = backup_ctx(state)?;
        let dest = crate::backup::default_copy_dir(&ctx, &id, Path::new(&base))?;
        let (path, files) = crate::backup::copy_to_folder(&ctx, &id, &dest)?;
        Ok(Copied { path: path.to_string_lossy().into_owned(), files })
    })
    .await
}
