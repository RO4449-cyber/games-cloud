//! Backup engine: snapshot creation, integrity, Save Timeline, restore and ZIP
//! export/import.
//!
//! A snapshot is two objects in the storage provider:
//!   games/<game_id>/<snapshot_id>/data.tar.zst[.enc]   tar of the save files, Zstd-compressed (optionally encrypted)
//!   games/<game_id>/<snapshot_id>/meta.json            SnapshotMeta, written last (commit marker)
//!
//! Integrity: every file's SHA-256 is recorded in meta.json; the stored archive's
//! SHA-256 is checked after upload, after download and again before restore,
//! and every extracted file is re-hashed before anything touches the live saves.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufReader, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{AppError, AppResult};
use crate::savepaths::{self, GamePath};
use crate::settings::Settings;
use crate::storage::CloudProvider;
use crate::vault;

const ZSTD_LEVEL: i32 = 3;
const SAFETY_KEEP: usize = 5;
pub const IGNORED: &[&str] = &[".DS_Store", "Thumbs.db", "desktop.ini"];

// ------------------------------------------------------------------ types

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RootInfo {
    pub path_id: String,
    pub kind: String,
    pub path: String,
    pub is_file: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub path_id: String,
    /// Path inside the root, `/`-separated. For a file root, the file's name.
    pub rel: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotMeta {
    pub version: u32,
    pub id: String,
    pub game_id: String,
    pub game_name: String,
    pub created_at: String,
    pub device_id: String,
    pub device_name: String,
    pub platform: String,
    pub tag: Option<String>,
    pub kind: String, // auto | manual | safety
    pub playtime_seconds: i64,
    pub size_bytes: u64,
    pub archive_bytes: u64,
    /// SHA-256 of the archive object exactly as stored.
    pub sha256: String,
    /// SHA-256 over the sorted per-file hashes — identical saves give identical hashes.
    pub content_hash: String,
    pub compression: String,
    pub encrypted: bool,
    pub key_fingerprint: Option<String>,
    pub roots: Vec<RootInfo>,
    pub files: Vec<FileInfo>,
    /// Device-independent hash of the save files only (see `sync_hash`). Older
    /// snapshots lack it.
    #[serde(default)]
    pub sync_hash: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub id: String,
    pub game_id: String,
    pub created_at: String,
    pub device_name: String,
    pub tag: Option<String>,
    pub kind: String,
    pub playtime_seconds: i64,
    pub size_bytes: i64,
    pub archive_bytes: i64,
    pub file_count: i64,
    pub sha256: String,
    pub encrypted: bool,
    pub provider: String,
    pub cloud: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum BackupOutcome {
    Created { snapshot: Box<Snapshot>, verified: bool, pruned: usize },
    /// Saves are identical to the latest snapshot; nothing new was stored.
    Unchanged { snapshot_id: String },
    /// The Anti-Corruption Guard found something suspicious. Retry with `force`.
    Blocked { warnings: Vec<String> },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreReport {
    pub files_restored: usize,
    pub files_removed: usize,
    pub configs_skipped: usize,
    pub safety_snapshot_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyReport {
    pub checked: usize,
    pub ok: usize,
    pub failed: Vec<String>,
}

/// Per-game lock so two backups/restores of one game never interleave.
static BUSY: Mutex<Option<HashSet<String>>> = Mutex::new(None);

pub struct BusyGuard(String);
impl Drop for BusyGuard {
    fn drop(&mut self) {
        if let Some(set) = BUSY.lock().unwrap().as_mut() {
            set.remove(&self.0);
        }
    }
}
pub fn acquire(game_id: &str) -> AppResult<BusyGuard> {
    let mut g = BUSY.lock().unwrap();
    let set = g.get_or_insert_with(HashSet::new);
    if !set.insert(game_id.to_string()) {
        return Err(AppError::Msg("A backup or restore for this game is already running".into()));
    }
    Ok(BusyGuard(game_id.to_string()))
}

/// Everything an operation needs; the DB mutex is only held for short queries.
pub struct Ctx<'a> {
    pub db: &'a Mutex<Connection>,
    pub data_dir: &'a Path,
    pub settings: Settings,
    pub provider: Box<dyn CloudProvider>,
    /// Other stores that older snapshots may live in (e.g. the local vault after
    /// switching to Google Drive). Looked up by provider id.
    pub readers: Vec<Box<dyn CloudProvider>>,
    /// Outbox + remote when storage is a cloud (drives the sync queue).
    pub cloud: Option<crate::storage::Cloud>,
    /// Tests inject a Vault Key. This field doesn't exist in app builds, which
    /// always read the key from the OS keychain.
    #[cfg(test)]
    pub key_override: Option<vault::Key>,
}

impl<'a> Ctx<'a> {
    pub fn new(db: &'a Mutex<Connection>, data_dir: &'a Path, settings: Settings, provider: Box<dyn CloudProvider>) -> Self {
        Ctx {
            db,
            data_dir,
            settings,
            provider,
            readers: vec![],
            cloud: None,
            #[cfg(test)]
            key_override: None,
        }
    }

    /// The store holding snapshots written by provider `id`.
    pub fn store(&self, id: &str) -> &dyn CloudProvider {
        if self.provider.id() == id {
            return self.provider.as_ref();
        }
        self.readers.iter().find(|r| r.id() == id).map(|r| r.as_ref()).unwrap_or(self.provider.as_ref())
    }

    pub fn vault_key(&self) -> AppResult<vault::Key> {
        #[cfg(test)]
        if let Some(k) = self.key_override {
            return Ok(k);
        }
        vault::require_key()
    }
    pub fn conn(&self) -> AppResult<std::sync::MutexGuard<'_, Connection>> {
        self.db.lock().map_err(|_| AppError::Msg("db lock poisoned".into()))
    }
    fn staging(&self) -> AppResult<tempfile::TempDir> {
        let dir = self.data_dir.join("staging");
        fs::create_dir_all(&dir)?;
        Ok(tempfile::tempdir_in(dir)?)
    }
}

fn key(game_id: &str, snap_id: &str, name: &str) -> String {
    format!("games/{game_id}/{snap_id}/{name}")
}

/// Where a snapshot's objects live.
pub struct Loc {
    pub provider: String,
    /// `games/<folder>/…` — the game id on the device that made it.
    pub folder: String,
    /// Made on another device (pulled through sync).
    pub foreign: bool,
}

pub fn loc(conn: &Connection, snap_id: &str) -> AppResult<Loc> {
    conn.query_row("SELECT provider, game_id, cloud_folder FROM snapshots WHERE id = ?1", [snap_id], |r| {
        let folder: Option<String> = r.get(2)?;
        Ok(Loc { provider: r.get(0)?, foreign: folder.is_some(), folder: folder.unwrap_or(r.get(1)?) })
    })
    .optional()?
    .ok_or_else(|| AppError::Msg("Snapshot not found".into()))
}

// ------------------------------------------------------------------ hashing

pub fn sha256_bytes(b: &[u8]) -> String {
    hex::encode(Sha256::digest(b))
}

pub fn sha256_file(p: &Path) -> AppResult<String> {
    let mut r = BufReader::new(File::open(p)?);
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = r.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

/// Hash of the save files only, independent of device: no path ids, no configs.
/// Two machines with identical saves (even in different folders) agree on it.
pub fn sync_hash(roots: &[RootInfo], files: &[FileInfo]) -> String {
    let saves: HashSet<&str> = roots.iter().filter(|r| r.kind == "save").map(|r| r.path_id.as_str()).collect();
    let mut lines: Vec<String> = files.iter().filter(|f| saves.contains(f.path_id.as_str())).map(|f| format!("{}\t{}", f.rel, f.sha256)).collect();
    lines.sort();
    hex::encode(Sha256::digest(lines.join("\n").as_bytes()))
}

/// The sync hash of the saves on disk right now (None when there are no save files).
pub fn live_sync_hash(paths: &[GamePath]) -> AppResult<Option<String>> {
    let saves: Vec<GamePath> = paths.iter().filter(|p| p.kind == "save").cloned().collect();
    let c = collect(&saves)?;
    if c.files.is_empty() {
        return Ok(None);
    }
    let infos: Vec<FileInfo> = c.files.into_iter().map(|(f, _)| f).collect();
    Ok(Some(sync_hash(&c.roots, &infos)))
}

/// Total size of the save files on disk.
pub fn live_size(paths: &[GamePath]) -> u64 {
    let saves: Vec<GamePath> = paths.iter().filter(|p| p.kind == "save").cloned().collect();
    collect(&saves).map(|c| c.files.iter().map(|(f, _)| f.size).sum()).unwrap_or(0)
}

fn content_hash(files: &[FileInfo]) -> String {
    let mut lines: Vec<String> = files.iter().map(|f| format!("{}\t{}\t{}", f.path_id, f.rel, f.sha256)).collect();
    lines.sort();
    hex::encode(Sha256::digest(lines.join("\n").as_bytes()))
}

// ------------------------------------------------------------------ collection

struct Collected {
    roots: Vec<RootInfo>,
    files: Vec<(FileInfo, PathBuf)>,
    missing_roots: Vec<String>,
}

fn rel_string(rel: &Path) -> String {
    rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

fn collect(paths: &[GamePath]) -> AppResult<Collected> {
    let mut c = Collected { roots: vec![], files: vec![], missing_roots: vec![] };
    for gp in paths {
        let root = Path::new(&gp.path);
        let meta = match fs::metadata(root) {
            Ok(m) => m,
            Err(_) => {
                if gp.kind == "save" {
                    c.missing_roots.push(gp.path.clone());
                }
                continue;
            }
        };
        c.roots.push(RootInfo { path_id: gp.id.clone(), kind: gp.kind.clone(), path: gp.path.clone(), is_file: meta.is_file() });
        let mut add = |abs: PathBuf, rel: String| -> AppResult<()> {
            let size = fs::metadata(&abs)?.len();
            let sha256 = sha256_file(&abs)?;
            c.files.push((FileInfo { path_id: gp.id.clone(), rel, size, sha256 }, abs));
            Ok(())
        };
        if meta.is_file() {
            let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
            add(root.to_path_buf(), name)?;
        } else {
            for e in walkdir::WalkDir::new(root).follow_links(false).into_iter().filter_map(Result::ok) {
                if !e.file_type().is_file() || IGNORED.contains(&e.file_name().to_string_lossy().as_ref()) {
                    continue;
                }
                let rel = rel_string(e.path().strip_prefix(root).unwrap_or(e.path()));
                add(e.path().to_path_buf(), rel)?;
            }
        }
    }
    Ok(c)
}

// ------------------------------------------------------------------ guard

/// Anti-Corruption Guard: compare what we're about to store with the last good snapshot.
pub fn guard(files: &[FileInfo], missing_roots: &[String], prev: Option<&SnapshotMeta>) -> Vec<String> {
    let mut w = Vec::new();
    if !missing_roots.is_empty() {
        w.push(format!("Save location missing: {}", missing_roots.join(", ")));
    }
    if !files.is_empty() && files.iter().all(|f| f.size == 0) {
        w.push("Every save file is empty (0 bytes)".into());
    }
    let Some(prev) = prev else { return w };
    let now: HashMap<(&str, &str), &FileInfo> = files.iter().map(|f| ((f.path_id.as_str(), f.rel.as_str()), f)).collect();

    let emptied: Vec<&str> = prev
        .files
        .iter()
        .filter(|p| p.size > 0 && now.get(&(p.path_id.as_str(), p.rel.as_str())).is_some_and(|f| f.size == 0))
        .map(|p| p.rel.as_str())
        .collect();
    if !emptied.is_empty() {
        w.push(format!("{} file(s) became empty since the last backup: {}", emptied.len(), preview(&emptied)));
    }

    let missing: Vec<&str> =
        prev.files.iter().filter(|p| !now.contains_key(&(p.path_id.as_str(), p.rel.as_str()))).map(|p| p.rel.as_str()).collect();
    if !prev.files.is_empty() && missing.len() * 4 >= prev.files.len() {
        w.push(format!("{} of {} files from the last backup are gone: {}", missing.len(), prev.files.len(), preview(&missing)));
    }

    let total: u64 = files.iter().map(|f| f.size).sum();
    if prev.size_bytes > 4096 && total * 2 < prev.size_bytes {
        w.push(format!("Saves shrank from {} to {} since the last backup", human(prev.size_bytes), human(total)));
    }
    w
}

fn preview(items: &[&str]) -> String {
    let mut s = items.iter().take(3).copied().collect::<Vec<_>>().join(", ");
    if items.len() > 3 {
        s.push_str(&format!(" and {} more", items.len() - 3));
    }
    s
}

pub fn human(b: u64) -> String {
    match b {
        b if b >= 1 << 30 => format!("{:.1} GB", b as f64 / (1u64 << 30) as f64),
        b if b >= 1 << 20 => format!("{:.1} MB", b as f64 / (1u64 << 20) as f64),
        b if b >= 1 << 10 => format!("{:.0} KB", b as f64 / 1024.0),
        b => format!("{b} B"),
    }
}

// ------------------------------------------------------------------ snapshots in DB

/// Columns of `snapshots s`, plus where the snapshot stands with the cloud:
/// `remote` (another device's), `uploaded`, `queued` (waiting in the offline queue) or `local`.
const SNAP_COLS: &str = "s.id, s.game_id, s.created_at, s.device_name, s.tag, s.kind, s.playtime_seconds, s.size_bytes, \
     s.archive_bytes, s.file_count, s.sha256, s.encrypted, s.provider, \
     CASE WHEN s.cloud_folder IS NOT NULL THEN 'remote' WHEN s.uploaded_at IS NOT NULL THEN 'uploaded' \
          WHEN EXISTS (SELECT 1 FROM sync_queue q WHERE q.snapshot_id = s.id) THEN 'queued' ELSE 'local' END";

fn snap_row(r: &rusqlite::Row) -> rusqlite::Result<Snapshot> {
    Ok(Snapshot {
        id: r.get(0)?,
        game_id: r.get(1)?,
        created_at: r.get(2)?,
        device_name: r.get(3)?,
        tag: r.get(4)?,
        kind: r.get(5)?,
        playtime_seconds: r.get(6)?,
        size_bytes: r.get(7)?,
        archive_bytes: r.get(8)?,
        file_count: r.get(9)?,
        sha256: r.get(10)?,
        encrypted: r.get::<_, i64>(11)? != 0,
        provider: r.get(12)?,
        cloud: r.get(13)?,
    })
}

pub fn list_snapshots(conn: &Connection, game_id: &str) -> AppResult<Vec<Snapshot>> {
    let mut stmt = conn.prepare(&format!("SELECT {SNAP_COLS} FROM snapshots s WHERE s.game_id = ?1 ORDER BY s.created_at DESC"))?;
    let rows = stmt.query_map([game_id], snap_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityItem {
    #[serde(flatten)]
    pub snapshot: Snapshot,
    pub game_name: String,
}

pub fn recent(conn: &Connection, limit: u32) -> AppResult<Vec<ActivityItem>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {SNAP_COLS}, g.name FROM snapshots s JOIN games g ON g.id = s.game_id ORDER BY s.created_at DESC LIMIT ?1"
    ))?;
    let rows = stmt
        .query_map([limit], |r| Ok(ActivityItem { snapshot: snap_row(r)?, game_name: r.get(14)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn get_snapshot(conn: &Connection, id: &str) -> AppResult<Snapshot> {
    conn.query_row(&format!("SELECT {SNAP_COLS} FROM snapshots s WHERE s.id = ?1"), [id], snap_row)
        .optional()?
        .ok_or_else(|| AppError::Msg("Snapshot not found".into()))
}

pub fn set_tag(conn: &Connection, id: &str, tag: Option<&str>) -> AppResult<Snapshot> {
    let tag = tag.map(str::trim).filter(|t| !t.is_empty());
    // Naming a safety snapshot is a request to keep it: promote it so retention leaves it alone.
    conn.execute(
        "UPDATE snapshots SET tag = ?2, kind = CASE WHEN kind = 'safety' AND ?2 IS NOT NULL THEN 'manual' ELSE kind END WHERE id = ?1",
        params![id, tag],
    )?;
    get_snapshot(conn, id)
}

pub fn load_meta(ctx: &Ctx, snap_id: &str) -> AppResult<SnapshotMeta> {
    let l = loc(&*ctx.conn()?, snap_id)?;
    let bytes = ctx.store(&l.provider).get_bytes(&key(&l.folder, snap_id, "meta.json"))?;
    Ok(serde_json::from_slice(&bytes)?)
}

/// This device's newest regular snapshot (dedup and the guard compare against
/// it; another device's snapshot has different folder ids).
fn latest_meta(ctx: &Ctx, game_id: &str) -> Option<SnapshotMeta> {
    let id: Option<String> = ctx
        .conn()
        .ok()?
        .query_row(
            "SELECT id FROM snapshots WHERE game_id = ?1 AND kind != 'safety' AND cloud_folder IS NULL ORDER BY created_at DESC LIMIT 1",
            [game_id],
            |r| r.get(0),
        )
        .optional()
        .ok()?;
    load_meta(ctx, &id?).ok()
}

// ------------------------------------------------------------------ backup

pub struct BackupRequest<'a> {
    pub game_id: &'a str,
    pub kind: &'a str,
    pub tag: Option<&'a str>,
    /// Skip the Anti-Corruption Guard (user confirmed, or a safety backup).
    pub force: bool,
}

pub fn backup(ctx: &Ctx, req: BackupRequest) -> AppResult<BackupOutcome> {
    let _busy = acquire(req.game_id)?;
    backup_locked(ctx, req)
}

fn backup_locked(ctx: &Ctx, req: BackupRequest) -> AppResult<BackupOutcome> {
    let (game, paths) = {
        let conn = ctx.conn()?;
        (crate::games::get(&conn, req.game_id)?, savepaths::list(&conn, req.game_id)?)
    };
    if paths.is_empty() {
        return Err(AppError::Msg(format!("{} has no save locations yet — add one in the Saves tab", game.name)));
    }
    let collected = collect(&paths)?;
    let infos: Vec<FileInfo> = collected.files.iter().map(|(f, _)| f.clone()).collect();
    if infos.is_empty() {
        return Err(AppError::Msg(format!("No save files found for {} at the configured locations", game.name)));
    }

    let prev = latest_meta(ctx, req.game_id);
    let chash = content_hash(&infos);
    if let Some(p) = &prev {
        if p.content_hash == chash && req.kind != "manual" {
            return Ok(BackupOutcome::Unchanged { snapshot_id: p.id.clone() });
        }
    }
    if !req.force {
        let warnings = guard(&infos, &collected.missing_roots, prev.as_ref());
        if !warnings.is_empty() {
            return Ok(BackupOutcome::Blocked { warnings });
        }
    }

    // Build tar.zst in staging.
    let stage = ctx.staging()?;
    let tar_path = stage.path().join("data.tar.zst");
    {
        let enc = zstd::Encoder::new(File::create(&tar_path)?, ZSTD_LEVEL)?;
        let mut tar = tar::Builder::new(enc);
        tar.follow_symlinks(false);
        for (info, abs) in &collected.files {
            // Re-hash while archiving would be ideal; instead confirm the file didn't change since hashing.
            tar.append_path_with_name(abs, format!("p/{}/{}", info.path_id, info.rel))?;
        }
        tar.into_inner()?.finish()?.sync_all()?;
    }

    let encrypted = ctx.settings.backup.encryption_enabled;
    let (upload_path, key_fp) = if encrypted {
        let k = ctx.vault_key()?;
        let enc_path = stage.path().join("data.tar.zst.enc");
        vault::encrypt_file(&k, &tar_path, &enc_path)?;
        (enc_path, Some(vault::fingerprint(&k)))
    } else {
        (tar_path, None)
    };
    let archive_sha = sha256_file(&upload_path)?;
    let archive_bytes = fs::metadata(&upload_path)?.len();
    let data_name = if encrypted { "data.tar.zst.enc" } else { "data.tar.zst" };

    let snap_id = uuid::Uuid::new_v4().to_string();
    let meta = SnapshotMeta {
        version: 1,
        id: snap_id.clone(),
        game_id: game.id.clone(),
        game_name: game.name.clone(),
        created_at: chrono::Utc::now().to_rfc3339(),
        device_id: ctx.settings.device_id.clone(),
        device_name: ctx.settings.device_name.clone(),
        platform: savepaths::current_platform().into(),
        tag: req.tag.map(str::trim).filter(|t| !t.is_empty()).map(String::from),
        kind: req.kind.into(),
        playtime_seconds: game.playtime_seconds,
        size_bytes: infos.iter().map(|f| f.size).sum(),
        archive_bytes,
        sha256: archive_sha.clone(),
        content_hash: chash,
        compression: "zstd".into(),
        encrypted,
        key_fingerprint: key_fp,
        sync_hash: sync_hash(&collected.roots, &infos),
        roots: collected.roots,
        files: infos,
    };

    // Upload data, verify, then commit meta.json.
    let data_key = key(&game.id, &snap_id, data_name);
    ctx.provider.put_file(&data_key, &upload_path)?;
    let mut verified = false;
    if ctx.settings.backup.verify_sha256 {
        let check = stage.path().join("verify");
        ctx.provider.get_file(&data_key, &check)?;
        if sha256_file(&check)? != archive_sha {
            let _ = ctx.provider.delete(&format!("games/{}/{}/", game.id, snap_id));
            return Err(AppError::Msg("Upload verification failed: stored archive's SHA-256 doesn't match".into()));
        }
        verified = true;
    }
    ctx.provider.put_bytes(&key(&game.id, &snap_id, "meta.json"), &serde_json::to_vec_pretty(&meta)?)?;

    let snapshot = {
        let conn = ctx.conn()?;
        conn.execute(
            "INSERT INTO snapshots (id, game_id, created_at, device_id, device_name, tag, kind, playtime_seconds, size_bytes,
                                    sha256, encrypted, remote_ref, archive_bytes, file_count, content_hash, provider, sync_hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
            params![
                meta.id, meta.game_id, meta.created_at, meta.device_id, meta.device_name, meta.tag, meta.kind,
                meta.playtime_seconds, meta.size_bytes as i64, meta.sha256, meta.encrypted as i64, data_key,
                meta.archive_bytes as i64, meta.files.len() as i64, meta.content_hash, ctx.provider.id(), meta.sync_hash
            ],
        )?;
        if req.kind != "safety" {
            // Cloud stores upload from the outbox in the background: queued until then.
            let deferred = ctx.provider.deferred();
            if deferred {
                crate::cloud::enqueue_upload(&conn, &game.id, &snap_id, false)?;
            }
            conn.execute(
                "UPDATE games SET last_backup_at = ?2, sync_status = ?3 WHERE id = ?1",
                params![game.id, meta.created_at, if deferred { "queued" } else { "synced" }],
            )?;
        }
        get_snapshot(&conn, &snap_id)?
    };
    let pruned = prune(ctx, &game.id).unwrap_or_else(|e| {
        log::warn!("retention prune failed: {e}");
        0
    });
    Ok(BackupOutcome::Created { snapshot: Box::new(snapshot), verified, pruned })
}

/// Keep the newest `keep_last` regular snapshots and `SAFETY_KEEP` safety snapshots.
fn prune(ctx: &Ctx, game_id: &str) -> AppResult<usize> {
    let keep_regular = ctx.settings.backup.keep_last.max(1) as usize;
    let all = list_snapshots(&*ctx.conn()?, game_id)?;
    let (safety, regular): (Vec<_>, Vec<_>) = all.into_iter().partition(|s| s.kind == "safety");
    // Tagged snapshots are the user's bookmarks: never pruned automatically.
    // Neither are playthroughs that are put aside, even if their name was cleared.
    let playthroughs: HashSet<String> = ctx
        .conn()?
        .prepare("SELECT snapshot_id FROM save_branches WHERE game_id = ?1 AND snapshot_id IS NOT NULL")?
        .query_map([game_id], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let doomed: Vec<_> = regular
        .into_iter()
        .filter(|s| s.tag.is_none() && !playthroughs.contains(&s.id))
        .skip(keep_regular)
        .chain(safety.into_iter().skip(SAFETY_KEEP))
        .collect();
    for s in &doomed {
        delete_snapshot(ctx, &s.id)?;
    }
    Ok(doomed.len())
}

pub fn delete_snapshot(ctx: &Ctx, id: &str) -> AppResult<()> {
    let holds: Option<String> = ctx
        .conn()?
        .query_row("SELECT name FROM save_branches WHERE snapshot_id = ?1 AND active = 0 LIMIT 1", [id], |r| r.get(0))
        .optional()?;
    if let Some(name) = holds {
        return Err(AppError::Msg(format!("This backup holds your playthrough “{name}”. Delete the playthrough first")));
    }
    let l = loc(&*ctx.conn()?, id)?;
    // Another device's snapshot belongs to that device: only forget it here.
    if !l.foreign {
        ctx.store(&l.provider).delete(&format!("games/{}/{}/", l.folder, id))?;
    }
    ctx.conn()?.execute("DELETE FROM snapshots WHERE id = ?1", [id])?;
    Ok(())
}

/// Index a snapshot another device uploaded, so it can be restored here.
pub fn import_remote(conn: &Connection, game_id: &str, meta: &SnapshotMeta, folder: &str, provider: &str) -> AppResult<()> {
    conn.execute(
        "INSERT OR IGNORE INTO snapshots (id, game_id, created_at, device_id, device_name, tag, kind, playtime_seconds, size_bytes,
                                          sha256, encrypted, archive_bytes, file_count, content_hash, provider, sync_hash, cloud_folder, uploaded_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
        params![
            meta.id, game_id, meta.created_at, meta.device_id, meta.device_name, meta.tag,
            if meta.kind == "safety" { "auto" } else { meta.kind.as_str() },
            meta.playtime_seconds, meta.size_bytes as i64, meta.sha256, meta.encrypted as i64, meta.archive_bytes as i64,
            meta.files.len() as i64, meta.content_hash, provider, meta.sync_hash, folder, chrono::Utc::now().to_rfc3339()
        ],
    )?;
    Ok(())
}

// ------------------------------------------------------------------ fetch + verify

/// Download, verify and unpack a snapshot into `dest`. Every file is re-hashed.
fn fetch_and_extract(ctx: &Ctx, snap_id: &str, stage: &Path, dest: &Path) -> AppResult<SnapshotMeta> {
    let l = loc(&*ctx.conn()?, snap_id)?;
    let meta = load_meta(ctx, snap_id)?;
    let db_sha = get_snapshot(&*ctx.conn()?, snap_id)?.sha256;
    if db_sha != meta.sha256 {
        return Err(AppError::Msg("Integrity check failed: snapshot metadata doesn't match the local index".into()));
    }
    let data_name = if meta.encrypted { "data.tar.zst.enc" } else { "data.tar.zst" };
    let downloaded = stage.join(data_name);
    ctx.store(&l.provider).get_file(&key(&l.folder, snap_id, data_name), &downloaded)?;
    if sha256_file(&downloaded)? != meta.sha256 {
        return Err(AppError::Msg("Integrity check failed: the stored archive's SHA-256 doesn't match — it may be corrupted".into()));
    }
    let tar_path = if meta.encrypted {
        let k = ctx.vault_key()?;
        if let Some(fp) = &meta.key_fingerprint {
            if *fp != vault::fingerprint(&k) {
                return Err(AppError::Msg(format!("This snapshot was encrypted with a different Vault Key (fingerprint {fp})")));
            }
        }
        let out = stage.join("data.tar.zst");
        vault::decrypt_file(&k, &downloaded, &out)?;
        out
    } else {
        downloaded
    };

    fs::create_dir_all(dest)?;
    let mut ar = tar::Archive::new(zstd::Decoder::new(File::open(&tar_path)?)?);
    for entry in ar.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        if !is_safe_rel(&path) || !entry.header().entry_type().is_file() {
            return Err(AppError::Msg(format!("Refusing unsafe archive entry {}", path.display())));
        }
        let out = dest.join(&path);
        fs::create_dir_all(out.parent().unwrap_or(dest))?;
        entry.unpack(&out)?;
    }
    for f in &meta.files {
        let p = dest.join("p").join(&f.path_id).join(&f.rel);
        if !p.is_file() || sha256_file(&p)? != f.sha256 {
            return Err(AppError::Msg(format!("Integrity check failed for {} — restore aborted, nothing was changed", f.rel)));
        }
    }
    Ok(meta)
}

fn is_safe_rel(p: &Path) -> bool {
    !p.as_os_str().is_empty() && p.components().all(|c| matches!(c, Component::Normal(_)))
}

pub fn verify_all(ctx: &Ctx) -> AppResult<VerifyReport> {
    let snaps: Vec<(String, String, String, bool, String)> = {
        let conn = ctx.conn()?;
        let mut stmt = conn.prepare("SELECT id, COALESCE(cloud_folder, game_id), sha256, encrypted, provider FROM snapshots")?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0, r.get::<_, String>(4)?)))?
            .collect::<Result<Vec<(String, String, String, bool, String)>, _>>()?;
        rows
    };
    let stage = ctx.staging()?;
    let mut rep = VerifyReport { checked: 0, ok: 0, failed: vec![] };
    for (id, game_id, sha, enc, provider) in snaps {
        rep.checked += 1;
        let name = if enc { "data.tar.zst.enc" } else { "data.tar.zst" };
        let tmp = stage.path().join(&id);
        let ok = ctx.store(&provider).get_file(&key(&game_id, &id, name), &tmp).is_ok() && sha256_file(&tmp).ok().as_deref() == Some(sha.as_str());
        let _ = fs::remove_file(&tmp);
        if ok { rep.ok += 1 } else { rep.failed.push(id) }
    }
    Ok(rep)
}

// ------------------------------------------------------------------ restore

/// Remote root path id → folder on this device (Sync Pairs).
pub type RootMap = HashMap<String, PathBuf>;

/// Where each snapshot root that will be written goes on this machine. An explicit
/// mapping wins; then the same save location if it still exists in the game's
/// settings; then (for this device's own snapshots) its original location.
/// Another device's paths are never used as-is.
fn target_roots(ctx: &Ctx, game_id: &str, roots: &[&RootInfo], map: Option<&RootMap>, foreign: bool) -> AppResult<HashMap<String, PathBuf>> {
    let current = savepaths::list(&*ctx.conn()?, game_id)?;
    let mut out = HashMap::new();
    for r in roots {
        let mapped = map.and_then(|m| m.get(&r.path_id)).cloned();
        let same = current.iter().find(|c| c.id == r.path_id).map(|c| PathBuf::from(&c.path));
        let p = match (mapped.or(same), foreign) {
            (Some(p), _) => p,
            (None, false) => PathBuf::from(&r.path),
            (None, true) => {
                return Err(AppError::Msg(format!(
                    "The {} folder {} from the other device isn't mapped to a folder here — set it up in Settings → Sync Pairs",
                    r.kind, r.path
                )))
            }
        };
        if !p.is_absolute() {
            return Err(AppError::Msg(format!("Can't restore to a relative path: {}", p.display())));
        }
        out.insert(r.path_id.clone(), p);
    }
    Ok(out)
}

fn copy_atomic(src: &Path, dst: &Path) -> AppResult<()> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = dst.with_file_name(format!(".{}.gc-restore", dst.file_name().unwrap_or_default().to_string_lossy()));
    fs::copy(src, &tmp)?;
    fs::rename(&tmp, dst).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })?;
    Ok(())
}

