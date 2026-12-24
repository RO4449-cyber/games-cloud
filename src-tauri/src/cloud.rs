//! Cloud sync on top of the snapshot engine.
//!
//! * **Outbox + offline queue** — with a cloud store, a backup is written to the
//!   local outbox and a `sync_queue` row is added. `process_queue` uploads
//!   (data first, `meta.json` last), retries failures with exponential backoff
//!   (30 s · 2ⁿ, capped at 1 h) and keeps going across restarts.
//! * **manifest.json** — the shared index at the storage root: devices, and per
//!   game (keyed by `cloud_key`) the latest snapshot with its device, sync hash,
//!   encrypted flag and Vault Key fingerprint. Updated by compare-and-swap.
//! * **Conflict detection** — each game remembers the sync hash both sides last
//!   agreed on (`cloud_base_hash`). Comparing it with the live saves and the
//!   cloud's latest says who changed: see [`classify`].

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::backup::{self, BackupOutcome, BackupRequest, Ctx, SnapshotMeta};
use crate::error::{AppError, AppResult};
use crate::savepaths;
use crate::storage::{Cloud, CloudProvider};

pub const MANIFEST: &str = "manifest.json";
const BACKOFF_BASE_SECS: i64 = 30;
const BACKOFF_MAX_SECS: i64 = 3600;

