//! SQLite storage. Schema is versioned with `PRAGMA user_version`; each entry in
//! `MIGRATIONS` runs exactly once, in order, inside a transaction.
//!
//! Phase 1 creates the full table layout so later phases (backup engine, sync
//! queue, sync pairs, crash doctor) only add columns/indexes, never reshape.

use std::path::Path;

use rusqlite::Connection;

use crate::error::AppResult;

const MIGRATIONS: &[&str] = &[
    // v1 — initial schema
    r#"
    CREATE TABLE settings (
        key         TEXT PRIMARY KEY,
        value       TEXT NOT NULL,
        updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
    );

    -- Wine / CrossOver / Whisky / Porting Kit prefixes (macOS), detected or manual.
    CREATE TABLE bottles (
        id                TEXT PRIMARY KEY,
        kind              TEXT NOT NULL CHECK (kind IN ('crossover','whisky','porting_kit','wine')),
        name              TEXT NOT NULL,
        path              TEXT NOT NULL UNIQUE,
        wine_version      TEXT,
        graphics_backend  TEXT,              -- d3dmetal | dxvk | dxmt | wined3d
        detected_at       TEXT NOT NULL
    );

    CREATE TABLE games (
        id                 TEXT PRIMARY KEY,
        name               TEXT NOT NULL,
        source             TEXT NOT NULL CHECK (source IN ('local','steam','gog','wine')),
        exec_path          TEXT,
        working_dir        TEXT,
        launch_args        TEXT NOT NULL DEFAULT '',
        env_json           TEXT NOT NULL DEFAULT '{}',
        bottle_id          TEXT REFERENCES bottles(id) ON DELETE SET NULL,
        graphics_backend   TEXT,
        steam_app_id       TEXT,
        cover_url          TEXT,
        hero_url           TEXT,
        logo_url           TEXT,
        playtime_seconds   INTEGER NOT NULL DEFAULT 0,
        last_played_at     TEXT,
        last_backup_at     TEXT,
        sync_status        TEXT NOT NULL DEFAULT 'offline'
                           CHECK (sync_status IN ('synced','syncing','queued','conflict','error','offline')),
        favorite           INTEGER NOT NULL DEFAULT 0,
        created_at         TEXT NOT NULL,
        updated_at         TEXT NOT NULL
    );

    -- Save and config locations per game, kept separate so cross-platform
    -- sync can skip display/graphics configs.
    CREATE TABLE game_paths (
        id         TEXT PRIMARY KEY,
        game_id    TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
        kind       TEXT NOT NULL CHECK (kind IN ('save','config')),
        path       TEXT NOT NULL,
        platform   TEXT NOT NULL,            -- macos | windows | wine
        origin     TEXT NOT NULL DEFAULT 'manual'  -- manual | ludusavi
    );
    CREATE INDEX idx_game_paths_game ON game_paths(game_id);

    CREATE TABLE play_sessions (
        id          TEXT PRIMARY KEY,
        game_id     TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
        started_at  TEXT NOT NULL,
        ended_at    TEXT,
        exit_code   INTEGER,
        crashed     INTEGER NOT NULL DEFAULT 0
    );
    CREATE INDEX idx_sessions_game ON play_sessions(game_id);

    -- Save Timeline entries. Mirrors each snapshot's meta.json.
    CREATE TABLE snapshots (
        id                TEXT PRIMARY KEY,
        game_id           TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
        created_at        TEXT NOT NULL,
        device_id         TEXT NOT NULL,
        device_name       TEXT NOT NULL,
        tag               TEXT,
        kind              TEXT NOT NULL DEFAULT 'auto' CHECK (kind IN ('auto','manual','safety')),
        playtime_seconds  INTEGER NOT NULL DEFAULT 0,
        size_bytes        INTEGER NOT NULL,
        sha256            TEXT NOT NULL,
        encrypted         INTEGER NOT NULL DEFAULT 0,
        local_path        TEXT,
        remote_ref        TEXT
    );
    CREATE INDEX idx_snapshots_game ON snapshots(game_id, created_at DESC);

    -- Offline queue: uploads/downloads waiting for connectivity.
    CREATE TABLE sync_queue (
        id           TEXT PRIMARY KEY,
        game_id      TEXT REFERENCES games(id) ON DELETE CASCADE,
        snapshot_id  TEXT REFERENCES snapshots(id) ON DELETE CASCADE,
        op           TEXT NOT NULL CHECK (op IN ('upload','download','manifest')),
        status       TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','running','done','failed')),
        attempts     INTEGER NOT NULL DEFAULT 0,
        last_error   TEXT,
        created_at   TEXT NOT NULL
    );

    CREATE TABLE devices (
        id         TEXT PRIMARY KEY,
        name       TEXT NOT NULL,
        platform   TEXT NOT NULL,
        is_self    INTEGER NOT NULL DEFAULT 0,
        last_seen  TEXT
    );

    CREATE TABLE sync_pairs (
        id          TEXT PRIMARY KEY,
        device_a    TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
        device_b    TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
        created_at  TEXT NOT NULL
    );

    CREATE TABLE sync_pair_games (
        pair_id       TEXT NOT NULL REFERENCES sync_pairs(id) ON DELETE CASCADE,
        game_id       TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
        mapping_json  TEXT NOT NULL DEFAULT '{}',
        PRIMARY KEY (pair_id, game_id)
    );
    "#,
    // v2 — Phase 2: session logs, untracked launches, SteamGridDB id
    r#"
    ALTER TABLE play_sessions ADD COLUMN log_path TEXT;
    ALTER TABLE play_sessions ADD COLUMN tracked INTEGER NOT NULL DEFAULT 1;
    ALTER TABLE games ADD COLUMN sgdb_id INTEGER;
    "#,
    // v3 — Phase 3: richer snapshot metadata, per-path labels
    r#"
    ALTER TABLE snapshots ADD COLUMN archive_bytes INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE snapshots ADD COLUMN file_count INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE snapshots ADD COLUMN content_hash TEXT;   -- hash of per-file hashes, for skip-if-unchanged
    ALTER TABLE snapshots ADD COLUMN provider TEXT NOT NULL DEFAULT 'local';
    CREATE UNIQUE INDEX idx_game_paths_unique ON game_paths(game_id, kind, path);
    "#,
    // v4 — Phase 3.5: Epic source, store ids and install folders for scanned games.
    // SQLite can't change a CHECK constraint in place, so the table is rebuilt
    // (foreign keys are off while migrations run; see `migrate`).
    r#"
    CREATE TABLE games_new (
        id                 TEXT PRIMARY KEY,
        name               TEXT NOT NULL,
        source             TEXT NOT NULL CHECK (source IN ('local','steam','gog','epic','wine')),
        exec_path          TEXT,
        working_dir        TEXT,
        launch_args        TEXT NOT NULL DEFAULT '',
        env_json           TEXT NOT NULL DEFAULT '{}',
        bottle_id          TEXT REFERENCES bottles(id) ON DELETE SET NULL,
        graphics_backend   TEXT,
        steam_app_id       TEXT,
        cover_url          TEXT,
        hero_url           TEXT,
        logo_url           TEXT,
        playtime_seconds   INTEGER NOT NULL DEFAULT 0,
        last_played_at     TEXT,
        last_backup_at     TEXT,
        sync_status        TEXT NOT NULL DEFAULT 'offline'
                           CHECK (sync_status IN ('synced','syncing','queued','conflict','error','offline')),
        favorite           INTEGER NOT NULL DEFAULT 0,
        created_at         TEXT NOT NULL,
        updated_at         TEXT NOT NULL,
        sgdb_id            INTEGER,
        store_id           TEXT,        -- Steam App ID, GOG product id or Epic AppName
        install_dir        TEXT,
        origin             TEXT NOT NULL DEFAULT 'manual' CHECK (origin IN ('manual','scan'))
    );
    INSERT INTO games_new (id, name, source, exec_path, working_dir, launch_args, env_json, bottle_id, graphics_backend,
                           steam_app_id, cover_url, hero_url, logo_url, playtime_seconds, last_played_at, last_backup_at,
                           sync_status, favorite, created_at, updated_at, sgdb_id)
        SELECT id, name, source, exec_path, working_dir, launch_args, env_json, bottle_id, graphics_backend,
               steam_app_id, cover_url, hero_url, logo_url, playtime_seconds, last_played_at, last_backup_at,
               sync_status, favorite, created_at, updated_at, sgdb_id
        FROM games;
    DROP TABLE games;
    ALTER TABLE games_new RENAME TO games;
    CREATE UNIQUE INDEX idx_games_store ON games(source, store_id) WHERE store_id IS NOT NULL;

    -- Store games the user removed, so a re-scan doesn't bring them back.
    CREATE TABLE scan_ignores (
        source    TEXT NOT NULL,
        store_id  TEXT NOT NULL,
        PRIMARY KEY (source, store_id)
    );
    "#,
    // v5 — Phase 4: cloud sync, offline queue, conflicts
    r#"
    ALTER TABLE snapshots ADD COLUMN sync_hash TEXT;
    -- Set for snapshots another device made: their folder in cloud storage.
    ALTER TABLE snapshots ADD COLUMN cloud_folder TEXT;
    ALTER TABLE snapshots ADD COLUMN uploaded_at TEXT;
    ALTER TABLE sync_queue ADD COLUMN next_attempt_at TEXT;
    CREATE INDEX idx_queue_due ON sync_queue(status, next_attempt_at);
    CREATE UNIQUE INDEX idx_queue_snapshot_op ON sync_queue(snapshot_id, op);
    -- Identity of the game across devices (default: normalized name).
    ALTER TABLE games ADD COLUMN cloud_key TEXT;
    -- sync_hash both sides last agreed on; detects who changed what.
    ALTER TABLE games ADD COLUMN cloud_base_hash TEXT;
    ALTER TABLE games ADD COLUMN cloud_conflict TEXT;
    "#,
    // v6 — automatic save detection leaves games alone once the user has changed their locations
    r#"
    ALTER TABLE games ADD COLUMN saves_managed INTEGER NOT NULL DEFAULT 0;
    UPDATE games SET saves_managed = 1 WHERE id IN (SELECT game_id FROM game_paths);
    "#,
    // v7 — collections, tags, notes, screenshots and save branches (named playthroughs)
    r#"
    CREATE TABLE collections (
        id         TEXT PRIMARY KEY,
        name       TEXT NOT NULL,
        created_at TEXT NOT NULL
    );
    CREATE TABLE collection_games (
        collection_id TEXT NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
        game_id       TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
        added_at      TEXT NOT NULL,
        PRIMARY KEY (collection_id, game_id)
    );
    CREATE TABLE game_tags (
        game_id TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
        tag     TEXT NOT NULL COLLATE NOCASE,
        PRIMARY KEY (game_id, tag)
    );
    CREATE TABLE game_notes (
        game_id    TEXT PRIMARY KEY REFERENCES games(id) ON DELETE CASCADE,
        body       TEXT NOT NULL,
        updated_at TEXT NOT NULL
    );
    CREATE TABLE screenshots (
        id       TEXT PRIMARY KEY,
        game_id  TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
        file     TEXT NOT NULL,
        origin   TEXT NOT NULL,
        taken_at TEXT NOT NULL,
        UNIQUE (game_id, origin)
    );
    CREATE TABLE save_branches (
        id          TEXT PRIMARY KEY,
        game_id     TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
        name        TEXT NOT NULL,
        snapshot_id TEXT,
        active      INTEGER NOT NULL DEFAULT 0,
        updated_at  TEXT NOT NULL
    );
    CREATE INDEX idx_save_branches_game ON save_branches(game_id);
    "#,
    // v8: what Steam recorded, kept apart from our own playtime; and which games had an artwork lookup without a match.
    "ALTER TABLE games ADD COLUMN steam_seconds INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE games ADD COLUMN steam_own_base INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE games ADD COLUMN steam_last_played TEXT;
     ALTER TABLE games ADD COLUMN art_checked_at TEXT;",
];

