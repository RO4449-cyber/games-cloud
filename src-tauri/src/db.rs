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
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(current) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
        log::info!("applied migration v{}", i + 1);
    }
    Ok(())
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
}
