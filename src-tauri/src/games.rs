//! Game library persistence: CRUD, launch settings, playtime and sessions.

use std::collections::BTreeMap;

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

pub const SOURCES: &[&str] = &["local", "steam", "gog", "epic", "wine"];
pub const BACKENDS: &[&str] = &["d3dmetal", "dxvk", "dxmt", "wined3d"];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Game {
    pub id: String,
    pub name: String,
    pub source: String,
    pub exec_path: Option<String>,
    pub working_dir: Option<String>,
    pub launch_args: String,
    pub env: BTreeMap<String, String>,
    pub bottle_id: Option<String>,
    pub graphics_backend: Option<String>,
    pub steam_app_id: Option<String>,
    pub sgdb_id: Option<i64>,
    pub cover_url: Option<String>,
    pub hero_url: Option<String>,
    pub logo_url: Option<String>,
    pub playtime_seconds: i64,
    pub last_played_at: Option<String>,
    pub last_backup_at: Option<String>,
    pub sync_status: String,
    pub favorite: bool,
    pub created_at: String,
    pub store_id: Option<String>,
    pub install_dir: Option<String>,
    pub origin: String,
    /// Playtime Steam reports, already included in `playtime_seconds`. 0 when there is none.
    pub steam_seconds: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewGame {
    pub name: String,
    pub source: String,
    pub exec_path: Option<String>,
    pub bottle_id: Option<String>,
    pub steam_app_id: Option<String>,
    pub cover_url: Option<String>,
}

/// Full editable launch settings. Every field is written as given.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameUpdate {
    pub name: String,
    pub source: String,
    pub exec_path: Option<String>,
    pub working_dir: Option<String>,
    pub launch_args: String,
    pub env: BTreeMap<String, String>,
    pub bottle_id: Option<String>,
    pub graphics_backend: Option<String>,
    pub steam_app_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaySession {
    pub id: String,
    pub game_id: String,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub exit_code: Option<i64>,
    pub crashed: bool,
    pub tracked: bool,
    pub log_path: Option<String>,
}

/// Playtime is our own count, or Steam's plus whatever was played here since Steam last reported,
/// whichever is higher. Last played is the later of the two.
const COLS: &str = "id, name, source, exec_path, working_dir, launch_args, env_json, bottle_id, graphics_backend, \
                    steam_app_id, sgdb_id, cover_url, hero_url, logo_url, \
                    MAX(playtime_seconds, steam_seconds + playtime_seconds - steam_own_base), \
                    NULLIF(MAX(COALESCE(last_played_at, ''), COALESCE(steam_last_played, '')), ''), \
                    last_backup_at, sync_status, favorite, created_at, store_id, install_dir, origin, steam_seconds";

fn from_row(r: &Row) -> rusqlite::Result<Game> {
    let env_json: String = r.get(6)?;
    Ok(Game {
        id: r.get(0)?,
        name: r.get(1)?,
        source: r.get(2)?,
        exec_path: r.get(3)?,
        working_dir: r.get(4)?,
        launch_args: r.get(5)?,
        env: serde_json::from_str(&env_json).unwrap_or_default(),
        bottle_id: r.get(7)?,
        graphics_backend: r.get(8)?,
        steam_app_id: r.get(9)?,
        sgdb_id: r.get(10)?,
        cover_url: r.get(11)?,
        hero_url: r.get(12)?,
        logo_url: r.get(13)?,
        playtime_seconds: r.get(14)?,
        last_played_at: r.get(15)?,
        last_backup_at: r.get(16)?,
        sync_status: r.get(17)?,
        favorite: r.get::<_, i64>(18)? != 0,
        created_at: r.get(19)?,
        store_id: r.get(20)?,
        install_dir: r.get(21)?,
        origin: r.get(22)?,
        steam_seconds: r.get(23)?,
    })
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

/// Trim, and turn empty strings into None.
fn clean(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn validate(name: &str, source: &str, backend: Option<&str>) -> AppResult<()> {
    if name.trim().is_empty() {
        return Err(AppError::Msg("Game name is required".into()));
    }
    if !SOURCES.contains(&source) {
        return Err(AppError::Msg(format!("Unknown source '{source}'")));
    }
    if let Some(b) = backend {
        if !BACKENDS.contains(&b) {
            return Err(AppError::Msg(format!("Unknown graphics backend '{b}'")));
        }
    }
    Ok(())
}

pub fn list(conn: &Connection) -> AppResult<Vec<Game>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLS} FROM games ORDER BY favorite DESC, COALESCE(NULLIF(MAX(COALESCE(last_played_at, ''), COALESCE(steam_last_played, '')), ''), created_at) DESC"
    ))?;
    let rows = stmt.query_map([], from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn get(conn: &Connection, id: &str) -> AppResult<Game> {
    conn.query_row(&format!("SELECT {COLS} FROM games WHERE id = ?1"), [id], from_row)
        .optional()?
        .ok_or_else(|| AppError::Msg("Game not found".into()))
}

pub fn add(conn: &Connection, g: NewGame) -> AppResult<Game> {
    validate(&g.name, &g.source, None)?;
    let id = uuid::Uuid::new_v4().to_string();
    let now = now();
    conn.execute(
        "INSERT INTO games (id, name, source, exec_path, bottle_id, steam_app_id, cover_url, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
        params![id, g.name.trim(), g.source, clean(g.exec_path), clean(g.bottle_id), clean(g.steam_app_id), clean(g.cover_url), now],
    )?;
    get(conn, &id)
}

pub fn update(conn: &Connection, id: &str, u: GameUpdate) -> AppResult<Game> {
    let backend = clean(u.graphics_backend);
    validate(&u.name, &u.source, backend.as_deref())?;
    let env: BTreeMap<String, String> =
        u.env.into_iter().map(|(k, v)| (k.trim().to_string(), v)).filter(|(k, _)| !k.is_empty()).collect();
    let n = conn.execute(
        "UPDATE games SET name = ?2, source = ?3, exec_path = ?4, working_dir = ?5, launch_args = ?6, env_json = ?7,
                bottle_id = ?8, graphics_backend = ?9, steam_app_id = ?10, updated_at = ?11
         WHERE id = ?1",
        params![
            id,
            u.name.trim(),
            u.source,
            clean(u.exec_path),
            clean(u.working_dir),
            u.launch_args.trim(),
            serde_json::to_string(&env)?,
            clean(u.bottle_id),
            backend,
            clean(u.steam_app_id),
            now()
        ],
    )?;
    if n == 0 {
        return Err(AppError::Msg("Game not found".into()));
    }
    get(conn, id)
}

pub fn set_artwork(conn: &Connection, id: &str, sgdb_id: Option<i64>, cover: Option<String>, hero: Option<String>, logo: Option<String>) -> AppResult<Game> {
    conn.execute(
        "UPDATE games SET sgdb_id = ?2, cover_url = ?3, hero_url = ?4, logo_url = ?5, updated_at = ?6 WHERE id = ?1",
        params![id, sgdb_id, cover, hero, logo, now()],
    )?;
    get(conn, id)
}

pub fn delete(conn: &Connection, id: &str) -> AppResult<()> {
    // Remember removed store games so the library scanner doesn't re-add them.
    conn.execute(
        "INSERT OR IGNORE INTO scan_ignores (source, store_id)
         SELECT source, store_id FROM games WHERE id = ?1 AND store_id IS NOT NULL",
        [id],
    )?;
    conn.execute("DELETE FROM games WHERE id = ?1", [id])?;
    Ok(())
}

pub fn set_favorite(conn: &Connection, id: &str, favorite: bool) -> AppResult<Game> {
    conn.execute(
        "UPDATE games SET favorite = ?2, updated_at = ?3 WHERE id = ?1",
        params![id, favorite as i64, now()],
    )?;
    get(conn, id)
}

// ------------------------------------------------------------------ sessions

pub fn start_session(conn: &Connection, game_id: &str, tracked: bool, log_path: Option<&str>) -> AppResult<String> {
    let id = uuid::Uuid::new_v4().to_string();
    let now = now();
    conn.execute(
        "INSERT INTO play_sessions (id, game_id, started_at, tracked, log_path) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, game_id, now, tracked as i64, log_path],
    )?;
    conn.execute("UPDATE games SET last_played_at = ?2 WHERE id = ?1", params![game_id, now])?;
    Ok(id)
}

/// Close a session and add its duration to the game's playtime. `None` means the game
/// was never seen running, so its length is unknown.
pub fn end_session(conn: &Connection, session_id: &str, game_id: &str, duration_secs: Option<i64>, exit_code: Option<i32>, crashed: bool) -> AppResult<()> {
    let ended = chrono::Utc::now();
    let now = ended.to_rfc3339();
    // A store can take a while to start the game. Count from when it was really running, so
    // the session's times agree with the playtime.
    let started = duration_secs.map(|d| (ended - chrono::Duration::seconds(d.max(0))).to_rfc3339());
    conn.execute(
        "UPDATE play_sessions SET ended_at = ?2, exit_code = ?3, crashed = ?4, started_at = COALESCE(?5, started_at), tracked = ?6 WHERE id = ?1",
        params![session_id, now, exit_code, crashed as i64, started, started.is_some() as i64],
    )?;
    conn.execute(
        "UPDATE games SET playtime_seconds = playtime_seconds + ?2, last_played_at = ?3 WHERE id = ?1",
        params![game_id, duration_secs.unwrap_or(0).max(0), now],
    )?;
    Ok(())
}

/// Sessions left open by an app crash or force-quit are closed without adding playtime.
pub fn close_orphan_sessions(conn: &Connection) -> AppResult<usize> {
    Ok(conn.execute("UPDATE play_sessions SET ended_at = started_at WHERE ended_at IS NULL", [])?)
}

pub fn sessions(conn: &Connection, game_id: &str, limit: u32) -> AppResult<Vec<PlaySession>> {
    let mut stmt = conn.prepare(
        "SELECT id, game_id, started_at, ended_at, exit_code, crashed, tracked, log_path FROM play_sessions
         WHERE game_id = ?1 ORDER BY started_at DESC LIMIT ?2",
    )?;
    let rows = stmt
        .query_map(params![game_id, limit], |r| {
            Ok(PlaySession {
                id: r.get(0)?,
                game_id: r.get(1)?,
                started_at: r.get(2)?,
                ended_at: r.get(3)?,
                exit_code: r.get(4)?,
                crashed: r.get::<_, i64>(5)? != 0,
                tracked: r.get::<_, i64>(6)? != 0,
                log_path: r.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::db::migrate(&mut conn).unwrap();
        conn
    }

    fn new(name: &str, source: &str) -> NewGame {
        NewGame { name: name.into(), source: source.into(), exec_path: None, bottle_id: None, steam_app_id: None, cover_url: None }
    }

    #[test]
    fn add_list_delete() {
        let conn = db();
        let g = add(&conn, new(" Stardew Valley ", "local")).unwrap();
        assert_eq!(g.name, "Stardew Valley");
        assert_eq!(list(&conn).unwrap().len(), 1);
        assert!(set_favorite(&conn, &g.id, true).unwrap().favorite);
        delete(&conn, &g.id).unwrap();
        assert!(list(&conn).unwrap().is_empty());
        assert!(add(&conn, new("x", "bogus")).is_err());
    }

    #[test]
    fn update_and_sessions() {
        let conn = db();
        let g = add(&conn, new("Hades", "wine")).unwrap();
        let mut env = BTreeMap::new();
        env.insert(" DXVK_HUD ".into(), "1".into());
        env.insert("".into(), "dropped".into());
        let u = update(&conn, &g.id, GameUpdate {
            name: "Hades II".into(), source: "wine".into(), exec_path: Some("  ".into()), working_dir: None,
            launch_args: " -windowed ".into(), env, bottle_id: None, graphics_backend: Some("dxvk".into()), steam_app_id: None,
        }).unwrap();
        assert_eq!(u.name, "Hades II");
        assert_eq!(u.exec_path, None);
        assert_eq!(u.launch_args, "-windowed");
        assert_eq!(u.env.get("DXVK_HUD").map(String::as_str), Some("1"));
        assert_eq!(u.env.len(), 1);

        let bad = GameUpdate { name: "x".into(), source: "wine".into(), exec_path: None, working_dir: None, launch_args: String::new(),
            env: BTreeMap::new(), bottle_id: None, graphics_backend: Some("vulkan9000".into()), steam_app_id: None };
        assert!(update(&conn, &g.id, bad).is_err());

        let s = start_session(&conn, &g.id, true, None).unwrap();
        end_session(&conn, &s, &g.id, Some(125), Some(0), false).unwrap();
        let spans = crate::stats::history(&conn).unwrap();
        let t = |x: &str| chrono::DateTime::parse_from_rfc3339(x).unwrap();
        assert_eq!((t(&spans[0].ended_at) - t(&spans[0].started_at)).num_seconds(), 125, "session times match the playtime");
        let unseen = start_session(&conn, &g.id, true, None).unwrap();
        end_session(&conn, &unseen, &g.id, None, None, false).unwrap();
        assert_eq!(crate::stats::history(&conn).unwrap().len(), 1, "a game that never appeared isn't counted");
        let s2 = start_session(&conn, &g.id, true, None).unwrap();
        assert_eq!(close_orphan_sessions(&conn).unwrap(), 1);
        let all = sessions(&conn, &g.id, 10).unwrap();
        assert_eq!(all.len(), 3);
        assert!(all.iter().any(|x| x.id == s2 && x.ended_at.is_some()));
        assert_eq!(get(&conn, &g.id).unwrap().playtime_seconds, 125);
    }
}
