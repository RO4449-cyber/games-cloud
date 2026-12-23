//! What the user adds around a game: collections, tags, notes and screenshots.
//! All of it stays on this device; none of it touches game files.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::error::{AppError, AppResult};

const MAX_NAME: usize = 40;
const MAX_TAGS: usize = 12;
const MAX_NOTE: usize = 100_000;
const MAX_IMAGE: u64 = 50 << 20;
/// Newest Steam screenshots taken per import, so a huge folder doesn't fill the disk at once.
const STEAM_BATCH: usize = 100;

fn msg(s: impl Into<String>) -> AppError {
    AppError::Msg(s.into())
}

fn clean(name: &str, what: &str) -> AppResult<String> {
    let n = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if n.is_empty() {
        return Err(msg(format!("{what} needs a name")));
    }
    if n.chars().count() > MAX_NAME {
        return Err(msg(format!("{what} names can be up to {MAX_NAME} characters")));
    }
    Ok(n)
}

// ------------------------------------------------------------------ collections + tags

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Collection {
    pub id: String,
    pub name: String,
    pub game_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Organized {
    pub collections: Vec<Collection>,
    /// Game id → its tags, alphabetical.
    pub tags: BTreeMap<String, Vec<String>>,
}

pub fn organized(conn: &Connection) -> AppResult<Organized> {
    let mut collections = conn
        .prepare("SELECT id, name FROM collections ORDER BY name COLLATE NOCASE")?
        .query_map([], |r| Ok(Collection { id: r.get(0)?, name: r.get(1)?, game_ids: vec![] }))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut stmt = conn.prepare("SELECT game_id FROM collection_games WHERE collection_id = ?1 ORDER BY added_at")?;
    for c in &mut collections {
        c.game_ids = stmt.query_map([&c.id], |r| r.get(0))?.collect::<Result<_, _>>()?;
    }
    let mut tags: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut stmt = conn.prepare("SELECT game_id, tag FROM game_tags ORDER BY tag COLLATE NOCASE")?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (g, t) = row?;
        tags.entry(g).or_default().push(t);
    }
    Ok(Organized { collections, tags })
}

fn taken(conn: &Connection, name: &str, except: &str) -> AppResult<()> {
    let hit: Option<String> = conn
        .query_row("SELECT name FROM collections WHERE name = ?1 COLLATE NOCASE AND id != ?2", [name, except], |r| r.get(0))
        .optional()?;
    match hit {
        Some(n) => Err(msg(format!("You already have a collection called {n}"))),
        None => Ok(()),
    }
}

pub fn create_collection(conn: &Connection, name: &str, game_id: Option<&str>) -> AppResult<Organized> {
    let name = clean(name, "A collection")?;
    taken(conn, &name, "")?;
    let id = uuid::Uuid::new_v4().to_string();
    conn.execute("INSERT INTO collections (id, name, created_at) VALUES (?1, ?2, ?3)", params![id, name, now()])?;
    match game_id {
        Some(g) => set_in_collection(conn, &id, g, true),
        None => organized(conn),
    }
}

pub fn rename_collection(conn: &Connection, id: &str, name: &str) -> AppResult<Organized> {
    let name = clean(name, "A collection")?;
    taken(conn, &name, id)?;
    conn.execute("UPDATE collections SET name = ?2 WHERE id = ?1", [id, &name])?;
    organized(conn)
}

/// Deletes the list, never the games in it.
pub fn delete_collection(conn: &Connection, id: &str) -> AppResult<Organized> {
    conn.execute("DELETE FROM collections WHERE id = ?1", [id])?;
    organized(conn)
}

pub fn set_in_collection(conn: &Connection, id: &str, game_id: &str, member: bool) -> AppResult<Organized> {
    if member {
        conn.execute("INSERT OR IGNORE INTO collection_games (collection_id, game_id, added_at) VALUES (?1, ?2, ?3)", [id, game_id, &now()])?;
    } else {
        conn.execute("DELETE FROM collection_games WHERE collection_id = ?1 AND game_id = ?2", [id, game_id])?;
    }
    organized(conn)
}