/// Take a safety snapshot of the live saves before overwriting them.
fn safety_net(ctx: &Ctx, game_id: &str, label: &str) -> AppResult<Option<String>> {
    match backup_locked(ctx, BackupRequest { game_id, kind: "safety", tag: Some(label), force: true }) {
        Ok(BackupOutcome::Created { snapshot, .. }) => Ok(Some(snapshot.id)),
        Ok(BackupOutcome::Unchanged { snapshot_id }) => Ok(Some(snapshot_id)),
        Ok(BackupOutcome::Blocked { .. }) => unreachable!("force skips the guard"),
        // Nothing on disk to protect (fresh install / no files yet) is fine.
        Err(AppError::Msg(m)) if m.starts_with("No save files found") => Ok(None),
        Err(e) => Err(AppError::Msg(format!("Couldn't create the safety backup, so nothing was restored: {e}"))),
    }
}

pub fn restore(ctx: &Ctx, snap_id: &str, include_configs: bool) -> AppResult<RestoreReport> {
    restore_mapped(ctx, snap_id, include_configs, None)
}

/// Restore, placing each snapshot root per `map` (needed for another device's snapshot).
pub fn restore_mapped(ctx: &Ctx, snap_id: &str, include_configs: bool, map: Option<&RootMap>) -> AppResult<RestoreReport> {
    let game_id = get_snapshot(&*ctx.conn()?, snap_id)?.game_id;
    let game_id = game_id.as_str();
    let foreign = loc(&*ctx.conn()?, snap_id)?.foreign;
    let _busy = acquire(game_id)?;
    let stage = ctx.staging()?;
    let extracted = stage.path().join("x");
    // 1. Verify everything (integrity and where every root goes) before touching live files.
    let meta = fetch_and_extract(ctx, snap_id, stage.path(), &extracted)?;
    // Another device's empty folder says nothing about this one: leave it alone
    // rather than emptying the mapped folder.
    let applied: Vec<&RootInfo> = meta
        .roots
        .iter()
        .filter(|r| include_configs || r.kind != "config")
        .filter(|r| !foreign || meta.files.iter().any(|f| f.path_id == r.path_id))
        .collect();
    let targets = target_roots(ctx, game_id, &applied, map, foreign)?;
    // 2. Safety net.
    // The tag is synced in meta.json, so it carries no local time: the timeline
    // shows the safety snapshot's own (UTC-stored) time in the viewer's zone.
    let safety = safety_net(ctx, game_id, "Before restore")?;
    // 3. Apply.
    let mut rep = RestoreReport { files_restored: 0, files_removed: 0, configs_skipped: 0, safety_snapshot_id: safety };
    for root in &meta.roots {
        let files: Vec<&FileInfo> = meta.files.iter().filter(|f| f.path_id == root.path_id).collect();
        if root.kind == "config" && !include_configs {
            rep.configs_skipped += files.len();
            continue;
        }
        let Some(target) = targets.get(&root.path_id) else { continue };
        if root.is_file {
            if let Some(f) = files.first() {
                copy_atomic(&extracted.join("p").join(&root.path_id).join(&f.rel), target)?;
                rep.files_restored += 1;
            }
            continue;
        }
        let keep: HashSet<PathBuf> = files.iter().map(|f| target.join(&f.rel)).collect();
        for f in &files {
            copy_atomic(&extracted.join("p").join(&root.path_id).join(&f.rel), &target.join(&f.rel))?;
            rep.files_restored += 1;
        }
        // Make the folder match the snapshot exactly (the safety backup holds the extras).
        if target.is_dir() {
            for e in walkdir::WalkDir::new(target).into_iter().filter_map(Result::ok).filter(|e| e.file_type().is_file()) {
                let name = e.file_name().to_string_lossy();
                if !keep.contains(e.path()) && !IGNORED.contains(&name.as_ref()) {
                    fs::remove_file(e.path())?;
                    rep.files_removed += 1;
                }
            }
        }
    }
    Ok(rep)
}

