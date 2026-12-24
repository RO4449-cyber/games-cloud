//! Finds save locations by itself, so backups work without any setup.
//!
//! Runs after a library scan, after a game is added or edited, and after a play
//! session (many games only create their save folder on first launch). It adds
//! folders that exist and that the Ludusavi database lists for that game. Once a
//! game has locations, or the user has changed them, it is left alone.

use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::error::{AppError, AppResult};
use crate::games::{self, Game};
use crate::ludusavi::{self, Detection, Manifest, Suggestion};
use crate::savepaths::{self, GamePath};
use crate::settings;
use crate::state::AppState;
use crate::wine::{self, Bottle};

/// Re-check the database for changes about once a week.
const MAX_AGE_DAYS: i64 = 7;
/// Bigger than this and it's probably not just saves; leave the choice to the user.
const MAX_BYTES: u64 = 500 * 1024 * 1024;
const MAX_FILES: usize = 5000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundSaves {
    pub game_id: String,
    pub game_name: String,
    pub locations: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoReport {
    /// Games that had no save locations and were looked at.
    pub checked: usize,
    pub found: Vec<FoundSaves>,
    /// A backup is about to run anyway, so the UI needn't offer one.
    pub backup_follows: bool,
}

/// Install folder guess for Ludusavi's `<base>`.
fn install_base(exec: &Path) -> Option<PathBuf> {
    let s = exec.to_string_lossy().replace('\\', "/");
    if let Some(i) = s.find("steamapps/common/") {
        let end = i + "steamapps/common/".len();
        let folder = s[end..].split('/').next()?;
        return Some(PathBuf::from(format!("{}{folder}", &s[..end])));
    }
    exec.parent().map(Path::to_path_buf)
}

/// Look a game up in the database and resolve its save locations on this machine.
pub fn detect(manifest: &Manifest, game: &Game, bottle: Option<&Bottle>) -> Detection {
    let Some((name, entry)) = ludusavi::find(manifest, &game.name, game.steam_app_id.as_deref()) else {
        return Detection { manifest_name: None, suggestions: vec![], unresolved: vec![] };
    };
    let store = match game.source.as_str() {
        "steam" => Some("steam"),
        "gog" => Some("gog"),
        _ => None,
    };
    let install = game.install_dir.as_deref().filter(|d| !d.is_empty()).map(PathBuf::from);
    let ctx = match bottle {
        Some(b) => {
            let prefix = Path::new(&b.path);
            let base = game.exec_path.as_deref().map(|e| wine::to_host_path(prefix, e)).and_then(|p| install_base(&p));
            ludusavi::Context::wine(prefix, store, install.or(base))
        }
        None => ludusavi::Context::native(store, install.or_else(|| game.exec_path.as_deref().and_then(|e| install_base(Path::new(e))))),
    };
    let (suggestions, unresolved) = ludusavi::resolve(entry, &ctx);
    Detection { manifest_name: Some(name.clone()), suggestions, unresolved }
}

pub fn bottle_of(conn: &Connection, g: &Game) -> AppResult<Option<Bottle>> {
    match (&g.source[..], &g.bottle_id) {
        ("wine", Some(id)) => Ok(Some(wine::get(conn, id)?)),
        _ => Ok(None),
    }
}

/// True when the folder is small enough to be saves. Stops counting at the limit.
fn modest_size(path: &Path) -> bool {
    let (mut bytes, mut files) = (0u64, 0usize);
    for e in walkdir::WalkDir::new(path).into_iter().flatten().filter(|e| e.file_type().is_file()) {
        bytes += e.metadata().map(|m| m.len()).unwrap_or(0);
        files += 1;
        if bytes > MAX_BYTES || files > MAX_FILES {
            return false;
        }
    }
    true
}

/// Folders that must never be backed up whole: shared by many apps, or the game itself.
fn too_broad(path: &Path, install: Option<&Path>, protected: &[PathBuf]) -> bool {
    // `starts_with` also covers equality, so this rejects the folder itself and any parent of it.
    path.components().count() < 4 || install.is_some_and(|i| i.starts_with(path)) || protected.iter().any(|p| p.starts_with(path))
}

/// Folders shared by many apps.
fn protected(bottle: Option<&Bottle>) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> =
        [dirs::home_dir(), dirs::document_dir(), dirs::config_dir(), dirs::data_dir(), dirs::data_local_dir(), dirs::preference_dir()].into_iter().flatten().collect();
    if let Some(b) = bottle {
        let c = ludusavi::Context::wine(Path::new(&b.path), None, None);
        all.extend([c.win_app_data, c.win_local_app_data, c.win_local_app_data_low, c.win_documents, c.win_public, c.win_program_data]);
    }
    all
}