// ------------------------------------------------------------------ manifest

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Manifest {
    pub version: u32,
    pub devices: BTreeMap<String, DeviceEntry>,
    pub games: BTreeMap<String, GameEntry>,
    /// Vault Keys used for snapshots in this store (fingerprints only).
    pub encryption_keys: Vec<KeyEntry>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct DeviceEntry {
    pub name: String,
    pub platform: String,
    pub last_seen: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct GameEntry {
    pub name: String,
    pub latest: Option<Latest>,
    /// Each device's own newest upload (Sync Pairs previews and mappings use it).
    pub by_device: BTreeMap<String, Latest>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Latest {
    pub snapshot_id: String,
    /// `games/<folder>/<snapshot_id>/` in storage.
    pub folder: String,
    pub device_id: String,
    pub device_name: String,
    pub platform: String,
    pub created_at: String,
    pub sync_hash: String,
    pub sha256: String,
    pub playtime_seconds: i64,
    pub size_bytes: u64,
    pub encrypted: bool,
    pub key_fingerprint: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct KeyEntry {
    pub fingerprint: String,
    pub first_device: String,
    pub added_at: String,
}

impl Latest {
    fn from_meta(m: &SnapshotMeta) -> Self {
        Self {
            snapshot_id: m.id.clone(),
            folder: m.game_id.clone(),
            device_id: m.device_id.clone(),
            device_name: m.device_name.clone(),
            platform: m.platform.clone(),
            created_at: m.created_at.clone(),
            sync_hash: m.sync_hash.clone(),
            sha256: m.sha256.clone(),
            playtime_seconds: m.playtime_seconds,
            size_bytes: m.size_bytes,
            encrypted: m.encrypted,
            key_fingerprint: m.key_fingerprint.clone(),
        }
    }
}

pub fn read_manifest(remote: &dyn CloudProvider) -> AppResult<(Manifest, Option<String>)> {
    match remote.get_versioned(MANIFEST)? {
        None => Ok((Manifest { version: 1, ..Default::default() }, None)),
        Some((bytes, v)) => {
            let m = serde_json::from_slice(&bytes).map_err(|e| AppError::Msg(format!("The cloud's manifest.json is damaged: {e}")))?;
            Ok((m, Some(v)))
        }
    }
}

/// Read-modify-write the manifest, retrying when another device wrote in between.
pub fn update_manifest<T>(remote: &dyn CloudProvider, mut f: impl FnMut(&mut Manifest) -> T) -> AppResult<T> {
    for _ in 0..6 {
        let (mut m, version) = read_manifest(remote)?;
        let before = m.clone();
        let out = f(&mut m);
        if m == before {
            return Ok(out);
        }
        m.version = 1;
        if remote.put_if_version(MANIFEST, &serde_json::to_vec_pretty(&m)?, version.as_deref())? {
            return Ok(out);
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    Err(AppError::Msg("Another device kept changing the cloud manifest — will retry".into()))
}

fn register_self(m: &mut Manifest, ctx: &Ctx) {
    let now = chrono::Utc::now();
    let entry = m.devices.entry(ctx.settings.device_id.clone()).or_default();
    let stale = chrono::DateTime::parse_from_rfc3339(&entry.last_seen).map_or(true, |t| now.signed_duration_since(t) > chrono::Duration::hours(1));
    if stale || entry.name != ctx.settings.device_name {
        *entry = DeviceEntry { name: ctx.settings.device_name.clone(), platform: savepaths::current_platform().into(), last_seen: now.to_rfc3339() };
    }
}

/// Mirror the manifest's devices into the local `devices` table.
fn store_devices(conn: &Connection, m: &Manifest, self_id: &str) -> AppResult<()> {
    for (id, d) in &m.devices {
        conn.execute(
            "INSERT INTO devices (id, name, platform, is_self, last_seen) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET name = ?2, platform = ?3, is_self = ?4, last_seen = ?5",
            params![id, d.name, d.platform, (id == self_id) as i64, d.last_seen],
        )?;
    }
    Ok(())
}

// ------------------------------------------------------------------ identity

pub fn normalize(name: &str) -> String {
    let lower = name.to_lowercase().replace(['™', '®', '©'], "");
    lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// The game's identity in the cloud: an explicit link (Sync Pairs) or its name.
pub fn cloud_key(conn: &Connection, game_id: &str) -> AppResult<String> {
    let (name, key): (String, Option<String>) = conn.query_row("SELECT name, cloud_key FROM games WHERE id = ?1", [game_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(key.unwrap_or_else(|| format!("name:{}", normalize(&name))))
}

// ------------------------------------------------------------------ classification

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncState {
    InSync,
    /// Only this device has saves.
    LocalOnly,
    /// Saves changed here since the last sync; the cloud didn't.
    LocalAhead,
    /// The cloud has a newer save from another device; nothing changed here.
    RemoteAhead,
    /// Both changed since they last agreed.
    Conflict,
}

/// Decide who changed. `local` = live save hash (None: no save files here),
/// `base` = hash both sides last agreed on.
pub fn classify(local: Option<&str>, base: Option<&str>, remote: Option<&Latest>, self_device: &str) -> SyncState {
    let Some(r) = remote else {
        return if local.is_some() { SyncState::LocalOnly } else { SyncState::InSync };
    };
    if local == Some(r.sync_hash.as_str()) {
        return SyncState::InSync;
    }
    let remote_changed = base != Some(r.sync_hash.as_str()) && r.device_id != self_device;
    let local_changed = local.is_some() && local != base;
    match (local_changed, remote_changed) {
        (_, false) => {
            if local.is_none() {
                // Saves gone here, cloud unchanged: offer the cloud copy rather than "upload nothing".
                SyncState::RemoteAhead
            } else {
                SyncState::LocalAhead
            }
        }
        (false, true) => SyncState::RemoteAhead,
        (true, true) => SyncState::Conflict,
    }
}

// ------------------------------------------------------------------ attention (conflicts etc.)

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Side {
    pub device_name: String,
    /// UTC RFC 3339; the UI shows it in local time.
    pub modified_at: Option<String>,
    pub playtime_seconds: i64,
    pub size_bytes: u64,
    pub snapshot_id: Option<String>,
}

/// Why a game needs the user: stored as JSON in `games.cloud_conflict`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Attention {
    /// conflict | needs_mapping | needs_key
    pub kind: String,
    pub message: String,
    pub local: Option<Side>,
    pub cloud: Option<Side>,
    pub key_fingerprint: Option<String>,
}

fn set_attention(conn: &Connection, game_id: &str, a: Option<&Attention>) -> AppResult<()> {
    let json = a.map(serde_json::to_string).transpose()?;
    let status = match a {
        Some(a) if a.kind == "conflict" => "conflict",
        Some(_) => "error",
        None => "synced",
    };
    conn.execute("UPDATE games SET cloud_conflict = ?2, sync_status = ?3 WHERE id = ?1", params![game_id, json, status])?;
    if a.is_none() {
        refresh_status(conn, game_id)?;
    }
    Ok(())
}

pub fn attention(conn: &Connection, game_id: &str) -> AppResult<Option<Attention>> {
    let j: Option<String> = conn.query_row("SELECT cloud_conflict FROM games WHERE id = ?1", [game_id], |r| r.get(0))?;
    Ok(j.and_then(|j| serde_json::from_str(&j).ok()))
}

/// synced / queued, unless the game needs attention.
fn refresh_status(conn: &Connection, game_id: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE games SET sync_status = CASE
            WHEN EXISTS (SELECT 1 FROM sync_queue q WHERE q.game_id = games.id) THEN 'queued'
            ELSE 'synced' END
         WHERE id = ?1 AND cloud_conflict IS NULL",
        [game_id],
    )?;
    Ok(())
}

fn local_side(ctx: &Ctx, game_id: &str, paths: &[savepaths::GamePath]) -> AppResult<Side> {
    let game = crate::games::get(&*ctx.conn()?, game_id)?;
    let newest = paths
        .iter()
        .filter(|p| p.kind == "save")
        .flat_map(|p| walkdir::WalkDir::new(&p.path).into_iter().filter_map(Result::ok))
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok()?.modified().ok())
        .max()
        .map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339());
    Ok(Side {
        device_name: ctx.settings.device_name.clone(),
        modified_at: newest,
        playtime_seconds: game.playtime_seconds,
        size_bytes: backup::live_size(paths),
        snapshot_id: None,
    })
}

fn cloud_side(l: &Latest) -> Side {
    Side {
        device_name: l.device_name.clone(),
        modified_at: Some(l.created_at.clone()),
        playtime_seconds: l.playtime_seconds,
        size_bytes: l.size_bytes,
        snapshot_id: Some(l.snapshot_id.clone()),
    }
}

// ------------------------------------------------------------------ offline queue

pub fn enqueue_upload(conn: &Connection, game_id: &str, snap_id: &str, front: bool) -> AppResult<()> {
    let created = if front { "0000-00-00T00:00:00Z".to_string() } else { chrono::Utc::now().to_rfc3339() };
    conn.execute(
        "INSERT OR IGNORE INTO sync_queue (id, game_id, snapshot_id, op, status, attempts, created_at)
         VALUES (?1, ?2, ?3, 'upload', 'pending', 0, ?4)",
        params![uuid::Uuid::new_v4().to_string(), game_id, snap_id, created],
    )?;
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    pub id: String,
    pub game_id: String,
    pub game_name: String,
    pub snapshot_id: String,
    pub status: String,
    pub attempts: i64,
    pub last_error: Option<String>,
    pub next_attempt_at: Option<String>,
    pub created_at: String,
    pub archive_bytes: i64,
}

pub fn queue_list(conn: &Connection) -> AppResult<Vec<QueueItem>> {
    let mut stmt = conn.prepare(
        "SELECT q.id, q.game_id, g.name, q.snapshot_id, q.status, q.attempts, q.last_error, q.next_attempt_at, s.created_at, s.archive_bytes
         FROM sync_queue q JOIN games g ON g.id = q.game_id JOIN snapshots s ON s.id = q.snapshot_id
         ORDER BY s.created_at",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(QueueItem {
                id: r.get(0)?,
                game_id: r.get(1)?,
                game_name: r.get(2)?,
                snapshot_id: r.get(3)?,
                status: r.get(4)?,
                attempts: r.get(5)?,
                last_error: r.get(6)?,
                next_attempt_at: r.get(7)?,
                created_at: r.get(8)?,
                archive_bytes: r.get(9)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Make every queued upload due now.
pub fn retry_now(conn: &Connection) -> AppResult<usize> {
    Ok(conn.execute("UPDATE sync_queue SET next_attempt_at = NULL, status = 'pending' WHERE status IN ('pending', 'failed')", [])?)
}

pub fn backoff_secs(attempts: i64) -> i64 {
    (BACKOFF_BASE_SECS << (attempts.clamp(1, 12) - 1)).min(BACKOFF_MAX_SECS)
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueReport {
    pub uploaded: usize,
    pub failed: usize,
    pub remaining: usize,
    /// Stopped early because the cloud is unreachable.
    pub offline: bool,
    pub conflicts: Vec<String>,
}

fn is_offline(e: &AppError) -> bool {
    let m = e.to_string();
    m.starts_with("Network error") || m.contains("rate-limiting") || m.contains("Not signed in") || m.contains("sign-in expired")
}

/// Upload due items, oldest first.
pub fn process_queue(ctx: &Ctx, cloud: &Cloud) -> AppResult<QueueReport> {
    let now = chrono::Utc::now().to_rfc3339();
    let due: Vec<(String, String, String, i64)> = {
        let conn = ctx.conn()?;
        let mut stmt = conn.prepare(
            "SELECT q.id, q.game_id, q.snapshot_id, q.attempts FROM sync_queue q JOIN snapshots s ON s.id = q.snapshot_id
             WHERE q.op = 'upload' AND q.status IN ('pending', 'failed') AND (q.next_attempt_at IS NULL OR q.next_attempt_at <= ?1)
             ORDER BY s.created_at",
        )?;
        let rows = stmt.query_map([&now], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<Vec<_>, _>>()?;
        rows
    };
    let mut rep = QueueReport::default();
    for (qid, game_id, snap_id, attempts) in due {
        // A backup/restore of this game is running: try again next pass.
        let Ok(_busy) = backup::acquire(&game_id) else { continue };
        ctx.conn()?.execute("UPDATE sync_queue SET status = 'running' WHERE id = ?1", [&qid])?;
        match upload_snapshot(ctx, cloud, &game_id, &snap_id) {
            Ok(conflict) => {
                let conn = ctx.conn()?;
                conn.execute("DELETE FROM sync_queue WHERE id = ?1", [&qid])?;
                rep.uploaded += 1;
                if conflict {
                    rep.conflicts.push(game_id.clone());
                } else {
                    refresh_status(&conn, &game_id)?;
                }
            }
            Err(e) => {
                let n = attempts + 1;
                let next = (chrono::Utc::now() + chrono::Duration::seconds(backoff_secs(n))).to_rfc3339();
                let conn = ctx.conn()?;
                conn.execute(
                    "UPDATE sync_queue SET status = 'failed', attempts = ?2, last_error = ?3, next_attempt_at = ?4 WHERE id = ?1",
                    params![qid, n, e.to_string(), next],
                )?;
                refresh_status(&conn, &game_id)?;
                rep.failed += 1;
                if is_offline(&e) {
                    rep.offline = true;
                    break;
                }
            }
        }
    }
    rep.remaining = ctx.conn()?.query_row("SELECT count(*) FROM sync_queue", [], |r| r.get::<_, i64>(0))? as usize;
    Ok(rep)
}

/// Copy one snapshot from the outbox to the cloud and publish it. Returns true
/// when publishing found a conflict.
fn upload_snapshot(ctx: &Ctx, cloud: &Cloud, game_id: &str, snap_id: &str) -> AppResult<bool> {
    let prefix = format!("games/{game_id}/{snap_id}/");
    let meta_key = format!("{prefix}meta.json");
    let keys = cloud.outbox.list(&prefix)?;
    let meta: SnapshotMeta = if keys.is_empty() {
        // Uploaded already (e.g. crash after upload, before the queue row was removed).
        serde_json::from_slice(&cloud.remote.get_bytes(&meta_key).map_err(|_| AppError::Msg("Snapshot files are missing from the outbox".into()))?)?
    } else {
        for k in keys.iter().filter(|k| **k != meta_key) {
            let tmp = tempfile::NamedTempFile::new_in(ctx.data_dir)?;
            cloud.outbox.get_file(k, tmp.path())?;
            cloud.remote.put_file(k, tmp.path())?;
        }
        let bytes = cloud.outbox.get_bytes(&meta_key)?;
        cloud.remote.put_bytes(&meta_key, &bytes)?; // commit marker, last
        serde_json::from_slice(&bytes)?
    };
    ctx.conn()?.execute("UPDATE snapshots SET uploaded_at = ?2 WHERE id = ?1", params![snap_id, chrono::Utc::now().to_rfc3339()])?;
    let conflict = if meta.kind == "safety" { false } else { publish(ctx, cloud, game_id, &meta)? };
    cloud.outbox.delete(&prefix)?;
    Ok(conflict)
}

/// Point the manifest at this snapshot unless another device moved on meanwhile.
fn publish(ctx: &Ctx, cloud: &Cloud, game_id: &str, meta: &SnapshotMeta) -> AppResult<bool> {
    let (key, base, name) = {
        let conn = ctx.conn()?;
        let (base, name): (Option<String>, String) = conn.query_row("SELECT cloud_base_hash, name FROM games WHERE id = ?1", [game_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        (cloud_key(&conn, game_id)?, base, name)
    };
    let self_id = ctx.settings.device_id.clone();
    let mine = Latest::from_meta(meta);
    let winner = update_manifest(cloud.remote.as_ref(), |m| {
        register_self(m, ctx);
        if let Some(fp) = &meta.key_fingerprint {
            if !m.encryption_keys.iter().any(|k| &k.fingerprint == fp) {
                m.encryption_keys.push(KeyEntry { fingerprint: fp.clone(), first_device: ctx.settings.device_name.clone(), added_at: meta.created_at.clone() });
            }
        }
        let e = m.games.entry(key.clone()).or_default();
        e.name = name.clone();
        if e.by_device.get(&self_id).is_none_or(|l| l.created_at < mine.created_at) {
            e.by_device.insert(self_id.clone(), mine.clone());
        }
        match &e.latest {
            Some(l) if l.sync_hash == mine.sync_hash => None,
            // Another device published something we never saw: don't overwrite it.
            Some(l) if l.device_id != self_id && base.as_deref() != Some(l.sync_hash.as_str()) => Some(l.clone()),
            // An older queued upload of ours finishing late.
            Some(l) if l.device_id == self_id && l.created_at > mine.created_at => None,
            _ => {
                e.latest = Some(mine.clone());
                None
            }
        }
    })?;
    let conn = ctx.conn()?;
    match winner {
        None => {
            conn.execute("UPDATE games SET cloud_base_hash = ?2 WHERE id = ?1", params![game_id, meta.sync_hash])?;
            Ok(false)
        }
        Some(theirs) => {
            drop(conn);
            let paths = savepaths::list(&*ctx.conn()?, game_id)?;
            let a = Attention {
                kind: "conflict".into(),
                message: format!("{} and {} both changed these saves", ctx.settings.device_name, theirs.device_name),
                local: Some(Side { snapshot_id: Some(meta.id.clone()), ..local_side(ctx, game_id, &paths)? }),
                cloud: Some(cloud_side(&theirs)),
                key_fingerprint: None,
            };
            set_attention(&*ctx.conn()?, game_id, Some(&a))?;
            Ok(true)
        }
    }
}

// ------------------------------------------------------------------ sync

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameSync {
    pub game_id: String,
    pub game_name: String,
    pub state: SyncState,
    /// uploaded | queued | restored | conflict | needs_mapping | needs_key | skipped | unchanged | error
    pub action: String,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    pub games: Vec<GameSync>,
    pub queue: QueueReport,
    pub devices: usize,
}

/// Data dirs with a sync in progress (one app = one data dir; tests use several).
static SYNCING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

struct SyncGuard(PathBuf);
impl Drop for SyncGuard {
    fn drop(&mut self) {
        if let Ok(mut v) = SYNCING.lock() {
            v.retain(|p| p != &self.0);
        }
    }
}

pub fn is_syncing() -> bool {
    SYNCING.lock().map(|v| !v.is_empty()).unwrap_or(false)
}

/// Full sync: register this device, reconcile every game with save locations,
/// then flush the queue. `running` games are skipped (never touch live saves).
pub fn sync_all(ctx: &Ctx, cloud: &Cloud, running: &HashSet<String>) -> AppResult<SyncReport> {
    let _g = {
        let mut v = SYNCING.lock().map_err(|_| AppError::Msg("sync lock poisoned".into()))?;
        if v.iter().any(|p| p == ctx.data_dir) {
            return Err(AppError::Msg("A sync is already running".into()));
        }
        v.push(ctx.data_dir.to_path_buf());
        SyncGuard(ctx.data_dir.to_path_buf())
    };
    // Uploads first, so this device's latest is published before comparing.
    let mut rep = SyncReport { queue: process_queue(ctx, cloud)?, ..Default::default() };
    if rep.queue.offline {
        return Ok(rep);
    }
    let manifest = match update_manifest(cloud.remote.as_ref(), |m| {
        register_self(m, ctx);
        m.clone()
    }) {
        Ok(m) => m,
        Err(e) if is_offline(&e) => {
            rep.queue.offline = true;
            return Ok(rep);
        }
        Err(e) => return Err(e),
    };
    store_devices(&*ctx.conn()?, &manifest, &ctx.settings.device_id)?;
    rep.devices = manifest.devices.len();
    if ctx.settings.library.auto_find_saves {
        expect_saves(ctx, &manifest, running)?;
    }

    let games: Vec<(String, String)> = {
        let conn = ctx.conn()?;
        let mut stmt = conn.prepare("SELECT id, name FROM games WHERE EXISTS (SELECT 1 FROM game_paths p WHERE p.game_id = games.id AND p.kind = 'save') ORDER BY name")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>, _>>()?;
        rows
    };
    for (id, name) in games {
        if running.contains(&id) {
            rep.games.push(GameSync { game_id: id, game_name: name, state: SyncState::InSync, action: "skipped".into(), detail: Some("Game is running".into()) });
            continue;
        }
        let out = sync_game(ctx, cloud, &manifest, &id).unwrap_or_else(|e| GameSync {
            game_id: id.clone(),
            game_name: name.clone(),
            state: SyncState::InSync,
            action: "error".into(),
            detail: Some(e.to_string()),
        });
        rep.games.push(out);
    }
    let q = process_queue(ctx, cloud)?;
    rep.queue.uploaded += q.uploaded;
    rep.queue.failed += q.failed;
    rep.queue.remaining = q.remaining;
    rep.queue.offline |= q.offline;
    rep.queue.conflicts.extend(q.conflicts);
    Ok(rep)
}

/// Games installed here but never played have no save folder yet. When the cloud has saves
/// for one, look up where they belong, so they are waiting before the first launch.
fn expect_saves(ctx: &Ctx, manifest: &Manifest, running: &HashSet<String>) -> AppResult<()> {
    let waiting: Vec<String> = {
        let conn = ctx.conn()?;
        let mut stmt = conn.prepare("SELECT id FROM games WHERE saves_managed = 0 AND NOT EXISTS (SELECT 1 FROM game_paths p WHERE p.game_id = games.id)")?;
        let ids = stmt.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        let mut out = vec![];
        for id in ids {
            if !running.contains(&id) && manifest.games.get(&cloud_key(&conn, &id)?).is_some_and(|e| e.latest.is_some()) {
                out.push(id);
            }
        }
        out
    };
    if waiting.is_empty() {
        return Ok(());
    }
    // Not downloaded yet: a sync follows once it is.
    let Ok(places) = crate::ludusavi::load(ctx.data_dir) else { return Ok(()) };
    for id in waiting {
        if let Err(e) = crate::autosaves::expect(ctx.db, &places, &id) {
            log::warn!("save location for a cloud game: {e}");
        }
    }
    Ok(())
}

pub fn sync_game(ctx: &Ctx, cloud: &Cloud, manifest: &Manifest, game_id: &str) -> AppResult<GameSync> {
    let (paths, key, base, name) = {
        let conn = ctx.conn()?;
        let (base, name): (Option<String>, String) = conn.query_row("SELECT cloud_base_hash, name FROM games WHERE id = ?1", [game_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        (savepaths::list(&conn, game_id)?, cloud_key(&conn, game_id)?, base, name)
    };
    let latest = manifest.games.get(&key).and_then(|e| e.latest.clone());
    let local = backup::live_sync_hash(&paths)?;
    let state = classify(local.as_deref(), base.as_deref(), latest.as_ref(), &ctx.settings.device_id);
    let done = |action: &str, detail: Option<String>| GameSync { game_id: game_id.into(), game_name: name.clone(), state, action: action.into(), detail };

    // A pending conflict stays until the user resolves it.
    if attention(&*ctx.conn()?, game_id)?.is_some_and(|a| a.kind == "conflict") && state != SyncState::InSync {
        return Ok(done("conflict", None));
    }
    match state {
        SyncState::InSync => {
            let conn = ctx.conn()?;
            if let Some(h) = &local {
                conn.execute("UPDATE games SET cloud_base_hash = ?2 WHERE id = ?1", params![game_id, h])?;
            }
            set_attention(&conn, game_id, None)?;
            Ok(done("unchanged", None))
        }
        SyncState::LocalOnly | SyncState::LocalAhead => {
            let out = backup::backup(ctx, BackupRequest { game_id, kind: "auto", tag: None, force: false })?;
            match out {
                BackupOutcome::Created { .. } => {
                    set_attention(&*ctx.conn()?, game_id, None)?;
                    Ok(done("queued", None))
                }
                BackupOutcome::Unchanged { snapshot_id } => {
                    // Already backed up: make sure that snapshot is on its way up.
                    let uploaded: Option<String> = ctx.conn()?.query_row("SELECT uploaded_at FROM snapshots WHERE id = ?1", [&snapshot_id], |r| r.get(0))?;
                    if uploaded.is_none() {
                        enqueue_upload(&*ctx.conn()?, game_id, &snapshot_id, false)?;
                    } else {
                        // Uploaded but not the published latest (e.g. after resolving a conflict).
                        let meta = backup::load_meta(ctx, &snapshot_id)?;
                        publish(ctx, cloud, game_id, &meta)?;
                    }
                    set_attention(&*ctx.conn()?, game_id, None)?;
                    Ok(done("queued", None))
                }
                BackupOutcome::Blocked { warnings } => Ok(done("error", Some(warnings.join("; ")))),
            }
        }
        SyncState::RemoteAhead => {
            let latest = latest.expect("remote ahead has a remote");
            pull(ctx, cloud, game_id, &latest).map(|(action, detail)| done(&action, detail))
        }
        SyncState::Conflict => {
            let latest = latest.expect("conflict has a remote");
            let a = Attention {
                kind: "conflict".into(),
                message: format!("{} and {} both changed these saves since they last synced", ctx.settings.device_name, latest.device_name),
                local: Some(local_side(ctx, game_id, &paths)?),
                cloud: Some(cloud_side(&latest)),
                key_fingerprint: None,
            };
            set_attention(&*ctx.conn()?, game_id, Some(&a))?;
            Ok(done("conflict", None))
        }
    }
}

/// Make sure the cloud's latest snapshot is in the local timeline; returns its id.
pub fn index_remote(ctx: &Ctx, cloud: &Cloud, game_id: &str, l: &Latest) -> AppResult<String> {
    let known: Option<String> = ctx.conn()?.query_row("SELECT id FROM snapshots WHERE id = ?1", [&l.snapshot_id], |r| r.get(0)).optional()?;
    if known.is_none() {
        let meta: SnapshotMeta = serde_json::from_slice(&cloud.remote.get_bytes(&format!("games/{}/{}/meta.json", l.folder, l.snapshot_id))?)?;
        if meta.sha256 != l.sha256 {
            return Err(AppError::Msg("The cloud's manifest and snapshot disagree — try again after the other device finishes syncing".into()));
        }
        backup::import_remote(&*ctx.conn()?, game_id, &meta, &l.folder, cloud.remote.id())?;
    }
    Ok(l.snapshot_id.clone())
}

/// Bring the cloud's newer save here (safety snapshot first, inside restore).
fn pull(ctx: &Ctx, cloud: &Cloud, game_id: &str, l: &Latest) -> AppResult<(String, Option<String>)> {
    if l.encrypted {
        let mine = ctx.vault_key().ok().map(|k| crate::vault::fingerprint(&k));
        if mine.as_deref() != l.key_fingerprint.as_deref() {
            let a = Attention {
                kind: "needs_key".into(),
                message: format!("{}'s saves are encrypted with Vault Key {} — import that key on this device", l.device_name, l.key_fingerprint.as_deref().unwrap_or("?")),
                local: None,
                cloud: Some(cloud_side(l)),
                key_fingerprint: l.key_fingerprint.clone(),
            };
            set_attention(&*ctx.conn()?, game_id, Some(&a))?;
            return Ok(("needs_key".into(), None));
        }
    }
    let snap_id = index_remote(ctx, cloud, game_id, l)?;
    let foreign = backup::loc(&*ctx.conn()?, &snap_id)?.foreign;
    let map = if foreign {
        let meta = backup::load_meta(ctx, &snap_id)?;
        let mapping = crate::pairs::mapping_for(&*ctx.conn()?, game_id, &meta)?;
        match mapping {
            Some(m) => Some(m),
            None => {
                let a = Attention {
                    kind: "needs_mapping".into(),
                    message: format!("{} has newer saves — map its save folder to one on this device in Sync Pairs", l.device_name),
                    local: None,
                    cloud: Some(cloud_side(l)),
                    key_fingerprint: None,
                };
                set_attention(&*ctx.conn()?, game_id, Some(&a))?;
                return Ok(("needs_mapping".into(), None));
            }
        }
    } else {
        None
    };
    let rep = backup::restore_mapped(ctx, &snap_id, false, map.as_ref())?;
    let conn = ctx.conn()?;
    conn.execute("UPDATE games SET cloud_base_hash = ?2 WHERE id = ?1", params![game_id, l.sync_hash])?;
    set_attention(&conn, game_id, None)?;
    Ok(("restored".into(), Some(format!("{} files from {}", rep.files_restored, l.device_name))))
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    KeepLocal,
    UseCloud,
}

/// Settle a conflict. Keep local: back up what's here and publish it over the
/// cloud's. Use cloud: restore the cloud's latest (a safety snapshot of the local
/// saves is taken first, so nothing is lost either way).
pub fn resolve(ctx: &Ctx, cloud: &Cloud, game_id: &str, choice: Resolution) -> AppResult<GameSync> {
    let key = cloud_key(&*ctx.conn()?, game_id)?;
    let (manifest, _) = read_manifest(cloud.remote.as_ref())?;
    let latest = manifest.games.get(&key).and_then(|e| e.latest.clone());
    let name = crate::games::get(&*ctx.conn()?, game_id)?.name;
    match choice {
        Resolution::UseCloud => {
            let l = latest.ok_or_else(|| AppError::Msg("The cloud has no saves for this game".into()))?;
            let (action, detail) = pull(ctx, cloud, game_id, &l)?;
            Ok(GameSync { game_id: game_id.into(), game_name: name, state: SyncState::RemoteAhead, action, detail })
        }
        Resolution::KeepLocal => {
            // Treat the cloud's latest as seen, so publishing ours replaces it.
            let conn = ctx.conn()?;
            conn.execute(
                "UPDATE games SET cloud_base_hash = ?2, cloud_conflict = NULL WHERE id = ?1",
                params![game_id, latest.as_ref().map(|l| l.sync_hash.clone())],
            )?;
            drop(conn);
            if let Some(l) = &latest {
                // Keep the other device's version reachable in the timeline.
                let _ = index_remote(ctx, cloud, game_id, l);
            }
            let out = backup::backup(ctx, BackupRequest { game_id, kind: "manual", tag: Some("Kept over cloud"), force: true })?;
            if let BackupOutcome::Created { snapshot, .. } = &out {
                let conn = ctx.conn()?;
                conn.execute("DELETE FROM sync_queue WHERE snapshot_id = ?1", [&snapshot.id])?;
                enqueue_upload(&conn, game_id, &snapshot.id, true)?;
            }
            let q = process_queue(ctx, cloud)?;
            refresh_status(&*ctx.conn()?, game_id)?;
            let action = if q.offline { "queued" } else { "uploaded" };
            Ok(GameSync { game_id: game_id.into(), game_name: name, state: SyncState::LocalAhead, action: action.into(), detail: None })
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::storage::{LocalProvider, TieredProvider};
    use std::fs;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    fn latest(hash: &str, device: &str) -> Latest {
        Latest { sync_hash: hash.into(), device_id: device.into(), ..Default::default() }
    }

    #[test]
    fn classify_covers_every_case() {
        use SyncState::*;
        let me = "me";
        assert_eq!(classify(None, None, None, me), InSync);
        assert_eq!(classify(Some("a"), None, None, me), LocalOnly);
        assert_eq!(classify(Some("a"), Some("x"), Some(&latest("a", "pc")), me), InSync);
        // Changed here; cloud still at the agreed base.
        assert_eq!(classify(Some("b"), Some("a"), Some(&latest("a", "pc")), me), LocalAhead);
        // The cloud's latest is our own upload: we're ahead whatever the base.
        assert_eq!(classify(Some("c"), Some("a"), Some(&latest("b", me)), me), LocalAhead);
        // Unchanged here; another device moved on.
        assert_eq!(classify(Some("a"), Some("a"), Some(&latest("b", "pc")), me), RemoteAhead);
        // Fresh install with no saves yet.
        assert_eq!(classify(None, None, Some(&latest("b", "pc")), me), RemoteAhead);
        // Both moved.
        assert_eq!(classify(Some("c"), Some("a"), Some(&latest("b", "pc")), me), Conflict);
        // Never synced, different saves on both sides.
        assert_eq!(classify(Some("c"), None, Some(&latest("b", "pc")), me), Conflict);
        assert_eq!(backoff_secs(1), 30);
        assert_eq!(backoff_secs(2), 60);
        assert_eq!(backoff_secs(8), 3600);
        assert_eq!(normalize("Stardew Valley™"), "stardew valley");
        assert_eq!(normalize("  DOOM: Eternal "), "doom eternal");
    }

    /// A remote that can be switched off, to simulate going offline.
    struct Flaky {
        inner: LocalProvider,
        down: Arc<AtomicBool>,
    }
    impl Flaky {
        fn check(&self) -> AppResult<()> {
            if self.down.load(Ordering::SeqCst) {
                return Err(AppError::Msg("Network error: offline".into()));
            }
            Ok(())
        }
    }
    impl CloudProvider for Flaky {
        fn id(&self) -> &'static str {
            "gdrive"
        }
        fn describe(&self) -> String {
            "test cloud".into()
        }
        fn put_file(&self, k: &str, s: &Path) -> AppResult<()> {
            self.check()?;
            self.inner.put_file(k, s)
        }
        fn put_bytes(&self, k: &str, b: &[u8]) -> AppResult<()> {
            self.check()?;
            self.inner.put_bytes(k, b)
        }
        fn get_file(&self, k: &str, d: &Path) -> AppResult<()> {
            self.check()?;
            self.inner.get_file(k, d)
        }
        fn get_bytes(&self, k: &str) -> AppResult<Vec<u8>> {
            self.check()?;
            self.inner.get_bytes(k)
        }
        fn exists(&self, k: &str) -> AppResult<bool> {
            self.check()?;
            self.inner.exists(k)
        }
        fn delete(&self, k: &str) -> AppResult<()> {
            self.check()?;
            self.inner.delete(k)
        }
        fn list(&self, p: &str) -> AppResult<Vec<String>> {
            self.check()?;
            self.inner.list(p)
        }
    }

    /// One simulated machine: its own DB, data dir and save folder, sharing a cloud.
    pub struct Device {
        pub db: Mutex<Connection>,
        pub dir: tempfile::TempDir,
        pub saves: std::path::PathBuf,
        pub game_id: String,
        pub settings: crate::settings::Settings,
        pub cloud: Cloud,
    }

    impl Device {
        pub fn new(name: &str, remote: Arc<dyn CloudProvider>) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let mut conn = Connection::open_in_memory().unwrap();
            conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
            crate::db::migrate(&mut conn).unwrap();
            let game = crate::games::add(&conn, serde_json::from_value(serde_json::json!({ "name": "Stardew Valley", "source": "local" })).unwrap()).unwrap();
            let saves = dir.path().join("Saves");
            fs::create_dir_all(&saves).unwrap();
            savepaths::add(&conn, &game.id, "save", &saves.to_string_lossy(), "macos", "manual").unwrap();
            let settings = crate::settings::Settings { device_name: name.into(), ..Default::default() };
            let outbox = Arc::new(LocalProvider::new(dir.path().join("outbox")).unwrap());
            Self { db: Mutex::new(conn), dir, saves, game_id: game.id, settings, cloud: Cloud { remote, outbox } }
        }
        pub fn ctx(&self) -> Ctx<'_> {
            let mut c = Ctx::new(&self.db, self.dir.path(), self.settings.clone(), Box::new(TieredProvider(self.cloud.clone())));
            c.key_override = Some([7u8; 32]);
            c
        }
        pub fn write(&self, name: &str, body: &str) {
            fs::write(self.saves.join(name), body).unwrap();
        }
        pub fn read(&self, name: &str) -> String {
            fs::read_to_string(self.saves.join(name)).unwrap_or_default()
        }
        pub fn sync(&self) -> SyncReport {
            sync_all(&self.ctx(), &self.cloud, &HashSet::new()).unwrap()
        }
        pub fn status(&self) -> String {
            self.db.lock().unwrap().query_row("SELECT sync_status FROM games WHERE id = ?1", [&self.game_id], |r| r.get(0)).unwrap()
        }
        /// Map each of the other device's save folders to the same-named folder
        /// here (what the Sync Pairs screen stores).
        pub fn map_from(&self, other: &Device) {
            let theirs = savepaths::list(&other.db.lock().unwrap(), &other.game_id).unwrap();
            let mut roots = serde_json::Map::new();
            for p in theirs {
                let local = self.dir.path().join(Path::new(&p.path).file_name().unwrap());
                fs::create_dir_all(&local).unwrap();
                roots.insert(p.id, serde_json::json!(local.to_string_lossy()));
            }
            let conn = self.db.lock().unwrap();
            let mapping = serde_json::json!({ "roots": roots });
            crate::pairs::save_mapping_for_device(&conn, &self.settings.device_id, &self.game_id, &other.settings.device_id, &other.settings.device_name, &mapping.to_string())
                .unwrap();
        }
    }

    fn cloud_dir() -> (tempfile::TempDir, Arc<AtomicBool>, Arc<dyn CloudProvider>) {
        let d = tempfile::tempdir().unwrap();
        let down = Arc::new(AtomicBool::new(false));
        let remote: Arc<dyn CloudProvider> = Arc::new(Flaky { inner: LocalProvider::new(d.path()).unwrap(), down: down.clone() });
        (d, down, remote)
    }

    #[test]
    fn offline_backups_queue_then_upload_with_backoff() {
        let (_d, down, remote) = cloud_dir();
        let mac = Device::new("Mac", remote.clone());
        mac.write("farm.sav", "day 1");
        down.store(true, Ordering::SeqCst);
        let rep = mac.sync();
        assert!(rep.queue.offline);
        // Offline: no manifest read happened, but the backup itself is safe in the outbox.
        let ctx = mac.ctx();
        backup::backup(&ctx, BackupRequest { game_id: &mac.game_id, kind: "manual", tag: None, force: false }).unwrap();
        assert_eq!(mac.status(), "queued");
        let q = queue_list(&mac.db.lock().unwrap()).unwrap();
        assert_eq!(q.len(), 1);
        let rep = process_queue(&ctx, &mac.cloud).unwrap();
        assert!(rep.offline && rep.failed == 1);
        let q = queue_list(&mac.db.lock().unwrap()).unwrap();
        assert_eq!((q[0].attempts, q[0].status.as_str()), (1, "failed"));
        assert!(q[0].last_error.as_deref().unwrap().contains("offline"));
        assert!(q[0].next_attempt_at.is_some());
        // Not due yet: nothing is attempted.
        down.store(false, Ordering::SeqCst);
        assert_eq!(process_queue(&ctx, &mac.cloud).unwrap().uploaded, 0);
        // "Retry now" → uploads, publishes, clears the badge.
        retry_now(&mac.db.lock().unwrap()).unwrap();
        let rep = process_queue(&ctx, &mac.cloud).unwrap();
        assert_eq!((rep.uploaded, rep.remaining), (1, 0));
        assert_eq!(mac.status(), "synced");
        let (m, _) = read_manifest(remote.as_ref()).unwrap();
        let l = m.games["name:stardew valley"].latest.clone().unwrap();
        assert_eq!(l.device_name, "Mac");
        assert!(m.devices.contains_key(&mac.settings.device_id));
        assert!(mac.cloud.outbox.list("games/").unwrap().is_empty(), "outbox emptied after upload");
        // Still restorable — now from the cloud.
        mac.write("farm.sav", "oops");
        let snaps = backup::list_snapshots(&mac.db.lock().unwrap(), &mac.game_id).unwrap();
        assert_eq!(snaps[0].cloud, "uploaded");
        backup::restore(&ctx, &snaps[0].id, false).unwrap();
        assert_eq!(mac.read("farm.sav"), "day 1");
    }

    #[test]
    fn two_devices_hand_off_and_detect_conflicts() {
        let (_d, _down, remote) = cloud_dir();
        let mac = Device::new("Mac (CrossOver)", remote.clone());
        let pc = Device::new("Gaming PC", remote.clone());
        mac.write("farm.sav", "spring");
        mac.sync();

        // PC has no saves and no mapping yet → asks for one rather than guessing.
        // (Its single save folder vs Mac's single save root is a confident match, so
        //  remove that by giving PC two save folders.)
        let extra = pc.dir.path().join("Other");
        fs::create_dir_all(&extra).unwrap();
        savepaths::add(&pc.db.lock().unwrap(), &pc.game_id, "save", &extra.to_string_lossy(), "windows", "manual").unwrap();
        let rep = pc.sync();
        assert_eq!(rep.games[0].action, "needs_mapping");
        assert_eq!(attention(&pc.db.lock().unwrap(), &pc.game_id).unwrap().unwrap().kind, "needs_mapping");
        pc.map_from(&mac);
        let rep = pc.sync();
        assert_eq!(rep.games[0].action, "restored", "{:?}", rep.games[0]);
        assert_eq!(pc.read("farm.sav"), "spring");
        assert_eq!(pc.status(), "synced");

        // PC plays on → Mac pulls it.
        pc.write("farm.sav", "summer");
        let rep = pc.sync();
        assert_eq!(rep.games[0].action, "queued", "{:?}", rep.games[0]);
        mac.map_from(&pc);
        assert_eq!(mac.sync().games[0].action, "restored");
        assert_eq!(mac.read("farm.sav"), "summer");
        // Synced again: nothing to do on either side.
        assert_eq!(mac.sync().games[0].action, "unchanged");
        assert_eq!(pc.sync().games[0].action, "unchanged");

        // Both play offline → conflict, surfaced with both sides' details.
        mac.write("farm.sav", "fall (mac)");
        pc.write("farm.sav", "fall (pc)");
        pc.sync();
        let rep = mac.sync();
        assert_eq!(rep.games[0].action, "conflict");
        assert_eq!(mac.status(), "conflict");
        let a = attention(&mac.db.lock().unwrap(), &mac.game_id).unwrap().unwrap();
        assert_eq!(a.cloud.as_ref().unwrap().device_name, "Gaming PC");
        assert_eq!(a.local.as_ref().unwrap().device_name, "Mac (CrossOver)");
        assert!(a.local.as_ref().unwrap().modified_at.as_deref().unwrap().ends_with("+00:00"), "stored in UTC");
        assert_eq!(a.local.as_ref().unwrap().size_bytes, "fall (mac)".len() as u64);
        // The conflict sticks until resolved.
        assert_eq!(mac.sync().games[0].action, "conflict");

        // Keep Mac's: it becomes the cloud's latest. PC published its version and
        // hasn't changed since, so it simply takes Mac's (keeping its own as a safety snapshot).
        let r = resolve(&mac.ctx(), &mac.cloud, &mac.game_id, Resolution::KeepLocal).unwrap();
        assert_eq!(r.action, "uploaded");
        assert_eq!(mac.status(), "synced");
        assert_eq!(pc.sync().games[0].action, "restored");
        assert_eq!(pc.read("farm.sav"), "fall (mac)");
        assert_eq!(mac.sync().games[0].action, "unchanged");

        // Another conflict, settled the other way: PC uses the cloud's (Mac's) version.
        mac.write("farm.sav", "winter (mac)");
        pc.write("farm.sav", "winter (pc)");
        mac.sync();
        assert_eq!(pc.sync().games[0].action, "conflict");
        let r = resolve(&pc.ctx(), &pc.cloud, &pc.game_id, Resolution::UseCloud).unwrap();
        assert_eq!(r.action, "restored");
        assert_eq!(pc.read("farm.sav"), "winter (mac)");
        // PC's own version survived as a safety snapshot.
        let snaps = backup::list_snapshots(&pc.db.lock().unwrap(), &pc.game_id).unwrap();
        assert!(snaps.iter().any(|s| s.kind == "safety"));
        assert!(snaps.iter().any(|s| s.cloud == "remote"), "Mac's snapshots appear in PC's timeline");
        assert_eq!(mac.sync().games[0].action, "unchanged");
        assert_eq!(pc.sync().games[0].action, "unchanged");
    }

    const STARDEW: &str = "Stardew Valley:\n  files:\n    <winAppData>/StardewValley/Saves:\n      tags: [save]\n      when:\n        - os: windows\n    <winAppData>/StardewValley/default_options:\n      tags: [config]\n      when:\n        - os: windows\n    <home>/.config/StardewValley/Saves:\n      tags: [save]\n      when:\n        - os: mac\n";

    /// The Mac with Stardew's real folder layout, already backed up to the cloud.
    fn stardew_mac(remote: &Arc<dyn CloudProvider>) -> Device {
        let mut mac = Device::new("Mac", remote.clone());
        mac.saves = mac.dir.path().join(".config/StardewValley/Saves");
        fs::create_dir_all(mac.saves.join("Farm_1")).unwrap();
        {
            let c = mac.db.lock().unwrap();
            c.execute("DELETE FROM game_paths", []).unwrap();
            savepaths::add(&c, &mac.game_id, "save", &mac.saves.to_string_lossy(), "macos", "ludusavi").unwrap();
        }
        mac.write("Farm_1/Farm_1", "year 1");
        mac.write("Farm_1/SaveGameInfo", "info");
        mac.sync();
        mac
    }

    /// A PC with the game installed and no save location known. It is a Windows
    /// folder tree inside a temp folder, so this runs on every system.
    fn stardew_pc(remote: &Arc<dyn CloudProvider>) -> Device {
        let mut pc = Device::new("PC", remote.clone());
        let drive = pc.dir.path().join("pc");
        fs::create_dir_all(drive.join("drive_c/users/player/AppData/Roaming")).unwrap();
        pc.saves = drive.join("drive_c/users/player/AppData/Roaming/StardewValley/Saves");
        {
            let c = pc.db.lock().unwrap();
            c.execute("DELETE FROM game_paths", []).unwrap();
            c.execute("INSERT INTO bottles (id, kind, name, path, detected_at) VALUES ('b', 'wine', 'PC', ?1, 'x')", [drive.to_string_lossy()]).unwrap();
            c.execute("UPDATE games SET source = 'wine', bottle_id = 'b'", []).unwrap();
        }
        let places = crate::ludusavi::parse_yaml(STARDEW.as_bytes()).unwrap();
        fs::create_dir_all(pc.dir.path().join("ludusavi")).unwrap();
        fs::write(pc.dir.path().join("ludusavi/index.json"), serde_json::to_vec(&places).unwrap()).unwrap();
        pc
    }

    #[test]
    fn a_new_pc_gets_the_saves_before_the_game_was_ever_played() {
        let (_d, _down, remote) = cloud_dir();
        let mac = stardew_mac(&remote);
        let pc = stardew_pc(&remote);
        assert!(!pc.saves.exists());
        let rep = pc.sync();
        assert_eq!(rep.games.len(), 1, "the game must not be skipped silently");
        assert_eq!(rep.games[0].action, "restored", "{:?}", rep.games[0]);
        assert_eq!((pc.read("Farm_1/Farm_1"), pc.read("Farm_1/SaveGameInfo")), ("year 1".into(), "info".into()));
        assert_eq!(pc.sync().games[0].action, "unchanged");

        // Played on the PC, then back on the Mac, without any mapping by hand.
        pc.write("Farm_1/Farm_1", "year 2");
        assert_eq!(pc.sync().games[0].action, "queued");
        assert_eq!(mac.sync().games[0].action, "restored");
        assert_eq!((mac.read("Farm_1/Farm_1"), mac.read("Farm_1/SaveGameInfo")), ("year 2".into(), "info".into()));
        assert_eq!(pc.sync().games[0].action, "unchanged");
    }

    #[test]
    fn a_pc_with_its_own_farm_is_asked_first() {
        let (_d, _down, remote) = cloud_dir();
        let mac = stardew_mac(&remote);
        let pc = stardew_pc(&remote);
        fs::create_dir_all(pc.saves.join("Other_2")).unwrap();
        pc.write("Other_2/Other_2", "pc farm");
        crate::autosaves::apply(&pc.db, &crate::ludusavi::parse_yaml(STARDEW.as_bytes()).unwrap(), None).unwrap();
        assert_eq!(pc.sync().games[0].action, "conflict");
        assert_eq!(pc.read("Other_2/Other_2"), "pc farm");
        assert_eq!(mac.sync().games[0].action, "unchanged");
        assert_eq!(mac.read("Farm_1/Farm_1"), "year 1");
    }

    #[test]
    fn encrypted_cloud_saves_ask_for_the_matching_key() {
        let (_d, _down, remote) = cloud_dir();
        let mut mac = Device::new("Mac", remote.clone());
        mac.settings.backup.encryption_enabled = true;
        mac.write("farm.sav", "secret farm");
        mac.sync();
        let (m, _) = read_manifest(remote.as_ref()).unwrap();
        let l = m.games["name:stardew valley"].latest.clone().unwrap();
        let fp = crate::vault::fingerprint(&[7u8; 32]);
        assert!(l.encrypted);
        assert_eq!(l.key_fingerprint.as_deref(), Some(fp.as_str()));
        assert_eq!(m.encryption_keys[0].fingerprint, fp);

        let pc = Device::new("PC", remote.clone());
        pc.map_from(&mac);
        let ctx = {
            let mut c = pc.ctx();
            c.key_override = Some([9u8; 32]); // different key
            c
        };
        let rep = sync_all(&ctx, &pc.cloud, &HashSet::new()).unwrap();
        assert_eq!(rep.games[0].action, "needs_key");
        let a = attention(&pc.db.lock().unwrap(), &pc.game_id).unwrap().unwrap();
        assert_eq!(a.key_fingerprint.as_deref(), Some(fp.as_str()));
        assert!(pc.read("farm.sav").is_empty(), "nothing touched");
        // With the right key it restores.
        assert_eq!(pc.sync().games[0].action, "restored");
        assert_eq!(pc.read("farm.sav"), "secret farm");
    }

    #[test]
    fn manifest_cas_rejects_stale_writes() {
        let d = tempfile::tempdir().unwrap();
        let p = LocalProvider::new(d.path()).unwrap();
        assert!(p.put_if_version(MANIFEST, b"{\"version\":1}", None).unwrap());
        assert!(!p.put_if_version(MANIFEST, b"{}", None).unwrap(), "exists now");
        let (_, v) = p.get_versioned(MANIFEST).unwrap().unwrap();
        p.put_bytes(MANIFEST, b"{\"version\":1,\"devices\":{}}").unwrap(); // another device
        assert!(!p.put_if_version(MANIFEST, b"{}", Some(&v)).unwrap());
        let n = update_manifest(&p, |m| {
            m.games.insert("k".into(), GameEntry { name: "G".into(), ..Default::default() });
            m.games.len()
        })
        .unwrap();
        assert_eq!(n, 1);
        assert_eq!(read_manifest(&p).unwrap().0.games["k"].name, "G");
    }

    #[test]
    fn works_against_fake_google_drive() {
        let fake = crate::fake_drive::FakeDrive::start(&["tok-1"]);
        let mut drive = crate::drive::DriveProvider::with_api(
            Arc::new(crate::oauth::StaticToken(Mutex::new(vec!["tok-1".into()]))),
            crate::drive::DriveRoot::AppData,
            &fake.url,
        );
        drive.retry_delay = std::time::Duration::from_millis(2);
        let remote: Arc<dyn CloudProvider> = Arc::new(drive);
        let mac = Device::new("Mac", remote.clone());
        mac.write("farm.sav", "drive day");
        fake.set_offline(true);
        let rep = mac.sync();
        assert!(rep.queue.offline || rep.games.is_empty());
        backup::backup(&mac.ctx(), BackupRequest { game_id: &mac.game_id, kind: "manual", tag: None, force: false }).unwrap();
        assert_eq!(mac.status(), "queued");
        fake.set_offline(false);
        retry_now(&mac.db.lock().unwrap()).unwrap();
        let rep = mac.sync();
        assert_eq!(rep.queue.remaining, 0, "{rep:?}");
        assert!(fake.names().contains(&MANIFEST.to_string()));
        assert!(fake.names().iter().any(|n| n.ends_with("/data.tar.zst")));

        let pc = Device::new("PC", remote);
        pc.map_from(&mac);
        assert_eq!(pc.sync().games[0].action, "restored");
        assert_eq!(pc.read("farm.sav"), "drive day");
    }
}