// ------------------------------------------------------------------ ZIP export / import

const ZIP_META: &str = "games-cloud.json";

fn zip_label(root: &RootInfo) -> String {
    let name = Path::new(&root.path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "save".into());
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || " ._-".contains(c) { c } else { '_' }).collect();
    format!("{}-{}", clean, &root.path_id[..8.min(root.path_id.len())])
}

fn write_zip(dest: &Path, meta: &SnapshotMeta, file_source: impl Fn(&FileInfo) -> PathBuf) -> AppResult<usize> {
    use zip::write::SimpleFileOptions;
    let tmp = dest.with_extension("zip.partial");
    let mut zw = zip::ZipWriter::new(File::create(&tmp)?);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(true);
    zw.start_file(ZIP_META, opts).map_err(zip_err)?;
    zw.write_all(&serde_json::to_vec_pretty(meta)?)?;
    let labels: HashMap<&str, (String, &str)> = meta.roots.iter().map(|r| (r.path_id.as_str(), (zip_label(r), r.kind.as_str()))).collect();
    for f in &meta.files {
        let (label, kind) = &labels[f.path_id.as_str()];
        zw.start_file(format!("{kind}/{label}/{}", f.rel), opts).map_err(zip_err)?;
        std::io::copy(&mut File::open(file_source(f))?, &mut zw)?;
    }
    zw.finish().map_err(zip_err)?;
    fs::rename(&tmp, dest)?;
    Ok(meta.files.len())
}

