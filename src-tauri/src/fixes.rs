//! Applying Crash Doctor fixes — only after the user has seen a preview and confirmed it.
//!
//! Every change is preceded by a safety backup in `data_dir/fix-backups/<id>/`:
//! - config edits: a copy of the original file plus a manifest with both SHA-256s
//! - launch settings (arguments, environment, graphics backend): the previous values
//!
//! Previews carry a token (a hash of exactly what will change). Applying requires the
//! same token, and a config edit is refused if the file changed since the preview.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::ai::{Fix, FixKind};
use crate::error::{AppError, AppResult};
use crate::games::{self, Game, GameUpdate};

pub const BACKENDS: &[&str] = &["d3dmetal", "dxvk", "dxmt", "wined3d"];
const BLOCKED_ENV: &[&str] = &["PATH", "HOME", "USER", "SHELL", "TMPDIR", "WINEPREFIX", "WINESERVER", "WINELOADER", "COMSPEC", "SYSTEMROOT", "WINDIR"];
const BLOCKED_ENV_PREFIXES: &[&str] = &["DYLD_", "LD_"];

fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

// ------------------------------------------------------------------ diff

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    /// `equal` | `insert` | `delete` | `skip` (collapsed unchanged lines)
    pub tag: String,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub text: String,
}

/// A line diff with three lines of context around each change.
pub fn line_diff(before: &str, after: &str) -> Vec<DiffLine> {
    let diff = similar::TextDiff::from_lines(before, after);
    let mut out = vec![];
    for (i, group) in diff.grouped_ops(3).iter().enumerate() {
        if i > 0 {
            out.push(DiffLine { tag: "skip".into(), old_line: None, new_line: None, text: String::new() });
        }
        for op in group {
            for change in diff.iter_changes(op) {
                let tag = match change.tag() {
                    similar::ChangeTag::Equal => "equal",
                    similar::ChangeTag::Insert => "insert",
                    similar::ChangeTag::Delete => "delete",
                };
                out.push(DiffLine {
                    tag: tag.into(),
                    old_line: change.old_index().map(|n| n + 1),
                    new_line: change.new_index().map(|n| n + 1),
                    text: change.value().trim_end_matches(['\n', '\r']).to_string(),
                });
            }
        }
    }
    out
}

