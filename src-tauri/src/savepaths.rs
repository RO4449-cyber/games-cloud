//! Save and config locations per game (`game_paths` table). Saves and configs are
//! stored separately so a restore — and cross-device sync in Phase 4 — can skip
//! display/graphics configs.

use std::path::Path;

use rusqlite::{params, Connection};
use serde::Serialize;

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GamePath {
    pub id: String,
    pub game_id: String,
    pub kind: String, // save | config
    pub path: String,
    pub platform: String,
    pub origin: String, // manual | ludusavi
    pub exists: bool,
}

pub fn current_platform() -> &'static str {
    if cfg!(target_os = "macos") { "macos" } else if cfg!(windows) { "windows" } else { "linux" }
}

pub fn list(conn: &Connection, game_id: &str) -> AppResult<Vec<GamePath>> {
    let mut stmt = conn.prepare(
        "SELECT id, game_id, kind, path, platform, origin FROM game_paths WHERE game_id = ?1 ORDER BY kind DESC, path",
    )?;
    let rows = stmt
        .query_map([game_id], |r| {
            let path: String = r.get(3)?;
            Ok(GamePath {
                id: r.get(0)?,
                game_id: r.get(1)?,
                kind: r.get(2)?,
                exists: Path::new(&path).exists(),
                path,
                platform: r.get(4)?,
                origin: r.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Add a path (idempotent per game/kind/path). Paths must be absolute.
pub fn add(conn: &Connection, game_id: &str, kind: &str, path: &str, platform: &str, origin: &str) -> AppResult<()> {
    if kind != "save" && kind != "config" {
        return Err(AppError::Msg(format!("Unknown path kind '{kind}'")));
    }
    let path = path.trim().trim_end_matches(['/', '\\']);
    if path.is_empty() || !Path::new(path).is_absolute() {
        return Err(AppError::Msg("Save paths must be absolute".into()));
    }
    conn.execute(
        "INSERT OR IGNORE INTO game_paths (id, game_id, kind, path, platform, origin) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![uuid::Uuid::new_v4().to_string(), game_id, kind, path, platform, origin],
    )?;
    Ok(())
}

pub fn set_kind(conn: &Connection, id: &str, kind: &str) -> AppResult<()> {
    if kind != "save" && kind != "config" {
        return Err(AppError::Msg(format!("Unknown path kind '{kind}'")));
    }
    conn.execute("UPDATE OR IGNORE game_paths SET kind = ?2 WHERE id = ?1", params![id, kind])?;
    Ok(())
}

pub fn remove(conn: &Connection, id: &str) -> AppResult<()> {
    // The user's choice: automatic detection must not add it back.
    conn.execute("UPDATE games SET saves_managed = 1 WHERE id = (SELECT game_id FROM game_paths WHERE id = ?1)", [id])?;
    conn.execute("DELETE FROM game_paths WHERE id = ?1", [id])?;
    Ok(())
}