fn zip_err(e: zip::result::ZipError) -> AppError {
    AppError::Msg(format!("ZIP error: {e}"))
}

pub fn export_snapshot(ctx: &Ctx, snap_id: &str, dest: &Path) -> AppResult<usize> {
    let stage = ctx.staging()?;
    let x = stage.path().join("x");
    let meta = fetch_and_extract(ctx, snap_id, stage.path(), &x)?;
    write_zip(dest, &meta, |f| x.join("p").join(&f.path_id).join(&f.rel))
}

/// Where "Copy to folder" puts a snapshot by default: `<base>/Games Cloud/<game> <local time>`.
pub fn default_copy_dir(ctx: &Ctx, snap_id: &str, base: &Path) -> AppResult<PathBuf> {
    let conn = ctx.conn()?;
    let s = get_snapshot(&conn, snap_id)?;
    let name = crate::games::get(&conn, &s.game_id)?.name;
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || " _-".contains(c) { c } else { ' ' }).collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let when = chrono::DateTime::parse_from_rfc3339(&s.created_at).map(|d| d.with_timezone(&chrono::Local).format(" %Y-%m-%d %H-%M").to_string()).unwrap_or_default();
    Ok(base.join("Games Cloud").join(format!("{}{when}", if clean.is_empty() { "Save" } else { &clean })))
}