// ------------------------------------------------------------------ previews

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingChange {
    pub label: String,
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FixPreview {
    pub kind: FixKind,
    pub title: String,
    /// What will be written: a file path, "Launch arguments", a snapshot…
    pub target: String,
    pub diff: Vec<DiffLine>,
    pub changes: Vec<SettingChange>,
    pub snapshot: Option<crate::backup::Snapshot>,
    pub steps: Vec<String>,
    /// Pass back to `apply`. `None` when the fix can't be applied automatically.
    pub token: Option<String>,
    pub blocked: Option<String>,
}

/// A planned change, ready to apply.
#[derive(Debug, Clone)]
pub enum Plan {
    Config { path: PathBuf, before_sha: String, after: String },
    Settings { args: String, env: BTreeMap<String, String>, backend: Option<String> },
    Restore { snapshot_id: String },
    Manual,
}

impl Plan {
    pub fn token(&self) -> Option<String> {
        let s = match self {
            Plan::Config { path, before_sha, after } => format!("config\n{}\n{before_sha}\n{}", path.display(), sha(after.as_bytes())),
            Plan::Settings { args, env, backend } => format!("settings\n{args}\n{}\n{backend:?}", serde_json::to_string(env).unwrap_or_default()),
            Plan::Restore { snapshot_id } => format!("restore\n{snapshot_id}"),
            Plan::Manual => return None,
        };
        Some(sha(s.as_bytes()))
    }
}

/// Plan a config edit: `find` must occur exactly once in the file.
pub fn plan_config_edit(path: &Path, find: &str, replace: &str) -> AppResult<(String, Plan)> {
    if find.is_empty() {
        return Err(AppError::Msg("The fix doesn't say which text to change".into()));
    }
    let bytes = std::fs::read(path).map_err(|e| AppError::Msg(format!("Can't read {}: {e}", path.display())))?;
    let before = String::from_utf8(bytes.clone()).map_err(|_| AppError::Msg("Only UTF-8 text files can be edited automatically".into()))?;
    // Models often normalise line endings; match on LF and write back in the file's style.
    let crlf = before.contains("\r\n");
    let norm = |s: &str| s.replace("\r\n", "\n");
    let (b, f, r) = (norm(&before), norm(find), norm(replace));
    match b.matches(f.as_str()).count() {
        0 => return Err(AppError::Msg("The text this fix changes isn't in the file (it may have changed since the crash)".into())),
        1 => {}
        n => return Err(AppError::Msg(format!("The text this fix changes appears {n} times in the file, so it can't be applied safely"))),
    }
    let mut after = b.replacen(f.as_str(), &r, 1);
    if crlf {
        after = after.replace('\n', "\r\n");
    }
    if after == before {
        return Err(AppError::Msg("This fix wouldn't change anything".into()));
    }
    Ok((before, Plan::Config { path: path.to_path_buf(), before_sha: sha(&bytes), after }))
}

pub fn validate_env(key: &str, value: &str) -> AppResult<()> {
    let ok = !key.is_empty() && key.len() <= 64 && key.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !ok {
        return Err(AppError::Msg(format!("'{key}' isn't a valid environment variable name")));
    }
    let up = key.to_ascii_uppercase();
    if BLOCKED_ENV.contains(&up.as_str()) || BLOCKED_ENV_PREFIXES.iter().any(|p| up.starts_with(p)) {
        return Err(AppError::Msg(format!("Games Cloud won't change {key} automatically")));
    }
    if value.len() > 512 || value.contains(['\0', '\n', '\r']) {
        return Err(AppError::Msg("That environment value isn't allowed".into()));
    }
    Ok(())
}

/// Plan a launch-settings change for `game`.
pub fn plan_settings(game: &Game, fix: &Fix) -> AppResult<(Vec<SettingChange>, Plan)> {
    let mut args = game.launch_args.clone();
    let mut env = game.env.clone();
    let mut backend = game.graphics_backend.clone();
    let mut changes = vec![];
    match fix.kind {
        FixKind::LaunchArgs => {
            let new = fix.launch_args.trim().to_string();
            if new.len() > 1024 || new.contains(['\0', '\n', '\r']) {
                return Err(AppError::Msg("Those launch arguments aren't allowed".into()));
            }
            if new == args {
                return Err(AppError::Msg("The launch arguments are already set this way".into()));
            }
            changes.push(SettingChange { label: "Launch arguments".into(), before: args.clone(), after: new.clone() });
            args = new;
        }
        FixKind::EnvVar => {
            let k = fix.env_key.trim();
            validate_env(k, &fix.env_value)?;
            let old = env.get(k).cloned().unwrap_or_default();
            if old == fix.env_value {
                return Err(AppError::Msg(format!("{k} is already set this way")));
            }
            changes.push(SettingChange { label: k.to_string(), before: old, after: fix.env_value.clone() });
            if fix.env_value.is_empty() {
                env.remove(k);
            } else {
                env.insert(k.to_string(), fix.env_value.clone());
            }
        }
        FixKind::GraphicsBackend => {
            let b = fix.graphics_backend.trim().to_lowercase();
            if game.source != "wine" {
                return Err(AppError::Msg("Graphics backends only apply to games run through Wine".into()));
            }
            if !BACKENDS.contains(&b.as_str()) {
                return Err(AppError::Msg(format!("Unknown graphics backend '{b}'")));
            }
            if backend.as_deref() == Some(b.as_str()) {
                return Err(AppError::Msg(format!("{} already uses {b}", game.name)));
            }
            changes.push(SettingChange { label: "Graphics backend".into(), before: backend.clone().unwrap_or_else(|| "Bottle default".into()), after: b.clone() });
            backend = Some(b);
        }
        _ => return Err(AppError::Msg("Not a launch-settings fix".into())),
    }
    Ok((changes, Plan::Settings { args, env, backend }))
}

/// The newest snapshot of this device taken before `before` (UTC RFC 3339).
pub fn last_good_snapshot(conn: &Connection, game_id: &str, before: &str) -> AppResult<Option<crate::backup::Snapshot>> {
    let snaps = crate::backup::list_snapshots(conn, game_id)?;
    let local: std::collections::HashSet<String> = {
        let mut st = conn.prepare("SELECT id FROM snapshots WHERE game_id = ?1 AND cloud_folder IS NULL")?;
        let ids = st.query_map([game_id], |r| r.get::<_, String>(0))?.collect::<Result<_, _>>()?;
        ids
    };
    Ok(snaps.into_iter().filter(|s| local.contains(&s.id) && s.created_at.as_str() < before).max_by(|a, b| a.created_at.cmp(&b.created_at)))
}

// ------------------------------------------------------------------ backups

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupManifest {
    pub id: String,
    pub game_id: String,
    pub kind: String, // config | settings
    pub created_at: String,
    pub title: String,
    pub target: Option<String>,
    pub sha_before: Option<String>,
    pub sha_after: Option<String>,
    pub launch_args: Option<String>,
    pub env: Option<BTreeMap<String, String>>,
    pub graphics_backend: Option<String>,
    pub undone: bool,
}

fn backups_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("fix-backups")
}