/// What can be added without asking. Empty unless there's a save folder, not just configs.
fn safe_to_add(d: &Detection, game: &Game, bottle: Option<&Bottle>) -> Vec<Suggestion> {
    let protected = protected(bottle);
    let install = game.install_dir.as_deref().filter(|d| !d.is_empty()).map(Path::new);
    let ok: Vec<Suggestion> = d
        .suggestions
        .iter()
        .filter(|s| s.exists && !too_broad(Path::new(&s.path), install, &protected) && modest_size(Path::new(&s.path)))
        .cloned()
        .collect();
    without_overlaps(ok)
}

/// Keep folders apart. A config folder around the saves (Stardew Valley has one) would store
/// them twice, and restoring it could put old saves over newer ones. Saves win.
fn without_overlaps(mut all: Vec<Suggestion>) -> Vec<Suggestion> {
    // Saves first, outer folders before the ones inside them.
    all.sort_by_key(|s| (s.kind != "save", Path::new(&s.path).components().count()));
    let mut keep: Vec<Suggestion> = vec![];
    for s in all {
        let p = Path::new(&s.path);
        if !keep.iter().any(|k| p.starts_with(&k.path) || Path::new(&k.path).starts_with(p)) {
            keep.push(s);
        }
    }
    if keep.iter().any(|s| s.kind == "save") { keep } else { vec![] }
}

/// Games this may still help: no locations yet, and the user hasn't managed them.
fn candidates(conn: &Connection, only: Option<&str>) -> AppResult<Vec<Game>> {
    let mut stmt = conn.prepare(
        "SELECT id FROM games g WHERE saves_managed = 0 AND (?1 IS NULL OR id = ?1)
           AND NOT EXISTS (SELECT 1 FROM game_paths p WHERE p.game_id = g.id)",
    )?;
    let ids = stmt.query_map([only], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    ids.iter().map(|id| games::get(conn, id)).collect()
}

/// Detect and add locations. Files are only read here, never changed.
pub fn apply(db: &std::sync::Mutex<Connection>, manifest: &Manifest, only: Option<&str>) -> AppResult<AutoReport> {
    let lock = || db.lock().map_err(|_| AppError::Msg("db lock poisoned".into()));
    let games: Vec<(Game, Option<Bottle>)> = {
        let conn = lock()?;
        // A game whose bottle is gone is skipped rather than failing the rest.
        candidates(&conn, only)?.into_iter().filter_map(|g| bottle_of(&conn, &g).ok().map(|b| (g, b))).collect()
    };
    let mut rep = AutoReport { checked: games.len(), found: vec![], backup_follows: false };
    for (game, bottle) in games {
        // Slow part (globbing, sizing folders) without holding the database.
        let add = safe_to_add(&detect(manifest, &game, bottle.as_ref()), &game, bottle.as_ref());
        if add.is_empty() {
            continue;
        }
        let conn = lock()?;
        // The user may have edited or removed the game in the meantime.
        if candidates(&conn, Some(&game.id))?.is_empty() {
            continue;
        }
        let platform = if game.source == "wine" { "wine" } else { savepaths::current_platform() };
        for s in &add {
            savepaths::add(&conn, &game.id, &s.kind, &s.path, platform, "ludusavi")?;
        }
        let locations = savepaths::list(&conn, &game.id)?.iter().filter(|p: &&GamePath| p.kind == "save").count();
        rep.found.push(FoundSaves { game_id: game.id, game_name: game.name, locations });
    }
    Ok(rep)
}

/// Where this game will keep its saves, for a game that is installed but hasn't created
/// the folder yet. Only for games with saves in the cloud, so those can be placed.
/// Adds it only when the database names exactly one place. True if it was added.
pub fn expect(db: &std::sync::Mutex<Connection>, manifest: &Manifest, game_id: &str) -> AppResult<bool> {
    let lock = || db.lock().map_err(|_| AppError::Msg("db lock poisoned".into()));
    let (game, bottle) = {
        let conn = lock()?;
        let Some(g) = candidates(&conn, Some(game_id))?.pop() else { return Ok(false) };
        let b = bottle_of(&conn, &g)?;
        (g, b)
    };
    let saves: Vec<Suggestion> = detect(manifest, &game, bottle.as_ref()).suggestions.into_iter().filter(|s| s.kind == "save").collect();
    let [only] = &saves[..] else { return Ok(false) };
    // Rebuilt from its parts, so Windows gets backslashes throughout.
    let path: PathBuf = Path::new(&only.path).components().collect();
    let install = game.install_dir.as_deref().filter(|d| !d.is_empty()).map(Path::new);
    if only.exists || too_broad(&path, install, &protected(bottle.as_ref())) {
        return Ok(false);
    }
    let platform = if game.source == "wine" { "wine" } else { savepaths::current_platform() };
    savepaths::add(&*lock()?, game_id, "save", &path.to_string_lossy(), platform, "ludusavi")?;
    Ok(true)
}

/// One at a time, so two triggers don't download the database twice.
static GATE: std::sync::LazyLock<tauri::async_runtime::Mutex<()>> = std::sync::LazyLock::new(Default::default);

fn stale(data_dir: &Path) -> bool {
    let at = ludusavi::status(data_dir).downloaded_at.and_then(|t| chrono::DateTime::parse_from_rfc3339(&t).ok());
    at.is_none_or(|t| (chrono::Utc::now() - t.to_utc()).num_days() >= MAX_AGE_DAYS)
}

/// Full run: refresh the database if needed, then look. `only` limits it to one game.
pub async fn run(app: &AppHandle, only: Option<String>) -> AppResult<AutoReport> {
    let _one = GATE.lock().await;
    let state = app.state::<AppState>();
    let waiting = {
        let conn = state.db.lock().map_err(|_| AppError::Msg("db lock poisoned".into()))?;
        candidates(&conn, only.as_deref())?.len()
    };
    if waiting == 0 {
        return Ok(AutoReport::default());
    }
    if stale(&state.data_dir) {
        if let Err(e) = ludusavi::update(&state.data_dir).await {
            // Offline: last week's copy is fine.
            if ludusavi::status(&state.data_dir).downloaded_at.is_none() {
                return Err(e);
            }
            log::warn!("save location database not refreshed: {e}");
        }
    }
    let handle = app.clone();
    let rep = tauri::async_runtime::spawn_blocking(move || {
        let state = handle.state::<AppState>();
        let manifest = ludusavi::load(&state.data_dir)?;
        apply(&state.db, &manifest, only.as_deref())
    })
    .await
    .map_err(|e| AppError::Msg(e.to_string()))??;
    Ok(rep)
}

fn enabled(app: &AppHandle) -> bool {
    app.state::<AppState>().db.lock().ok().and_then(|c| settings::load(&c).ok()).is_some_and(|s| s.library.auto_find_saves && s.onboarding_complete)
}

/// Fire and forget, if the setting is on. Emits `saves://found` when something was added.
pub fn spawn(app: &AppHandle, only: Option<String>) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if !enabled(&app) {
            return;
        }
        let first_time = ludusavi::status(&app.state::<AppState>().data_dir).downloaded_at.is_none();
        match run(&app, only).await {
            Ok(rep) => {
                let cloud = app.state::<AppState>().db.lock().ok().and_then(|c| settings::load(&c).ok()).is_some_and(|s| s.storage.kind != settings::StorageKind::Local);
                let found = !rep.found.is_empty();
                if found {
                    let _ = app.emit("saves://found", AutoReport { backup_follows: cloud, ..rep });
                }
                // Now that saves can be matched, don't wait for the next scheduled sync:
                // on a new device this is what brings the other device's saves over.
                if cloud && (found || first_time) {
                    let _ = app.emit("tray://sync-now", ());
                }
            }
            Err(e) => log::warn!("automatic save detection: {e}"),
        }
    });
}