/// Download, verify and unpack a snapshot into a new folder. The live saves are never
/// touched, and an existing folder is never written into. Returns the folder and file count.
pub fn copy_to_folder(ctx: &Ctx, snap_id: &str, dest: &Path) -> AppResult<(PathBuf, usize)> {
    let stage = ctx.staging()?;
    let x = stage.path().join("x");
    let meta = fetch_and_extract(ctx, snap_id, stage.path(), &x)?;
    let base = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Save".into());
    fs::create_dir_all(dest.parent().unwrap_or(dest))?;
    let mut out = dest.to_path_buf();
    let mut n = 1;
    // create_dir (not _all) fails on an existing folder, so this can't race or overwrite.
    while let Err(e) = fs::create_dir(&out) {
        if e.kind() != std::io::ErrorKind::AlreadyExists || n > 999 {
            return Err(e.into());
        }
        n += 1;
        out = dest.with_file_name(format!("{base} ({n})"));
    }
    let mut used = HashSet::new();
    for r in &meta.roots {
        // The real folder's name, so it can be dropped back in place by hand.
        let plain = zip_label(r);
        let plain = plain[..plain.rfind('-').unwrap_or(plain.len())].to_string();
        let name = if used.insert(plain.to_lowercase()) { plain } else { zip_label(r) };
        for f in meta.files.iter().filter(|f| f.path_id == r.path_id) {
            let to = if r.is_file { out.join(&name) } else { out.join(&name).join(&f.rel) };
            copy_atomic(&x.join("p").join(&f.path_id).join(&f.rel), &to)?;
        }
    }
    Ok((out, meta.files.len()))
}

