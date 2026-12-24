//! Device Sync Pairs: link this device with another one (e.g. a Mac running
//! games in a Wine bottle and a Windows PC), share chosen games, and map each of
//! the other device's save folders to a folder here. Config folders are left
//! alone unless a mapping opts in — graphics settings rarely transfer between
//! machines. A Dry-Run shows exactly which files a sync would create, overwrite
//! or remove before anything is written.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::backup::{self, Ctx, RootInfo, RootMap, SnapshotMeta};
use crate::error::{AppError, AppResult};
use crate::savepaths::{self, GamePath};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Mapping {
    /// The other device's save/config root id → folder on this device.
    pub roots: BTreeMap<String, String>,
    pub include_configs: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub is_self: bool,
    pub last_seen: Option<String>,
    pub paired: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedGame {
    pub game_id: String,
    pub game_name: String,
    pub cloud_key: String,
    pub mapping: Mapping,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pair {
    pub id: String,
    pub device: Device,
    pub created_at: String,
    pub games: Vec<SharedGame>,
}

pub fn devices(conn: &Connection) -> AppResult<Vec<Device>> {
    let mut stmt = conn.prepare(
        "SELECT d.id, d.name, d.platform, d.is_self, d.last_seen,
                EXISTS (SELECT 1 FROM sync_pairs p WHERE p.device_a = d.id OR p.device_b = d.id)
         FROM devices d ORDER BY d.is_self DESC, d.name",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(Device {
                id: r.get(0)?,
                name: r.get(1)?,
                platform: r.get(2)?,
                is_self: r.get::<_, i64>(3)? != 0,
                last_seen: r.get(4)?,
                paired: r.get::<_, i64>(5)? != 0,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn ensure_device(conn: &Connection, id: &str, name: &str, platform: &str, is_self: bool) -> AppResult<()> {
    conn.execute(
        "INSERT INTO devices (id, name, platform, is_self) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(id) DO UPDATE SET is_self = MAX(is_self, ?4)",
        params![id, name, platform, is_self as i64],
    )?;
    Ok(())
}

pub fn create_pair(conn: &Connection, self_id: &str, other_id: &str) -> AppResult<String> {
    if self_id == other_id {
        return Err(AppError::Msg("Pick another device to pair with".into()));
    }
    ensure_device(conn, self_id, "This device", savepaths::current_platform(), true)?;
    let other: Option<String> = conn.query_row("SELECT id FROM devices WHERE id = ?1", [other_id], |r| r.get(0)).optional()?;
    if other.is_none() {
        return Err(AppError::Msg("That device hasn't synced with this cloud storage yet".into()));
    }
    if let Some(id) = pair_with(conn, other_id)? {
        return Ok(id);
    }
    let id = uuid::Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO sync_pairs (id, device_a, device_b, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![id, self_id, other_id, chrono::Utc::now().to_rfc3339()],
    )?;
    Ok(id)
}

fn pair_with(conn: &Connection, other_id: &str) -> AppResult<Option<String>> {
    Ok(conn
        .query_row("SELECT id FROM sync_pairs WHERE device_a = ?1 OR device_b = ?1", [other_id], |r| r.get(0))
        .optional()?)
}

pub fn delete_pair(conn: &Connection, pair_id: &str) -> AppResult<()> {
    conn.execute("DELETE FROM sync_pairs WHERE id = ?1", [pair_id])?;
    Ok(())
}

/// Names of the other devices this game is shared with through Sync Pairs.
pub fn paired_devices_for_game(conn: &Connection, game_id: &str) -> AppResult<Vec<String>> {
    let mut st = conn.prepare(
        "SELECT DISTINCT d.name FROM sync_pair_games s
         JOIN sync_pairs p ON p.id = s.pair_id
         JOIN devices d ON (d.id = p.device_a OR d.id = p.device_b) AND d.is_self = 0
         WHERE s.game_id = ?1 ORDER BY d.name",
    )?;
    let names = st.query_map([game_id], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    Ok(names)
}

pub fn list_pairs(conn: &Connection, self_id: &str) -> AppResult<Vec<Pair>> {
    let all = devices(conn)?;
    let mut stmt = conn.prepare("SELECT id, device_a, device_b, created_at FROM sync_pairs ORDER BY created_at")?;
    let rows: Vec<(String, String, String, String)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_, _>>()?;
    let mut out = vec![];
    for (id, a, b, created_at) in rows {
        let other = if a == self_id { b } else { a };
        let Some(device) = all.iter().find(|d| d.id == other).cloned() else { continue };
        let mut gs = conn.prepare("SELECT s.game_id, g.name, s.mapping_json FROM sync_pair_games s JOIN games g ON g.id = s.game_id WHERE s.pair_id = ?1 ORDER BY g.name")?;
        let games = gs
            .query_map([&id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(|(game_id, game_name, json)| {
                Ok(SharedGame {
                    cloud_key: crate::cloud::cloud_key(conn, &game_id)?,
                    game_id,
                    game_name,
                    mapping: serde_json::from_str(&json).unwrap_or_default(),
                })
            })
            .collect::<AppResult<Vec<_>>>()?;
        out.push(Pair { id, device, created_at, games });
    }
    Ok(out)
}

/// Share a game in a pair. `cloud_key` links it to the other device's entry when
/// the names differ (e.g. "Stardew Valley" vs "Stardew Valley (Wine)").
pub fn share_game(conn: &Connection, pair_id: &str, game_id: &str, cloud_key: Option<&str>, mapping: &Mapping) -> AppResult<()> {
    for local in mapping.roots.values() {
        if !Path::new(local).is_absolute() {
            return Err(AppError::Msg(format!("'{local}' isn't a full folder path")));
        }
    }
    conn.execute(
        "INSERT INTO sync_pair_games (pair_id, game_id, mapping_json) VALUES (?1, ?2, ?3)
         ON CONFLICT(pair_id, game_id) DO UPDATE SET mapping_json = ?3",
        params![pair_id, game_id, serde_json::to_string(mapping)?],
    )?;
    if let Some(k) = cloud_key.map(str::trim).filter(|k| !k.is_empty()) {
        conn.execute("UPDATE games SET cloud_key = ?2, cloud_base_hash = NULL WHERE id = ?1", params![game_id, k])?;
    }
    // A mapping can unblock a sync that was waiting for one.
    conn.execute(
        "UPDATE games SET cloud_conflict = NULL, sync_status = 'offline' WHERE id = ?1 AND cloud_conflict LIKE '%needs_mapping%'",
        [game_id],
    )?;
    Ok(())
}

pub fn unshare_game(conn: &Connection, pair_id: &str, game_id: &str) -> AppResult<()> {
    conn.execute("DELETE FROM sync_pair_games WHERE pair_id = ?1 AND game_id = ?2", params![pair_id, game_id])?;
    Ok(())
}

/// Test/setup helper: pair with `other` (creating device rows) and store a mapping.
#[cfg(test)]
pub fn save_mapping_for_device(conn: &Connection, self_id: &str, game_id: &str, other_id: &str, other_name: &str, json: &str) -> AppResult<()> {
    ensure_device(conn, other_id, other_name, "windows", false)?;
    let pair = create_pair(conn, self_id, other_id)?;
    share_game(conn, &pair, game_id, None, &serde_json::from_str(json)?)
}

// ------------------------------------------------------------------ path matching

/// Path components normalized for cross-platform comparison: lowercased, the
/// Windows drive / Wine `drive_c` prefix and the user name dropped.
pub fn path_parts(path: &str) -> Vec<String> {
    let parts: Vec<String> = path.split(['/', '\\']).filter(|p| !p.is_empty()).map(|p| p.to_lowercase()).collect();
    // Start inside the Windows filesystem when there is one.
    let start = parts.iter().position(|p| p == "drive_c").map(|i| i + 1).or_else(|| parts.first().filter(|p| p.len() == 2 && p.ends_with(':')).map(|_| 1)).unwrap_or(0);
    let mut out: Vec<String> = parts[start..].to_vec();
    if let Some(i) = out.iter().position(|p| p == "users" || p == "home") {
        if i + 1 < out.len() {
            out[i + 1] = "*".into();
        }
    }
    out
}

fn common_suffix(a: &[String], b: &[String]) -> usize {
    a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x == y).count()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RootSuggestion {
    pub remote_path_id: String,
    pub remote_path: String,
    pub kind: String,
    pub has_files: bool,
    pub local_path: Option<String>,
    /// 0..1; ≥ 0.6 is used automatically.
    pub confidence: f32,
    pub reason: String,
}

pub const CONFIDENT: f32 = 0.6;

/// Suggest where each of the other device's roots goes here.
pub fn suggest(remote: &[RootInfo], files: &[backup::FileInfo], local: &[GamePath]) -> Vec<RootSuggestion> {
    let remote_saves = remote.iter().filter(|r| r.kind == "save").count();
    let local_saves: Vec<&GamePath> = local.iter().filter(|p| p.kind == "save").collect();
    remote
        .iter()
        .map(|r| {
            let rp = path_parts(&r.path);
            let has_files = files.iter().any(|f| f.path_id == r.path_id);
            let best = local
                .iter()
                .filter(|l| l.kind == r.kind)
                .map(|l| {
                    let lp = path_parts(&l.path);
                    let n = common_suffix(&rp, &lp);
                    (l, n, n as f32 / rp.len().min(lp.len()).max(1) as f32)
                })
                .filter(|(_, n, _)| *n >= 1)
                .max_by(|a, b| a.2.total_cmp(&b.2));
            let (local_path, confidence, reason) = match best {
                Some((l, n, score)) if n >= 2 => (Some(l.path.clone()), if n >= 3 { score.max(0.85) } else { 0.7 }, format!("Same last {n} folders")),
                Some((l, _, _)) if r.kind == "save" && remote_saves == 1 && local_saves.len() == 1 => {
                    (Some(l.path.clone()), 0.7, "Only save folder on each device".into())
                }
                // Different names can mean different levels ("Game" here, "Game/Saves" there).
                // Restoring into the wrong level would remove files, so the user confirms it.
                None if r.kind == "save" && remote_saves == 1 && local_saves.len() == 1 => {
                    (Some(local_saves[0].path.clone()), 0.5, "Only save folder on each device, but the names differ".into())
                }
                Some((l, _, score)) => (Some(l.path.clone()), score.min(0.5), "Same folder name".into()),
                None => (None, 0.0, "No matching folder here — choose one".into()),
            };
            RootSuggestion { remote_path_id: r.path_id.clone(), remote_path: r.path.clone(), kind: r.kind.clone(), has_files, local_path, confidence, reason }
        })
        .collect()
}

/// Where another device's snapshot goes here: the pair's mapping if the game is
/// shared, otherwise only a confident suggestion for every save root with files.
pub fn mapping_for(conn: &Connection, game_id: &str, meta: &SnapshotMeta) -> AppResult<Option<RootMap>> {
    let explicit: Option<String> = conn
        .query_row(
            "SELECT g.mapping_json FROM sync_pair_games g JOIN sync_pairs p ON p.id = g.pair_id
             WHERE g.game_id = ?1 AND (p.device_a = ?2 OR p.device_b = ?2)",
            params![game_id, meta.device_id],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(json) = explicit {
        let m: Mapping = serde_json::from_str(&json)?;
        if !m.roots.is_empty() {
            let allowed: Vec<&str> = meta.roots.iter().filter(|r| r.kind == "save" || m.include_configs).map(|r| r.path_id.as_str()).collect();
            return Ok(Some(m.roots.into_iter().filter(|(k, _)| allowed.contains(&k.as_str())).map(|(k, v)| (k, PathBuf::from(v))).collect()));
        }
    }
    let local = savepaths::list(conn, game_id)?;
    let mut map = RootMap::new();
    for s in suggest(&meta.roots, &meta.files, &local) {
        if s.kind != "save" || !s.has_files {
            continue;
        }
        match s.local_path {
            Some(p) if s.confidence >= CONFIDENT => {
                map.insert(s.remote_path_id, PathBuf::from(p));
            }
            _ => return Ok(None),
        }
    }
    Ok((!map.is_empty()).then_some(map))
}

// ------------------------------------------------------------------ dry run

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileAction {
    pub rel: String,
    /// create | overwrite | unchanged | remove
    pub action: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RootPlan {
    pub remote_path: String,
    pub kind: String,
    pub local_path: Option<String>,
    /// Why nothing happens for this root (configs off, unmapped, empty).
    pub skipped: Option<String>,
    pub files: Vec<FileAction>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DryRun {
    pub snapshot_id: String,
    pub device_name: String,
    pub created_at: String,
    pub roots: Vec<RootPlan>,
    pub create: usize,
    pub overwrite: usize,
    pub unchanged: usize,
    pub remove: usize,
    /// Every root with files has a destination: a real sync would succeed.
    pub ready: bool,
}

/// What restoring `snap_id` with `mapping` would do, without writing anything.
pub fn dry_run(ctx: &Ctx, snap_id: &str, mapping: &Mapping) -> AppResult<DryRun> {
    let meta = backup::load_meta(ctx, snap_id)?;
    let mut rep = DryRun {
        snapshot_id: meta.id.clone(),
        device_name: meta.device_name.clone(),
        created_at: meta.created_at.clone(),
        roots: vec![],
        create: 0,
        overwrite: 0,
        unchanged: 0,
        remove: 0,
        ready: true,
    };
    for r in &meta.roots {
        let files: Vec<&backup::FileInfo> = meta.files.iter().filter(|f| f.path_id == r.path_id).collect();
        let local = mapping.roots.get(&r.path_id).cloned();
        let skipped = if r.kind == "config" && !mapping.include_configs {
            Some("Config folders aren't synced unless you include them".to_string())
        } else if files.is_empty() {
            Some("No files on the other device".to_string())
        } else if local.is_none() {
            rep.ready = false;
            Some("Not mapped to a folder here".to_string())
        } else {
            None
        };
        let mut plan = RootPlan { remote_path: r.path.clone(), kind: r.kind.clone(), local_path: local.clone(), skipped, files: vec![] };
        if plan.skipped.is_none() {
            let target = PathBuf::from(local.unwrap());
            let mut existing: HashMap<String, PathBuf> = HashMap::new();
            if r.is_file {
                if target.is_file() {
                    existing.insert(files[0].rel.clone(), target.clone());
                }
            } else if target.is_dir() {
                for e in walkdir::WalkDir::new(&target).into_iter().filter_map(Result::ok).filter(|e| e.file_type().is_file()) {
                    let rel = e.path().strip_prefix(&target).unwrap_or(e.path()).components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
                    if !backup::IGNORED.contains(&e.file_name().to_string_lossy().as_ref()) {
                        existing.insert(rel, e.path().to_path_buf());
                    }
                }
            }
            for f in &files {
                let action = match existing.remove(&f.rel) {
                    None => "create",
                    Some(p) if backup::sha256_file(&p)? == f.sha256 => "unchanged",
                    Some(_) => "overwrite",
                };
                plan.files.push(FileAction { rel: f.rel.clone(), action: action.into(), size: f.size });
            }
            let mut extra: Vec<_> = existing.into_keys().collect();
            extra.sort();
            for rel in extra {
                plan.files.push(FileAction { rel, action: "remove".into(), size: 0 });
            }
            for f in &plan.files {
                match f.action.as_str() {
                    "create" => rep.create += 1,
                    "overwrite" => rep.overwrite += 1,
                    "unchanged" => rep.unchanged += 1,
                    _ => rep.remove += 1,
                }
            }
        }
        rep.roots.push(plan);
    }
    Ok(rep)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup::{FileInfo, RootInfo};

    fn root(id: &str, kind: &str, path: &str) -> RootInfo {
        RootInfo { path_id: id.into(), kind: kind.into(), path: path.into(), is_file: false }
    }
    fn gp(id: &str, kind: &str, path: &str) -> GamePath {
        GamePath { id: id.into(), game_id: "g".into(), kind: kind.into(), path: path.into(), platform: "macos".into(), origin: "manual".into(), exists: true }
    }
    fn file(id: &str) -> FileInfo {
        FileInfo { path_id: id.into(), rel: "a".into(), size: 1, sha256: "x".into() }
    }

    #[test]
    fn windows_and_wine_paths_line_up() {
        assert_eq!(path_parts(r"C:\Users\Player\AppData\Roaming\StardewValley\Saves"), ["users", "*", "appdata", "roaming", "stardewvalley", "saves"]);
        assert_eq!(
            path_parts("/Users/me/Library/Application Support/CrossOver/Bottles/Steam/drive_c/users/crossover/AppData/Roaming/StardewValley/Saves"),
            ["users", "*", "appdata", "roaming", "stardewvalley", "saves"]
        );

        // Windows PC snapshot → Mac with the game in a CrossOver bottle.
        let remote = [
            root("w-save", "save", r"C:\Users\Player\AppData\Roaming\StardewValley\Saves"),
            root("w-cfg", "config", r"C:\Users\Player\AppData\Roaming\StardewValley\startup_preferences"),
        ];
        let local = [
            gp("m-save", "save", "/Users/y/Library/Application Support/CrossOver/Bottles/Steam/drive_c/users/crossover/AppData/Roaming/StardewValley/Saves"),
            gp("m-cfg", "config", "/Users/y/Library/Application Support/CrossOver/Bottles/Steam/drive_c/users/crossover/AppData/Roaming/StardewValley/startup_preferences"),
        ];
        let s = suggest(&remote, &[file("w-save")], &local);
        assert_eq!(s[0].local_path.as_deref(), Some(local[0].path.as_str()));
        assert!(s[0].confidence >= 0.99, "{:?}", s[0]);
        assert_eq!(s[1].kind, "config");

        // Native Mac build: different layout, but the game folder names agree.
        let native = [gp("n", "save", "/Users/y/.config/StardewValley/Saves")];
        let s = suggest(&remote[..1], &[file("w-save")], &native);
        assert_eq!(s[0].local_path.as_deref(), Some("/Users/y/.config/StardewValley/Saves"));
        assert!(s[0].confidence >= CONFIDENT);

        // Unrelated folders and several candidates: not confident, never auto-used.
        let two = [gp("a", "save", "/Games/X/One"), gp("b", "save", "/Games/X/Two")];
        let s = suggest(&remote[..1], &[file("w-save")], &two);
        assert!(s[0].confidence < CONFIDENT);
    }

    #[test]
    fn folders_on_different_levels_are_never_paired_automatically() {
        for (theirs, here) in [
            ("/Users/me/.config/Quest/Saves", r"C:\Users\Me\AppData\Roaming\Quest"),
            ("/Users/me/Library/Application Support/Quest/Saved Games", r"C:\Users\Me\Saved Games\Quest"),
        ] {
            let s = suggest(&[root("r", "save", theirs)], &[file("r")], &[gp("l", "save", here)]);
            assert!(s[0].confidence < CONFIDENT, "{theirs} → {here}: {:?}", s[0]);
            assert_eq!(s[0].local_path.as_deref(), Some(here), "still offered in Sync Pairs");
        }
    }

    #[test]
    fn mapping_for_prefers_explicit_and_skips_configs() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        crate::db::migrate(&mut conn).unwrap();
        let g = crate::games::add(&conn, serde_json::from_value(serde_json::json!({ "name": "Stardew Valley", "source": "wine" })).unwrap()).unwrap();
        // "/A" is not an absolute path on Windows.
        let abs = |p: &str| if cfg!(windows) { format!("C:{p}") } else { p.to_string() };
        savepaths::add(&conn, &g.id, "save", &abs("/A/Saves"), "wine", "manual").unwrap();
        savepaths::add(&conn, &g.id, "save", &abs("/B/Saves"), "wine", "manual").unwrap();
        let meta = SnapshotMeta {
            device_id: "pc".into(),
            roots: vec![root("w-save", "save", r"C:\X\Saves"), root("w-cfg", "config", r"C:\X\cfg")],
            files: vec![file("w-save"), file("w-cfg")],
            ..serde_json::from_value(serde_json::json!({
                "version": 1, "id": "s", "gameId": "x", "gameName": "", "createdAt": "", "deviceId": "", "deviceName": "PC",
                "platform": "windows", "tag": null, "kind": "auto", "playtimeSeconds": 0, "sizeBytes": 0, "archiveBytes": 0,
                "sha256": "", "contentHash": "", "compression": "zstd", "encrypted": false, "keyFingerprint": null, "roots": [], "files": []
            }))
            .unwrap()
        };
        // Two equally good local folders: no automatic choice.
        assert!(mapping_for(&conn, &g.id, &meta).unwrap().is_none());
        let mapping = Mapping { roots: [("w-save".to_string(), abs("/B/Saves")), ("w-cfg".to_string(), abs("/B/cfg"))].into(), include_configs: false };
        save_mapping_for_device(&conn, "me", &g.id, "pc", "PC", &serde_json::to_string(&mapping).unwrap()).unwrap();
        let m = mapping_for(&conn, &g.id, &meta).unwrap().unwrap();
        assert_eq!(m.len(), 1, "config root left out by default");
        assert_eq!(m["w-save"], PathBuf::from(abs("/B/Saves")));
        let pairs = list_pairs(&conn, "me").unwrap();
        assert_eq!(pairs[0].device.name, "PC");
        assert_eq!(pairs[0].games[0].mapping, mapping);
        assert!(share_game(&conn, &pairs[0].id, &g.id, None, &Mapping { roots: [("w".into(), "relative/path".into())].into(), include_configs: false }).is_err());
    }

    #[test]
    fn dry_run_lists_creates_overwrites_and_removals_without_writing() {
        use crate::cloud::tests::Device;
        use crate::storage::{CloudProvider, LocalProvider};
        use std::sync::Arc;
        let cloud = tempfile::tempdir().unwrap();
        let remote: Arc<dyn CloudProvider> = Arc::new(LocalProvider::new(cloud.path()).unwrap());
        let pc = Device::new("PC", remote.clone());
        pc.write("farm.sav", "pc farm");
        pc.write("same.sav", "same");
        pc.write("new.sav", "new");
        pc.sync();
        let mac = Device::new("Mac", remote.clone());
        mac.write("farm.sav", "mac farm");
        mac.write("same.sav", "same");
        mac.write("old.sav", "only on mac");
        // Index PC's latest on the Mac, as the Sync Pairs screen does.
        let (m, _) = crate::cloud::read_manifest(remote.as_ref()).unwrap();
        let latest = m.games["name:stardew valley"].latest.clone().unwrap();
        let ctx = mac.ctx();
        let snap = crate::cloud::index_remote(&ctx, &mac.cloud, &mac.game_id, &latest).unwrap();
        let theirs = savepaths::list(&pc.db.lock().unwrap(), &pc.game_id).unwrap();

        let unmapped = dry_run(&ctx, &snap, &Mapping::default()).unwrap();
        assert!(!unmapped.ready);

        let mapping = Mapping { roots: [(theirs[0].id.clone(), mac.saves.to_string_lossy().into_owned())].into(), include_configs: false };
        let d = dry_run(&ctx, &snap, &mapping).unwrap();
        assert!(d.ready);
        assert_eq!((d.create, d.overwrite, d.unchanged, d.remove), (1, 1, 1, 1));
        let acts: HashMap<&str, &str> = d.roots[0].files.iter().map(|f| (f.rel.as_str(), f.action.as_str())).collect();
        assert_eq!(acts["new.sav"], "create");
        assert_eq!(acts["farm.sav"], "overwrite");
        assert_eq!(acts["same.sav"], "unchanged");
        assert_eq!(acts["old.sav"], "remove");
        assert_eq!(mac.read("farm.sav"), "mac farm", "dry run writes nothing");
        assert!(!mac.saves.join("new.sav").exists());
    }
}