pub fn open(path: &Path) -> AppResult<Connection> {
    let mut conn = Connection::open(path)?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 5000;",
    )?;
    migrate(&mut conn)?;
    Ok(conn)
}

pub fn migrate(conn: &mut Connection) -> AppResult<()> {
    let current: usize = conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
    if current >= MIGRATIONS.len() {
        return Ok(());
    }
    // Table rebuilds (v4) need foreign keys off; the setting can't change inside a
    // transaction, so it's toggled around the whole run and checked afterwards.
    let fk: i64 = conn.query_row("PRAGMA foreign_keys", [], |r| r.get(0))?;
    conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
    let result = (|| -> AppResult<()> {
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(current) {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            let broken: i64 = tx.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get(0))?;
            if broken > 0 {
                return Err(crate::error::AppError::Msg(format!("migration v{} left {broken} broken references", i + 1)));
            }
            tx.pragma_update(None, "user_version", (i + 1) as i64)?;
            tx.commit()?;
            log::info!("applied migration v{}", i + 1);
        }
        Ok(())
    })();
    conn.pragma_update(None, "foreign_keys", fk)?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_apply_and_are_idempotent() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        migrate(&mut conn).unwrap();
        migrate(&mut conn).unwrap();
        let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v as usize, MIGRATIONS.len());
        let n: i64 = conn
            .query_row("SELECT count(*) FROM sqlite_master WHERE type='table'", [], |r| r.get(0))
            .unwrap();
        assert!(n >= 10);
    }

    #[test]
    fn v4_rebuild_keeps_games_and_cascades() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        // Bring the DB to v3 and add a game with a save path.
        for (i, sql) in MIGRATIONS.iter().enumerate().take(3) {
            conn.execute_batch(sql).unwrap();
            conn.pragma_update(None, "user_version", (i + 1) as i64).unwrap();
        }
        conn.execute_batch(
            "INSERT INTO games (id, name, source, created_at, updated_at, sgdb_id) VALUES ('g1', 'Hades', 'steam', 'x', 'x', 7);
             INSERT INTO game_paths (id, game_id, kind, path, platform) VALUES ('p1', 'g1', 'save', '/s', 'macos');",
        )
        .unwrap();
        migrate(&mut conn).unwrap();
        let (name, sgdb, origin): (String, i64, String) =
            conn.query_row("SELECT name, sgdb_id, origin FROM games WHERE id = 'g1'", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!((name.as_str(), sgdb, origin.as_str()), ("Hades", 7, "manual"));
        let fk: i64 = conn.query_row("PRAGMA foreign_keys", [], |r| r.get(0)).unwrap();
        assert_eq!(fk, 1, "foreign keys restored");
        conn.execute("INSERT INTO games (id, name, source, created_at, updated_at) VALUES ('g2', 'Fortnite', 'epic', 'x', 'x')", []).unwrap();
        conn.execute("DELETE FROM games WHERE id = 'g1'", []).unwrap();
        let paths: i64 = conn.query_row("SELECT count(*) FROM game_paths", [], |r| r.get(0)).unwrap();
        assert_eq!(paths, 0, "ON DELETE CASCADE still points at the rebuilt table");
    }
}