pub fn set_tags(conn: &mut Connection, game_id: &str, tags: &[String]) -> AppResult<Organized> {
    let mut out: Vec<String> = Vec::new();
    for t in tags {
        let t = clean(t.trim_start_matches('#'), "A tag")?;
        if !out.iter().any(|o| o.to_lowercase() == t.to_lowercase()) {
            out.push(t);
        }
    }
    if out.len() > MAX_TAGS {
        return Err(msg(format!("A game can have up to {MAX_TAGS} tags")));
    }
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM game_tags WHERE game_id = ?1", [game_id])?;
    for t in &out {
        tx.execute("INSERT INTO game_tags (game_id, tag) VALUES (?1, ?2)", [game_id, t])?;
    }
    tx.commit()?;
    organized(conn)
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

// ------------------------------------------------------------------ notes

pub fn note(conn: &Connection, game_id: &str) -> AppResult<String> {
    Ok(conn.query_row("SELECT body FROM game_notes WHERE game_id = ?1", [game_id], |r| r.get(0)).optional()?.unwrap_or_default())
}

pub fn set_note(conn: &Connection, game_id: &str, body: &str) -> AppResult<()> {
    if body.len() > MAX_NOTE {
        return Err(msg("That note is too long to save"));
    }
    if body.trim().is_empty() {
        conn.execute("DELETE FROM game_notes WHERE game_id = ?1", [game_id])?;
    } else {
        conn.execute(
            "INSERT INTO game_notes (game_id, body, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(game_id) DO UPDATE SET body = excluded.body, updated_at = excluded.updated_at",
            [game_id, body, &now()],
        )?;
    }
    Ok(())
}

// ------------------------------------------------------------------ screenshots

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Screenshot {
    pub id: String,
    pub game_id: String,
    pub path: String,
    pub taken_at: String,
}

/// Copies live in the app's data folder, so the originals can be moved or deleted.
pub fn shots_dir(data_dir: &Path, game_id: &str) -> PathBuf {
    data_dir.join("screenshots").join(game_id)
}

pub fn list_shots(conn: &Connection, data_dir: &Path, game_id: &str) -> AppResult<Vec<Screenshot>> {
    let dir = shots_dir(data_dir, game_id);
    let rows = conn
        .prepare("SELECT id, game_id, file, taken_at FROM screenshots WHERE game_id = ?1 ORDER BY taken_at DESC, id")?
        .query_map([game_id], |r| {
            Ok(Screenshot { id: r.get(0)?, game_id: r.get(1)?, path: dir.join(r.get::<_, String>(2)?).to_string_lossy().into_owned(), taken_at: r.get(3)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// The image type by content, not by name.
fn image_ext(p: &Path) -> Option<&'static str> {
    let mut b = [0u8; 12];
    std::fs::File::open(p).ok()?.read_exact(&mut b).ok()?;
    match b {
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0xff, 0xd8, 0xff, ..] => Some("jpg"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P'] => Some("webp"),
        _ => None,
    }
}

/// Copy images into the gallery. Ones already added (same original) are skipped. Returns how many were added.
pub fn add_shots(conn: &Connection, data_dir: &Path, game_id: &str, files: &[PathBuf]) -> AppResult<usize> {
    crate::games::get(conn, game_id)?;
    let dir = shots_dir(data_dir, game_id);
    let mut added = 0;
    for src in files {
        let origin = src.to_string_lossy();
        let known: bool = conn.query_row("SELECT EXISTS (SELECT 1 FROM screenshots WHERE game_id = ?1 AND origin = ?2)", [game_id, &origin], |r| r.get(0))?;
        if known {
            continue;
        }
        let name = src.file_name().unwrap_or_default().to_string_lossy();
        let info = std::fs::metadata(src)?;
        let ext = image_ext(src).ok_or_else(|| msg(format!("{name} isn't a PNG, JPEG or WebP image")))?;
        if info.len() > MAX_IMAGE {
            return Err(msg(format!("{name} is over 50 MB")));
        }
        let id = uuid::Uuid::new_v4().to_string();
        let file = format!("{id}.{ext}");
        std::fs::create_dir_all(&dir)?;
        std::fs::copy(src, dir.join(&file))?;
        let taken = info.modified().map(chrono::DateTime::<chrono::Utc>::from).unwrap_or_else(|_| chrono::Utc::now()).to_rfc3339();
        conn.execute("INSERT INTO screenshots (id, game_id, file, origin, taken_at) VALUES (?1, ?2, ?3, ?4, ?5)", params![id, game_id, file, origin, taken])?;
        added += 1;
    }
    Ok(added)
}

/// Deletes our copy, never the original.
pub fn delete_shot(conn: &Connection, data_dir: &Path, id: &str) -> AppResult<()> {
    let row: Option<(String, String)> = conn.query_row("SELECT game_id, file FROM screenshots WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    if let Some((game, file)) = row {
        match std::fs::remove_file(shots_dir(data_dir, &game).join(file)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
        conn.execute("DELETE FROM screenshots WHERE id = ?1", [id])?;
    }
    Ok(())
}

/// Screenshots Steam took of a game, newest first: `userdata/<account>/760/remote/<app>/screenshots`.
pub fn steam_shots(steam_root: &Path, app_id: &str) -> Vec<PathBuf> {
    if app_id.is_empty() || !app_id.chars().all(|c| c.is_ascii_digit()) {
        return vec![];
    }
    let mut out: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(steam_root.join("userdata"))
        .into_iter()
        .flatten()
        .flatten()
        .flat_map(|u| std::fs::read_dir(u.path().join("760/remote").join(app_id).join("screenshots")).into_iter().flatten().flatten())
        .map(|e| e.path())
        .filter(|p| p.is_file() && image_ext(p).is_some())
        .filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p)))
        .collect();
    out.sort_by_key(|(t, _)| std::cmp::Reverse(*t));
    out.into_iter().map(|(_, p)| p).collect()
}

pub fn import_steam(conn: &Connection, data_dir: &Path, steam_root: &Path, game_id: &str) -> AppResult<usize> {
    let g = crate::games::get(conn, game_id)?;
    let app = g.steam_app_id.or(if g.source == "steam" { g.store_id } else { None }).ok_or_else(|| msg("This isn't a Steam game"))?;
    let known: Vec<String> = conn.prepare("SELECT origin FROM screenshots WHERE game_id = ?1")?.query_map([game_id], |r| r.get(0))?.collect::<Result<_, _>>()?;
    let new: Vec<PathBuf> = steam_shots(steam_root, &app).into_iter().filter(|p| !known.iter().any(|k| Path::new(k) == p)).take(STEAM_BATCH).collect();
    add_shots(conn, data_dir, game_id, &new)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0, 0, 0, 1];

    fn db() -> (Connection, String, String) {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::db::migrate(&mut conn).unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        let add = |name: &str, app: Option<&str>| {
            crate::games::add(&conn, crate::games::NewGame { name: name.into(), source: "steam".into(), exec_path: None, bottle_id: None, steam_app_id: app.map(String::from), cover_url: None }).unwrap().id
        };
        let (a, b) = (add("A", Some("42")), add("B", None));
        (conn, a, b)
    }

    #[test]
    fn collections_and_tags() {
        let (mut conn, a, b) = db();
        let o = create_collection(&conn, "  Cozy   games ", Some(&a)).unwrap();
        assert_eq!((o.collections[0].name.as_str(), o.collections[0].game_ids.clone()), ("Cozy games", vec![a.clone()]));
        let id = o.collections[0].id.clone();
        assert!(create_collection(&conn, "cozy GAMES", None).is_err());
        assert!(create_collection(&conn, "  ", None).is_err());
        rename_collection(&conn, &id, "COZY games").unwrap(); // only the case changes
        set_in_collection(&conn, &id, &b, true).unwrap();
        set_in_collection(&conn, &id, &b, true).unwrap();
        assert_eq!(organized(&conn).unwrap().collections[0].game_ids.len(), 2);

        let o = set_tags(&mut conn, &a, &["#RPG".into(), "rpg".into(), "co-op".into()]).unwrap();
        assert_eq!(o.tags[&a], ["co-op", "RPG"]);
        assert!(set_tags(&mut conn, &a, &["".into()]).is_err());
        assert_eq!(organized(&conn).unwrap().tags[&a].len(), 2, "a refused change keeps the old tags");

        crate::games::delete(&conn, &a).unwrap();
        let o = organized(&conn).unwrap();
        assert_eq!(o.collections[0].game_ids, std::slice::from_ref(&b));
        assert!(o.tags.is_empty());
        assert!(delete_collection(&conn, &id).unwrap().collections.is_empty());
        crate::games::get(&conn, &b).unwrap();
    }

    #[test]
    fn notes() {
        let (conn, a, _) = db();
        assert_eq!(note(&conn, &a).unwrap(), "");
        set_note(&conn, &a, "boss: use fire").unwrap();
        set_note(&conn, &a, "boss: use ice").unwrap();
        assert_eq!(note(&conn, &a).unwrap(), "boss: use ice");
        set_note(&conn, &a, " \n").unwrap();
        assert_eq!(note(&conn, &a).unwrap(), "");
    }

    #[test]
    fn screenshots_are_copied_once_and_originals_stay() {
        let (conn, a, b) = db();
        let dir = tempfile::tempdir().unwrap();
        let shots = dir.path().join("steam/userdata/7/760/remote/42/screenshots");
        std::fs::create_dir_all(shots.join("thumbnails")).unwrap();
        std::fs::write(shots.join("1.jpg"), PNG).unwrap(); // named wrong on purpose
        std::fs::write(shots.join("notes.txt"), "not an image at all").unwrap();
        let data = dir.path().join("data");
        let steam = dir.path().join("steam");
        assert_eq!(import_steam(&conn, &data, &steam, &a).unwrap(), 1);
        assert_eq!(import_steam(&conn, &data, &steam, &a).unwrap(), 0);
        assert!(import_steam(&conn, &data, &steam, &b).is_err());
        let s = list_shots(&conn, &data, &a).unwrap();
        assert!(s[0].path.ends_with(".png") && Path::new(&s[0].path).is_file());
        assert!(add_shots(&conn, &data, &a, &[shots.join("notes.txt")]).is_err());
        delete_shot(&conn, &data, &s[0].id).unwrap();
        assert!(!Path::new(&s[0].path).exists() && shots.join("1.jpg").exists());
        assert!(steam_shots(&steam, "../42").is_empty());
    }
}