fn new_backup(data_dir: &Path, m: &BackupManifest) -> AppResult<PathBuf> {
    let dir = backups_dir(data_dir).join(&m.id);
    std::fs::create_dir_all(&dir)?;
    write_manifest(&dir, m)?;
    Ok(dir)
}

fn write_manifest(dir: &Path, m: &BackupManifest) -> AppResult<()> {
    std::fs::write(dir.join("manifest.json"), serde_json::to_vec_pretty(m)?)?;
    Ok(())
}

pub fn read_backup(data_dir: &Path, id: &str) -> AppResult<(PathBuf, BackupManifest)> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(AppError::Msg("Unknown fix backup".into()));
    }
    let dir = backups_dir(data_dir).join(id);
    let m: BackupManifest = serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).map_err(|_| AppError::Msg("That fix backup no longer exists".into()))?)?;
    Ok((dir, m))
}

/// Write `bytes` to `path` via a temporary file in the same folder, keeping permissions.
fn write_atomic(path: &Path, bytes: &[u8]) -> AppResult<()> {
    let dir = path.parent().ok_or_else(|| AppError::Msg("Invalid file path".into()))?;
    let perms = std::fs::metadata(path).ok().map(|m| m.permissions());
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    std::io::Write::write_all(&mut tmp, bytes)?;
    tmp.as_file().sync_all()?;
    if let Some(p) = perms {
        let _ = std::fs::set_permissions(tmp.path(), p);
    }
    tmp.persist(path).map_err(|e| AppError::Msg(e.to_string()))?;
    Ok(())
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// Apply a config edit after backing the file up. Returns the backup id.
pub fn apply_config(data_dir: &Path, game_id: &str, title: &str, path: &Path, before_sha: &str, after: &str) -> AppResult<String> {
    let current = std::fs::read(path).map_err(|e| AppError::Msg(format!("Can't read {}: {e}", path.display())))?;
    if sha(&current) != before_sha {
        return Err(AppError::Msg("The file changed since the preview — preview the fix again".into()));
    }
    let m = BackupManifest {
        id: uuid::Uuid::new_v4().to_string(),
        game_id: game_id.into(),
        kind: "config".into(),
        created_at: now(),
        title: title.into(),
        target: Some(path.to_string_lossy().into_owned()),
        sha_before: Some(before_sha.into()),
        sha_after: Some(sha(after.as_bytes())),
        launch_args: None,
        env: None,
        graphics_backend: None,
        undone: false,
    };
    let dir = new_backup(data_dir, &m)?;
    // The safety copy is verified before the original is touched.
    std::fs::write(dir.join("original"), &current)?;
    if sha(&std::fs::read(dir.join("original"))?) != before_sha {
        return Err(AppError::Msg("Couldn't verify the safety backup; nothing was changed".into()));
    }
    write_atomic(path, after.as_bytes())?;
    Ok(m.id)
}

/// Apply launch-settings changes after recording the previous values.
pub fn apply_settings(conn: &Connection, data_dir: &Path, game: &Game, title: &str, args: &str, env: &BTreeMap<String, String>, backend: Option<&str>) -> AppResult<String> {
    let m = BackupManifest {
        id: uuid::Uuid::new_v4().to_string(),
        game_id: game.id.clone(),
        kind: "settings".into(),
        created_at: now(),
        title: title.into(),
        target: None,
        sha_before: None,
        sha_after: None,
        launch_args: Some(game.launch_args.clone()),
        env: Some(game.env.clone()),
        graphics_backend: game.graphics_backend.clone(),
        undone: false,
    };
    new_backup(data_dir, &m)?;
    update_launch(conn, game, args, env.clone(), backend.map(str::to_string))?;
    Ok(m.id)
}

fn update_launch(conn: &Connection, g: &Game, args: &str, env: BTreeMap<String, String>, backend: Option<String>) -> AppResult<Game> {
    games::update(
        conn,
        &g.id,
        GameUpdate {
            name: g.name.clone(),
            source: g.source.clone(),
            exec_path: g.exec_path.clone(),
            working_dir: g.working_dir.clone(),
            launch_args: args.to_string(),
            env,
            bottle_id: g.bottle_id.clone(),
            graphics_backend: backend,
            steam_app_id: g.steam_app_id.clone(),
        },
    )
}

/// Put things back as they were before a fix.
pub fn undo(conn: &Connection, data_dir: &Path, id: &str) -> AppResult<String> {
    let (dir, mut m) = read_backup(data_dir, id)?;
    if m.undone {
        return Err(AppError::Msg("That fix was already undone".into()));
    }
    match m.kind.as_str() {
        "config" => {
            let target = PathBuf::from(m.target.clone().unwrap_or_default());
            let original = std::fs::read(dir.join("original"))?;
            if m.sha_before.as_deref() != Some(sha(&original).as_str()) {
                return Err(AppError::Msg("The safety backup is damaged; the file was left alone".into()));
            }
            if let Ok(cur) = std::fs::read(&target) {
                if m.sha_after.as_deref() != Some(sha(&cur).as_str()) {
                    return Err(AppError::Msg("The file changed after the fix, so undoing it would lose those changes. The original is in the fix backup folder.".into()));
                }
            }
            write_atomic(&target, &original)?;
        }
        "settings" => {
            let g = games::get(conn, &m.game_id)?;
            update_launch(conn, &g, m.launch_args.as_deref().unwrap_or_default(), m.env.clone().unwrap_or_default(), m.graphics_backend.clone())?;
        }
        _ => return Err(AppError::Msg("Unknown fix backup".into())),
    }
    m.undone = true;
    write_manifest(&dir, &m)?;
    Ok(format!("Undid “{}”", m.title))
}

// ------------------------------------------------------------------ tests

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::Risk;

    fn mem_db() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        crate::db::migrate(&mut c).unwrap();
        c
    }

    fn new_game(conn: &Connection, name: &str, source: &str) -> Game {
        games::add(conn, games::NewGame { name: name.into(), source: source.into(), exec_path: None, bottle_id: None, steam_app_id: None, cover_url: None }).unwrap()
    }

    fn fix(kind: FixKind) -> Fix {
        Fix {
            kind,
            title: "t".into(),
            rationale: String::new(),
            risk: Risk::Low,
            file_id: String::new(),
            find: String::new(),
            replace: String::new(),
            launch_args: String::new(),
            env_key: String::new(),
            env_value: String::new(),
            graphics_backend: String::new(),
            steps: vec![],
        }
    }

    #[test]
    fn config_edit_backs_up_then_applies_and_undoes() {
        let data = tempfile::tempdir().unwrap();
        let game = tempfile::tempdir().unwrap();
        let path = game.path().join("Engine.ini");
        let original = "[Video]\r\nFullscreen=1\r\nVSync=0\r\n";
        std::fs::write(&path, original).unwrap();

        let (before, plan) = plan_config_edit(&path, "Fullscreen=1\n", "Fullscreen=0\n").unwrap();
        assert_eq!(before, original);
        let Plan::Config { before_sha, after, .. } = plan.clone() else { panic!() };
        assert_eq!(after, "[Video]\r\nFullscreen=0\r\nVSync=0\r\n", "line endings preserved");
        let d = line_diff(&before, &after);
        assert!(d.iter().any(|l| l.tag == "delete" && l.text == "Fullscreen=1"));
        assert!(d.iter().any(|l| l.tag == "insert" && l.text == "Fullscreen=0"));
        assert!(plan.token().is_some());

        let id = apply_config(data.path(), "g1", "Windowed", &path, &before_sha, &after).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), after);
        let (dir, m) = read_backup(data.path(), &id).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("original")).unwrap(), original, "safety backup holds the original");
        assert_eq!(m.sha_before.as_deref(), Some(before_sha.as_str()));

        let conn = mem_db();
        undo(&conn, data.path(), &id).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        assert!(undo(&conn, data.path(), &id).is_err(), "undo only once");
    }

    #[test]
    fn config_edit_refuses_unsafe_cases() {
        let data = tempfile::tempdir().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.cfg");
        std::fs::write(&path, "x=1\nx=1\n").unwrap();
        assert!(plan_config_edit(&path, "x=1", "x=2").unwrap_err().to_string().contains("2 times"));
        assert!(plan_config_edit(&path, "y=1", "y=2").is_err());
        assert!(plan_config_edit(&path, "", "y").is_err());

        std::fs::write(&path, "a=1\n").unwrap();
        let (_, plan) = plan_config_edit(&path, "a=1", "a=2").unwrap();
        let Plan::Config { before_sha, after, .. } = plan else { panic!() };
        std::fs::write(&path, "a=1\nchanged=1\n").unwrap();
        assert!(apply_config(data.path(), "g", "t", &path, &before_sha, &after).unwrap_err().to_string().contains("changed since the preview"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a=1\nchanged=1\n", "nothing written");
        assert!(!backups_dir(data.path()).exists() || std::fs::read_dir(backups_dir(data.path())).unwrap().count() == 0, "no backup for a refused fix");
    }

    #[test]
    fn undo_refuses_to_clobber_later_edits() {
        let data = tempfile::tempdir().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.ini");
        std::fs::write(&path, "a=1\n").unwrap();
        let (_, Plan::Config { before_sha, after, .. }) = plan_config_edit(&path, "a=1", "a=2").unwrap() else { panic!() };
        let id = apply_config(data.path(), "g", "t", &path, &before_sha, &after).unwrap();
        std::fs::write(&path, "a=3\n").unwrap();
        let conn = mem_db();
        assert!(undo(&conn, data.path(), &id).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a=3\n");
        assert!(read_backup(data.path(), "../../etc").is_err());
    }

    #[test]
    fn settings_fix_backs_up_and_undoes() {
        let data = tempfile::tempdir().unwrap();
        let conn = mem_db();
        let g = new_game(&conn, "Wine Game", "wine");
        let mut f = fix(FixKind::GraphicsBackend);
        f.graphics_backend = "D3DMetal".into();
        let (changes, plan) = plan_settings(&g, &f).unwrap();
        assert_eq!(changes[0].after, "d3dmetal");
        let Plan::Settings { args, env, backend } = plan else { panic!() };
        let id = apply_settings(&conn, data.path(), &g, "Use D3DMetal", &args, &env, backend.as_deref()).unwrap();
        assert_eq!(games::get(&conn, &g.id).unwrap().graphics_backend.as_deref(), Some("d3dmetal"));
        undo(&conn, data.path(), &id).unwrap();
        assert_eq!(games::get(&conn, &g.id).unwrap().graphics_backend, g.graphics_backend);

        let mut e = fix(FixKind::EnvVar);
        e.env_key = "DYLD_INSERT_LIBRARIES".into();
        e.env_value = "/tmp/x.dylib".into();
        assert!(plan_settings(&g, &e).is_err());
        e.env_key = "DXVK_HUD".into();
        e.env_value = "fps".into();
        let (_, Plan::Settings { env, .. }) = plan_settings(&g, &e).unwrap() else { panic!() };
        assert_eq!(env.get("DXVK_HUD").map(String::as_str), Some("fps"));

        let mut a = fix(FixKind::LaunchArgs);
        a.launch_args = "-dx11\nrm -rf /".into();
        assert!(plan_settings(&g, &a).is_err());

        let local = new_game(&conn, "Native", "local");
        assert!(plan_settings(&local, &f).is_err(), "backends are Wine-only");
    }
}