/// After a first session, before its backup. Uses the database on disk only, so the backup never waits for a download.
pub fn after_session(app: &AppHandle, game_id: &str) {
    let state = app.state::<AppState>();
    if !enabled(app) {
        return;
    }
    let Ok(manifest) = ludusavi::load(&state.data_dir) else { return };
    match apply(&state.db, &manifest, Some(game_id)) {
        Ok(rep) if !rep.found.is_empty() => {
            let _ = app.emit("saves://found", AutoReport { backup_follows: true, ..rep });
        }
        Ok(_) => {}
        Err(e) => log::warn!("save detection after a session: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::NewGame;
    use std::sync::Mutex;

    /// A Wine game keeps the whole test inside a temp folder.
    fn setup(root: &Path) -> (Mutex<Connection>, String) {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::db::migrate(&mut conn).unwrap();
        std::fs::create_dir_all(root.join("drive_c/users/crossover/AppData/Roaming")).unwrap();
        conn.execute("INSERT INTO bottles (id, kind, name, path, detected_at) VALUES ('b', 'wine', 'B', ?1, 'x')", [root.to_string_lossy()]).unwrap();
        let g = games::add(&conn, NewGame { name: "Quest".into(), source: "wine".into(), exec_path: None, bottle_id: Some("b".into()), steam_app_id: None, cover_url: None }).unwrap();
        (Mutex::new(conn), g.id)
    }

    fn manifest(files: &str) -> Manifest {
        ludusavi::parse_yaml(format!("Quest:\n  files:\n{files}").as_bytes()).unwrap()
    }

    const SAVES: &str = "    <winAppData>/Quest/Saves:\n      tags: [save]\n    <winAppData>/Quest/video.ini:\n      tags: [config]\n";

    fn paths(db: &Mutex<Connection>, id: &str) -> Vec<(String, String)> {
        savepaths::list(&db.lock().unwrap(), id).unwrap().into_iter().map(|p| (p.kind, p.origin)).collect()
    }

    #[test]
    fn adds_locations_once_the_game_has_created_them() {
        let tmp = tempfile::tempdir().unwrap();
        let (db, id) = setup(tmp.path());
        let m = manifest(SAVES);
        let rep = apply(&db, &m, None).unwrap();
        assert_eq!((rep.checked, rep.found.len()), (1, 0), "nothing on disk yet, so nothing is added");

        let quest = tmp.path().join("drive_c/users/crossover/AppData/Roaming/Quest");
        std::fs::create_dir_all(quest.join("Saves")).unwrap();
        std::fs::write(quest.join("video.ini"), "w=1").unwrap();
        let rep = apply(&db, &m, Some(&id)).unwrap();
        assert_eq!((rep.found.len(), rep.found[0].locations), (1, 1));
        assert_eq!(paths(&db, &id), vec![("save".into(), "ludusavi".into()), ("config".into(), "ludusavi".into())]);
        assert_eq!(apply(&db, &m, None).unwrap().checked, 0, "a game with locations is left alone");
    }

    #[test]
    fn expects_a_folder_only_when_there_is_one_clear_place() {
        let tmp = tempfile::tempdir().unwrap();
        let (db, id) = setup(tmp.path());
        let two = manifest("    <winAppData>/Quest/Saves:\n      tags: [save]\n    <winLocalAppData>/Quest:\n      tags: [save]\n");
        assert!(!expect(&db, &two, &id).unwrap(), "two possible places");
        assert!(!expect(&db, &manifest("    <winAppData>:\n      tags: [save]\n"), &id).unwrap(), "a shared folder");
        assert!(paths(&db, &id).is_empty());
        assert!(expect(&db, &manifest(SAVES), &id).unwrap());
        assert_eq!(paths(&db, &id), vec![("save".into(), "ludusavi".into())]);
        assert!(!expect(&db, &manifest(SAVES), &id).unwrap(), "already known");
    }

    #[test]
    fn never_brings_back_a_location_the_user_removed() {
        let tmp = tempfile::tempdir().unwrap();
        let (db, id) = setup(tmp.path());
        std::fs::create_dir_all(tmp.path().join("drive_c/users/crossover/AppData/Roaming/Quest/Saves")).unwrap();
        apply(&db, &manifest(SAVES), None).unwrap();
        {
            let c = db.lock().unwrap();
            for p in savepaths::list(&c, &id).unwrap() {
                savepaths::remove(&c, &p.id).unwrap();
            }
        }
        assert_eq!(apply(&db, &manifest(SAVES), None).unwrap().checked, 0);
        assert!(paths(&db, &id).is_empty());
    }

    #[test]
    fn a_config_folder_around_the_saves_is_left_out() {
        let tmp = tempfile::tempdir().unwrap();
        let (db, id) = setup(tmp.path());
        std::fs::create_dir_all(tmp.path().join("drive_c/users/crossover/AppData/Roaming/Quest/Saves/slot1")).unwrap();
        let m = manifest("    <winAppData>/Quest:\n      tags: [config]\n    <winAppData>/Quest/Saves:\n      tags: [save]\n    <winAppData>/Quest/Saves/slot1:\n      tags: [save]\n");
        apply(&db, &m, None).unwrap();
        let got = savepaths::list(&db.lock().unwrap(), &id).unwrap();
        assert_eq!(got.len(), 1);
        assert!(got[0].kind == "save" && std::path::Path::new(&got[0].path).ends_with("Quest/Saves"), "{}", got[0].path);
    }

    #[test]
    fn refuses_shared_folders_and_configs_on_their_own() {
        let tmp = tempfile::tempdir().unwrap();
        let (db, id) = setup(tmp.path());
        std::fs::write(tmp.path().join("drive_c/users/crossover/AppData/Roaming/other-app.txt"), "x").unwrap();
        apply(&db, &manifest("    <winAppData>:\n      tags: [save]\n"), None).unwrap();
        assert!(paths(&db, &id).is_empty(), "all of AppData isn't this game's saves");

        let quest = tmp.path().join("drive_c/users/crossover/AppData/Roaming/Quest");
        std::fs::create_dir_all(&quest).unwrap();
        std::fs::write(quest.join("video.ini"), "w=1").unwrap();
        apply(&db, &manifest(SAVES), None).unwrap();
        assert!(paths(&db, &id).is_empty(), "a config alone would make the game look backed up");

        let install = Path::new("/games/common/Quest");
        assert!(too_broad(install, Some(install), &[]));
        assert!(!too_broad(&install.join("saves"), Some(install), &[]));
    }
}