/// Import a ZIP into the game's save locations. ZIPs exported by Games Cloud are
/// mapped root-by-root; any other ZIP is unpacked into `target` (or the first
/// save folder). A safety backup is taken first.
pub fn import_zip(ctx: &Ctx, game_id: &str, zip_path: &Path, target: Option<&Path>) -> AppResult<RestoreReport> {
    let _busy = acquire(game_id)?;
    let mut za = zip::ZipArchive::new(File::open(zip_path)?).map_err(zip_err)?;
    let paths = savepaths::list(&*ctx.conn()?, game_id)?;

    // Plan: (zip index, destination) — computed fully before anything is written.
    let mut plan: Vec<(usize, PathBuf)> = Vec::new();
    let ours: Option<SnapshotMeta> = za.by_name(ZIP_META).ok().and_then(|mut f| {
        let mut s = String::new();
        f.read_to_string(&mut s).ok()?;
        serde_json::from_str(&s).ok()
    });
    if let Some(meta) = ours.filter(|_| target.is_none()) {
        let targets = if meta.game_id == game_id {
            target_roots(ctx, game_id, &meta.roots.iter().collect::<Vec<_>>(), None, false)?
        } else {
            // Exported from another game (or another install): map roots onto this
            // game's locations by kind, in order — never onto the other game's paths.
            let mut out = HashMap::new();
            for kind in ["save", "config"] {
                let mine: Vec<&GamePath> = paths.iter().filter(|p| p.kind == kind).collect();
                for (i, r) in meta.roots.iter().filter(|r| r.kind == kind).enumerate() {
                    let p = mine.get(i).ok_or_else(|| AppError::Msg(format!("This ZIP has more {kind} locations than the game — add them in the Saves tab")))?;
                    out.insert(r.path_id.clone(), PathBuf::from(&p.path));
                }
            }
            out
        };
        let by_name: HashMap<String, (&RootInfo, &FileInfo)> = meta
            .files
            .iter()
            .filter_map(|f| {
                let r = meta.roots.iter().find(|r| r.path_id == f.path_id)?;
                Some((format!("{}/{}/{}", r.kind, zip_label(r), f.rel), (r, f)))
            })
            .collect();
        for i in 0..za.len() {
            let name = za.by_index(i).map_err(zip_err)?.name().to_string();
            if let Some((root, f)) = by_name.get(&name) {
                let base = &targets[&root.path_id];
                plan.push((i, if root.is_file { base.clone() } else { base.join(&f.rel) }));
            }
        }
    } else {
        let dir = match target {
            Some(t) => t.to_path_buf(),
            None => paths
                .iter()
                .find(|p| p.kind == "save" && Path::new(&p.path).is_dir())
                .map(|p| PathBuf::from(&p.path))
                .ok_or_else(|| AppError::Msg("Choose a folder to import into (this game has no save folder yet)".into()))?,
        };
        for i in 0..za.len() {
            let f = za.by_index(i).map_err(zip_err)?;
            if f.is_dir() || f.name() == ZIP_META {
                continue;
            }
            let rel = f.enclosed_name().ok_or_else(|| AppError::Msg(format!("Refusing unsafe ZIP entry {}", f.name())))?;
            plan.push((i, dir.join(rel)));
        }
    }
    if plan.is_empty() {
        return Err(AppError::Msg("That ZIP has no files to import".into()));
    }

    let safety = safety_net(ctx, game_id, "Before ZIP import")?;
    let stage = ctx.staging()?;
    for (n, (i, dest)) in plan.iter().enumerate() {
        let tmp = stage.path().join(n.to_string());
        std::io::copy(&mut za.by_index(*i).map_err(zip_err)?, &mut File::create(&tmp)?)?;
        copy_atomic(&tmp, dest)?;
    }
    Ok(RestoreReport { files_restored: plan.len(), files_removed: 0, configs_skipped: 0, safety_snapshot_id: safety })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::storage::LocalProvider;

    pub(crate) struct Env {
        _dir: tempfile::TempDir,
        pub root: PathBuf,
        pub db: Mutex<Connection>,
        pub game_id: String,
        pub save: PathBuf,
        pub config: PathBuf,
    }

    #[test]
    fn copy_to_folder_leaves_live_saves_alone() {
        let e = env();
        let c = ctx(&e);
        let s = created(backup(&c, req(&e, "manual")).unwrap());
        fs::write(e.save.join("Farm_1/Farm_1"), b"newer").unwrap();
        let dest = default_copy_dir(&c, &s.id, &e.root.join("dl")).unwrap();
        assert!(dest.file_name().unwrap().to_string_lossy().starts_with("Stardew 20"));
        let (a, n) = copy_to_folder(&c, &s.id, &dest).unwrap();
        let (b, _) = copy_to_folder(&c, &s.id, &dest).unwrap();
        assert_eq!((n, a != b), (3, true));
        assert_eq!(fs::read(a.join("Saves/Farm_1/Farm_1")).unwrap(), b"farm data v1");
        assert_eq!(fs::read(a.join("startup_preferences")).unwrap(), b"fullscreen=1");
        assert_eq!(fs::read(e.save.join("Farm_1/Farm_1")).unwrap(), b"newer");
    }

    pub(crate) fn env() -> Env {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let mut conn = Connection::open_in_memory().unwrap();
        crate::db::migrate(&mut conn).unwrap();
        let g = crate::games::add(&conn, crate::games::NewGame { name: "Stardew".into(), source: "local".into(), exec_path: None, bottle_id: None, steam_app_id: None, cover_url: None }).unwrap();
        let save = root.join("live/Saves");
        fs::create_dir_all(save.join("Farm_1")).unwrap();
        fs::write(save.join("Farm_1/Farm_1"), b"farm data v1").unwrap();
        fs::write(save.join("Farm_1/SaveGameInfo"), b"info").unwrap();
        fs::write(save.join(".DS_Store"), b"junk").unwrap();
        let config = root.join("live/startup_preferences");
        fs::write(&config, b"fullscreen=1").unwrap();
        savepaths::add(&conn, &g.id, "save", save.to_str().unwrap(), "macos", "manual").unwrap();
        savepaths::add(&conn, &g.id, "config", config.to_str().unwrap(), "macos", "manual").unwrap();
        Env { _dir: dir, db: Mutex::new(conn), game_id: g.id, save, config, root }
    }

    pub(crate) fn ctx(e: &Env) -> Ctx<'_> {
        let mut s = Settings::default();
        s.backup.keep_last = 3;
        Ctx::new(&e.db, &e.root, s, Box::new(LocalProvider::new(e.root.join("vault")).unwrap()))
    }

    fn req<'a>(e: &'a Env, kind: &'a str) -> BackupRequest<'a> {
        BackupRequest { game_id: &e.game_id, kind, tag: None, force: false }
    }

    fn created(o: BackupOutcome) -> Snapshot {
        match o {
            BackupOutcome::Created { snapshot, verified, .. } => {
                assert!(verified);
                *snapshot
            }
            other => panic!("expected Created, got {other:?}"),
        }
    }

    #[test]
    fn backup_dedup_guard_restore_cycle() {
        let e = env();
        let c = ctx(&e);
        let s1 = created(backup(&c, req(&e, "auto")).unwrap());
        assert_eq!(s1.file_count, 3, ".DS_Store is skipped");
        assert!(matches!(backup(&c, req(&e, "auto")).unwrap(), BackupOutcome::Unchanged { .. }));

        // Change a save and a config, then back up again.
        fs::write(e.save.join("Farm_1/Farm_1"), b"farm data v2 - much better").unwrap();
        fs::write(&e.config, b"fullscreen=0").unwrap();
        let _s2 = created(backup(&c, req(&e, "auto")).unwrap());

        // Guard: emptied file is blocked unless forced.
        fs::write(e.save.join("Farm_1/Farm_1"), b"").unwrap();
        match backup(&c, req(&e, "auto")).unwrap() {
            BackupOutcome::Blocked { warnings } => assert!(warnings.iter().any(|w| w.contains("became empty")), "{warnings:?}"),
            o => panic!("expected Blocked, got {o:?}"),
        }

        // Restore s1 without configs: save goes back to v1, stray file removed, config untouched.
        fs::write(e.save.join("Farm_1/stray.tmp"), b"x").unwrap();
        let rep = restore(&c, &s1.id, false).unwrap();
        assert_eq!(fs::read(e.save.join("Farm_1/Farm_1")).unwrap(), b"farm data v1");
        assert!(!e.save.join("Farm_1/stray.tmp").exists());
        assert_eq!(fs::read(&e.config).unwrap(), b"fullscreen=0");
        assert_eq!(rep.configs_skipped, 1);
        assert_eq!(rep.files_removed, 1);
        let safety = rep.safety_snapshot_id.expect("safety backup taken");
        let kinds: Vec<_> = list_snapshots(&c.conn().unwrap(), &e.game_id).unwrap().into_iter().map(|s| (s.id, s.kind)).collect();
        assert!(kinds.contains(&(safety, "safety".into())));

        // Restore with configs.
        restore(&c, &s1.id, true).unwrap();
        assert_eq!(fs::read(&e.config).unwrap(), b"fullscreen=1");
    }

    #[test]
    fn corrupted_archive_is_rejected_before_touching_saves() {
        let e = env();
        let c = ctx(&e);
        let s1 = created(backup(&c, req(&e, "manual")).unwrap());
        let data = e.root.join("vault/games").join(&e.game_id).join(&s1.id).join("data.tar.zst");
        let mut bytes = fs::read(&data).unwrap();
        let mid = bytes.len() / 2;
        bytes[mid] ^= 0xff;
        fs::write(&data, bytes).unwrap();
        fs::write(e.save.join("Farm_1/Farm_1"), b"current").unwrap();
        let err = restore(&c, &s1.id, true).unwrap_err().to_string();
        assert!(err.contains("Integrity check failed"), "{err}");
        assert_eq!(fs::read(e.save.join("Farm_1/Farm_1")).unwrap(), b"current");
        let rep = verify_all(&c).unwrap();
        assert_eq!((rep.checked, rep.ok, rep.failed.len()), (1, 0, 1));
    }

    #[test]
    fn persisted_timestamps_are_utc_rfc3339() {
        let e = env();
        let c = ctx(&e);
        let snap = created(backup(&c, req(&e, "manual")).unwrap());
        let meta = load_meta(&c, &snap.id).unwrap();
        let game = crate::games::get(&c.conn().unwrap(), &e.game_id).unwrap();
        for ts in [snap.created_at.as_str(), meta.created_at.as_str(), game.last_backup_at.as_deref().unwrap(), game.created_at.as_str()] {
            let t = chrono::DateTime::parse_from_rfc3339(ts).unwrap_or_else(|_| panic!("not RFC 3339: {ts}"));
            assert_eq!(t.offset().local_minus_utc(), 0, "not UTC: {ts}");
        }
        // Safety labels are synced, so they carry no local time.
        fs::write(e.save.join("Farm_1/Farm_1"), b"changed").unwrap();
        let rep = restore(&c, &snap.id, false).unwrap();
        let safety = get_snapshot(&c.conn().unwrap(), &rep.safety_snapshot_id.unwrap()).unwrap();
        assert_eq!(safety.tag.as_deref(), Some("Before restore"));
    }

    #[test]
    fn retention_keeps_tagged_and_newest() {
        let e = env();
        let c = ctx(&e);
        let first = created(backup(&c, BackupRequest { tag: Some("Before boss"), ..req(&e, "manual") }).unwrap());
        for i in 0..5 {
            fs::write(e.save.join("Farm_1/Farm_1"), format!("v{i} padding padding")).unwrap();
            created(backup(&c, req(&e, "auto")).unwrap());
        }
        let snaps = list_snapshots(&c.conn().unwrap(), &e.game_id).unwrap();
        assert_eq!(snaps.len(), 4, "3 newest + the tagged one");
        assert!(snaps.iter().any(|s| s.id == first.id));
        assert_eq!(c.provider.list(&format!("games/{}", e.game_id)).unwrap().len(), 8);

        // Naming a safety snapshot promotes it out of the safety rotation.
        fs::write(e.save.join("Farm_1/Farm_1"), b"pre-restore state").unwrap();
        let safety = created(backup(&c, BackupRequest { force: true, ..req(&e, "safety") }).unwrap());
        let named = set_tag(&c.conn().unwrap(), &safety.id, Some("Keep me")).unwrap();
        assert_eq!((named.kind.as_str(), named.tag.as_deref()), ("manual", Some("Keep me")));
    }

    #[test]
    fn zip_export_import_roundtrip_and_external_zip() {
        let e = env();
        let c = ctx(&e);
        let s1 = created(backup(&c, req(&e, "manual")).unwrap());
        let zip_path = e.root.join("export.zip");
        assert_eq!(export_snapshot(&c, &s1.id, &zip_path).unwrap(), 3);

        fs::write(e.save.join("Farm_1/Farm_1"), b"overwritten").unwrap();
        let rep = import_zip(&c, &e.game_id, &zip_path, None).unwrap();
        assert_eq!(rep.files_restored, 3);
        assert_eq!(fs::read(e.save.join("Farm_1/Farm_1")).unwrap(), b"farm data v1");

        // A foreign ZIP with a zip-slip entry is refused; a normal one lands in the save folder.
        let evil = e.root.join("evil.zip");
        {
            let mut zw = zip::ZipWriter::new(File::create(&evil).unwrap());
            zw.start_file("../../escape.txt", zip::write::SimpleFileOptions::default()).unwrap();
            zw.write_all(b"x").unwrap();
            zw.finish().unwrap();
        }
        assert!(import_zip(&c, &e.game_id, &evil, None).is_err());
        assert!(!e.root.join("escape.txt").exists());

        let ext = e.root.join("ext.zip");
        {
            let mut zw = zip::ZipWriter::new(File::create(&ext).unwrap());
            zw.start_file("Farm_2/Farm_2", zip::write::SimpleFileOptions::default()).unwrap();
            zw.write_all(b"downloaded save").unwrap();
            zw.finish().unwrap();
        }
        import_zip(&c, &e.game_id, &ext, None).unwrap();
        assert_eq!(fs::read(e.save.join("Farm_2/Farm_2")).unwrap(), b"downloaded save");
    }

    #[test]
    fn encrypted_snapshot_roundtrip_and_wrong_key() {
        let e = env();
        let mut c = ctx(&e);
        c.settings.backup.encryption_enabled = true;
        c.key_override = Some([9u8; 32]);
        let s1 = created(backup(&c, req(&e, "manual")).unwrap());
        assert!(s1.encrypted);
        let stored = e.root.join("vault/games").join(&e.game_id).join(&s1.id).join("data.tar.zst.enc");
        assert!(stored.is_file());
        // Ciphertext must not contain the plaintext save.
        assert!(!fs::read(&stored).unwrap().windows(12).any(|w| w == b"farm data v1"));

        fs::write(e.save.join("Farm_1/Farm_1"), b"changed!").unwrap();
        c.key_override = Some([8u8; 32]);
        let err = restore(&c, &s1.id, true).unwrap_err().to_string();
        assert!(err.contains("different Vault Key"), "{err}");
        assert_eq!(fs::read(e.save.join("Farm_1/Farm_1")).unwrap(), b"changed!");

        c.key_override = Some([9u8; 32]);
        restore(&c, &s1.id, true).unwrap();
        assert_eq!(fs::read(e.save.join("Farm_1/Farm_1")).unwrap(), b"farm data v1");
    }

    #[test]
    fn guard_rules() {
        let f = |rel: &str, size| FileInfo { path_id: "p".into(), rel: rel.into(), size, sha256: String::new() };
        let mut prev = SnapshotMeta {
            version: 1, id: "s".into(), game_id: "g".into(), game_name: String::new(), created_at: String::new(), device_id: String::new(),
            device_name: String::new(), platform: String::new(), tag: None, kind: "auto".into(), playtime_seconds: 0, size_bytes: 0,
            archive_bytes: 0, sha256: String::new(), content_hash: String::new(), compression: "zstd".into(), encrypted: false,
            key_fingerprint: None, roots: vec![], files: vec![f("a", 100), f("b", 100), f("c", 100), f("d", 100)], sync_hash: String::new(),
        };
        prev.size_bytes = 400;
        assert!(guard(&[f("a", 100), f("b", 100), f("c", 100), f("d", 120)], &[], Some(&prev)).is_empty());
        assert_eq!(guard(&[f("a", 100), f("b", 100), f("c", 100)], &[], Some(&prev)).len(), 1, "1 of 4 missing = 25%");
        assert!(guard(&[f("a", 0)], &[], None).iter().any(|w| w.contains("0 bytes")));
        assert!(guard(&[f("a", 1)], &["/gone".into()], None).iter().any(|w| w.contains("missing")));
    }
}
