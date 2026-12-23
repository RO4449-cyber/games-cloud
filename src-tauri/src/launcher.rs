//! Launching games and watching their processes.
//!
//! Three ways a launch is tracked:
//! * `Direct`  — we spawn the game (or Wine) ourselves and wait on the child: exact exit code.
//! * `Watch`   — a store client (Steam URL) starts the game; we poll for a process whose
//!   executable matches the game's `exec_path`. Exit code unknown.
//! * `Untracked` — store launch with no known executable: last-played only, no playtime.
//!
//! On exit we record the session, add playtime, and emit `game://exited`. A run that ends
//! with a non-zero exit code, a signal, or within `CRASH_WINDOW` counts as a crash.

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::error::{AppError, AppResult};
use crate::games::{self, Game};
use crate::state::AppState;
use crate::wine;

pub const CRASH_WINDOW: Duration = Duration::from_secs(10);
const WATCH_APPEAR_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, PartialEq)]
pub enum Mode {
    Direct,
    Watch(PathBuf),
    Untracked,
}

#[derive(Debug, Clone)]
pub struct LaunchPlan {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub env: BTreeMap<String, String>,
    /// For store launches: a URL opened with the OS handler instead of spawning `program`.
    pub url: Option<String>,
    pub mode: Mode,
}

#[derive(Clone)]
pub struct RunningGame {
    pub game_id: String,
    pub session_id: String,
    pub started_at: String,
    /// When playtime starts: at launch, or once a store-launched game's process appears.
    pub started: Arc<Mutex<Instant>>,
    pub pid: Arc<Mutex<Option<u32>>>,
    pub stop: Arc<AtomicBool>,
}

#[derive(Default)]
pub struct Running(pub Mutex<HashMap<String, RunningGame>>);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningInfo {
    pub game_id: String,
    pub session_id: String,
    pub started_at: String,
    pub pid: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameExited {
    pub game_id: String,
    pub game_name: String,
    pub session_id: String,
    pub duration_seconds: i64,
    pub exit_code: Option<i32>,
    pub crashed: bool,
    pub tracked: bool,
    pub stopped_by_user: bool,
    pub log_path: Option<String>,
}

// ------------------------------------------------------------------ planning

/// Split launch args, honouring "double" and 'single' quotes.
pub fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut has = false;
    for c in s.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => cur.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                has = true;
            }
            (None, c) if c.is_whitespace() => {
                if has || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            (None, c) => cur.push(c),
        }
    }
    if has || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// For a macOS `.app` bundle, the real executable inside it (so we get its exit code).
fn resolve_app_bundle(app: &Path) -> AppResult<PathBuf> {
    let info = app.join("Contents/Info.plist");
    let plist = plist::Value::from_file(&info).map_err(|e| AppError::Msg(format!("Can't read {}: {e}", info.display())))?;
    let exe = plist
        .as_dictionary()
        .and_then(|d| d.get("CFBundleExecutable"))
        .and_then(|v| v.as_string())
        .ok_or_else(|| AppError::Msg(format!("{} has no CFBundleExecutable", app.display())))?;
    Ok(app.join("Contents/MacOS").join(exe))
}

fn require_exec(g: &Game) -> AppResult<String> {
    g.exec_path
        .clone()
        .ok_or_else(|| AppError::Msg(format!("Set an executable for {} in its launch settings", g.name)))
}

/// Turn a game's settings into a concrete launch. `bottle` is required for Wine games.
/// Store-launched games: watch the configured executable, else any process
/// running from the install folder, else don't track.
fn watch_mode(g: &Game) -> Mode {
    match (&g.exec_path, &g.install_dir) {
        (Some(p), _) => Mode::Watch(PathBuf::from(p)),
        (None, Some(dir)) if Path::new(dir).is_dir() => Mode::Watch(PathBuf::from(dir)),
        _ => Mode::Untracked,
    }
}

pub fn plan(g: &Game, bottle: Option<&wine::Bottle>) -> AppResult<LaunchPlan> {
    let user_args = split_args(&g.launch_args);
    let user_cwd = g.working_dir.as_ref().map(PathBuf::from);

    match g.source.as_str() {
        "steam" => {
            let id = g
                .steam_app_id
                .as_ref()
                .filter(|s| s.chars().all(|c| c.is_ascii_digit()))
                .ok_or_else(|| AppError::Msg(format!("Set a numeric Steam App ID for {}", g.name)))?;
            Ok(LaunchPlan { program: PathBuf::new(), args: vec![], cwd: None, env: BTreeMap::new(), url: Some(format!("steam://rungameid/{id}")), mode: watch_mode(g) })
        }
        "epic" => {
            let app = g
                .store_id
                .as_ref()
                .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.'))
                .ok_or_else(|| AppError::Msg(format!("{} has no Epic app id — re-scan your libraries", g.name)))?;
            Ok(LaunchPlan { program: PathBuf::new(), args: vec![], cwd: None, env: BTreeMap::new(), url: Some(crate::stores::epic_launch_url(app)), mode: watch_mode(g) })
        }
        "wine" => {
            let b = bottle.ok_or_else(|| AppError::Msg(format!("Choose a bottle for {}", g.name)))?;
            if !b.exists {
                return Err(AppError::Msg(format!("Bottle '{}' no longer exists at {}", b.name, b.path)));
            }
            let exe = require_exec(g)?;
            let host_exe = wine::to_host_path(Path::new(&b.path), &exe);
            let (program, mut args) = wine::command_for(b, &exe)?;
            args.extend(user_args);
            let mut env = wine::env_for(b, g.graphics_backend.as_deref().or(b.graphics_backend.as_deref()));
            env.extend(g.env.clone());
            let cwd = user_cwd.or_else(|| host_exe.parent().map(Path::to_path_buf)).filter(|p| p.is_dir());
            Ok(LaunchPlan { program, args, cwd, env, url: None, mode: Mode::Direct })
        }
        _ => {
            // local / gog: run the executable directly.
            let exe = PathBuf::from(require_exec(g)?);
            if !exe.exists() {
                return Err(AppError::Msg(format!("Executable not found: {}", exe.display())));
            }
            let program = if exe.extension().is_some_and(|e| e == "app") { resolve_app_bundle(&exe)? } else { exe.clone() };
            let cwd = user_cwd.or_else(|| {
                if exe.extension().is_some_and(|e| e == "app") { None } else { exe.parent().map(Path::to_path_buf) }
            });
            Ok(LaunchPlan { program, args: user_args, cwd, env: g.env.clone(), url: None, mode: Mode::Direct })
        }
    }
}

// ------------------------------------------------------------------ launching

fn log_file(data_dir: &Path, game_id: &str) -> AppResult<(PathBuf, File)> {
    let dir = data_dir.join("logs").join(game_id);
    std::fs::create_dir_all(&dir)?;
    // Keep the 20 most recent logs per game.
    if let Ok(rd) = std::fs::read_dir(&dir) {
        let mut logs: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        logs.sort();
        let excess = logs.len().saturating_sub(19);
        for old in logs.into_iter().take(excess) {
            let _ = std::fs::remove_file(old);
        }
    }
    // UTC, like every other stored timestamp (the path is saved with the session).
    let path = dir.join(format!("{}.log", chrono::Utc::now().format("%Y%m%dT%H%M%SZ")));
    let file = File::create(&path)?;
    Ok((path, file))
}

fn spawn(plan: &LaunchPlan, log: &File) -> AppResult<Child> {
    let mut cmd = Command::new(&plan.program);
    cmd.args(&plan.args).envs(&plan.env).stdin(Stdio::null()).stdout(log.try_clone()?).stderr(log.try_clone()?);
    if let Some(cwd) = &plan.cwd {
        cmd.current_dir(cwd);
    }
    cmd.spawn().map_err(|e| AppError::Msg(format!("Couldn't start {}: {e}", plan.program.display())))
}

/// Launch a game; returns the new session id. Monitoring continues on a background thread.
pub fn launch(app: &AppHandle, game_id: &str) -> AppResult<String> {
    let state = app.state::<AppState>();
    let running = app.state::<Running>();
    if running.0.lock().unwrap().contains_key(game_id) {
        return Err(AppError::Msg("This game is already running".into()));
    }

    let (game, bottle) = {
        let conn = state.db.lock().map_err(|_| AppError::Msg("db lock poisoned".into()))?;
        let g = games::get(&conn, game_id)?;
        let b = match (&g.source[..], &g.bottle_id) {
            ("wine", Some(id)) => Some(wine::get(&conn, id)?),
            _ => None,
        };
        (g, b)
    };
    let plan = plan(&game, bottle.as_ref())?;

    let mut log_path = None;
    let mut child = None;
    match &plan.url {
        Some(url) => {
            tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| AppError::Msg(format!("Couldn't open {url}: {e}")))?;
        }
        None => {
            let (path, file) = log_file(&state.data_dir, game_id)?;
            child = Some(spawn(&plan, &file)?);
            log_path = Some(path.to_string_lossy().into_owned());
        }
    }

    let tracked = plan.mode != Mode::Untracked;
    let session_id = {
        let conn = state.db.lock().map_err(|_| AppError::Msg("db lock poisoned".into()))?;
        games::start_session(&conn, game_id, tracked, log_path.as_deref())?
    };

    let rg = RunningGame {
        game_id: game_id.to_string(),
        session_id: session_id.clone(),
        started_at: chrono::Utc::now().to_rfc3339(),
        started: Arc::new(Mutex::new(Instant::now())),
        pid: Arc::new(Mutex::new(child.as_ref().map(Child::id))),
        stop: Arc::new(AtomicBool::new(false)),
    };
    running.0.lock().unwrap().insert(game_id.to_string(), rg.clone());
    let _ = app.emit("game://started", RunningInfo { game_id: game_id.into(), session_id: session_id.clone(), started_at: rg.started_at.clone(), pid: *rg.pid.lock().unwrap() });
    set_tray_tooltip(app, Some(&game.name));

    let app = app.clone();
    let name = game.name.clone();
    std::thread::spawn(move || {
        let (exit_code, signalled, seen) = match (plan.mode.clone(), child) {
            (Mode::Direct, Some(child)) => wait_child(child, &rg),
            (Mode::Watch(exe), _) => watch_process(&exe, &rg),
            _ => (None, false, false),
        };
        finish(&app, &rg, &name, exit_code, signalled, seen && tracked, log_path);
    });

    Ok(session_id)
}

/// Wait on our own child. Returns (exit code, killed-by-signal, process-was-seen).
fn wait_child(mut child: Child, rg: &RunningGame) -> (Option<i32>, bool, bool) {
    loop {
        if rg.stop.load(Ordering::Relaxed) {
            let _ = child.kill();
        }
        match child.try_wait() {
            Ok(Some(status)) => return (status.code(), status.code().is_none(), true),
            Ok(None) => std::thread::sleep(Duration::from_millis(500)),
            Err(e) => {
                log::warn!("wait failed: {e}");
                return (None, false, true);
            }
        }
    }
}

fn within(exe: &Path, dir: &Path) -> bool {
    if cfg!(windows) {
        let (e, d) = (exe.to_string_lossy().to_lowercase(), dir.to_string_lossy().to_lowercase());
        e.starts_with(d.trim_end_matches('\\')) && e.len() > d.len()
    } else {
        exe.starts_with(dir) && exe != dir
    }
}

fn same_exe(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
    } else {
        a == b
    }
}

/// Poll for a store-launched process by executable path until it exits.
fn watch_process(exe: &Path, rg: &RunningGame) -> (Option<i32>, bool, bool) {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System, UpdateKind};
    let want = std::fs::canonicalize(exe).unwrap_or_else(|_| exe.to_path_buf());
    // A folder (install dir) or .app bundle matches any process whose executable lives inside it.
    let inside = want.is_dir();
    let kind = ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet);
    let mut sys = System::new_with_specifics(RefreshKind::nothing().with_processes(kind));
    let deadline = Instant::now() + WATCH_APPEAR_TIMEOUT;
    let mut pid = None;

    loop {
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
        let found = sys.processes().values().find(|p| p.exe().is_some_and(|e| if inside { within(e, &want) } else { same_exe(e, &want) }));
        match (found, pid) {
            (Some(p), _) => {
                if pid.is_none() {
                    *rg.pid.lock().unwrap() = Some(p.pid().as_u32());
                    *rg.started.lock().unwrap() = Instant::now();
                }
                pid = Some(p.pid());
                if rg.stop.load(Ordering::Relaxed) {
                    p.kill();
                }
            }
            (None, Some(_)) => return (None, false, true), // it was running, now gone
            (None, None) if Instant::now() > deadline || rg.stop.load(Ordering::Relaxed) => return (None, false, false),
            (None, None) => {}
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

fn finish(app: &AppHandle, rg: &RunningGame, name: &str, exit_code: Option<i32>, signalled: bool, tracked: bool, log_path: Option<String>) {
    let duration = rg.started.lock().unwrap().elapsed();
    let stopped = rg.stop.load(Ordering::Relaxed);
    let crashed = tracked && !stopped && (signalled || exit_code.is_some_and(|c| c != 0) || duration < CRASH_WINDOW);
    let secs = if tracked { duration.as_secs() as i64 } else { 0 };

    let state = app.state::<AppState>();
    if let Ok(conn) = state.db.lock() {
        if let Err(e) = games::end_session(&conn, &rg.session_id, &rg.game_id, tracked.then_some(secs), exit_code, crashed) {
            log::error!("failed to close session: {e}");
        }
    }
    app.state::<Running>().0.lock().unwrap().remove(&rg.game_id);
    set_tray_tooltip(app, None);

    let _ = app.emit(
        "game://exited",
        GameExited {
            game_id: rg.game_id.clone(),
            game_name: name.into(),
            session_id: rg.session_id.clone(),
            duration_seconds: secs,
            exit_code,
            crashed,
            tracked,
            stopped_by_user: stopped,
            log_path,
        },
    );
    if crashed {
        // Surface the Crash Doctor prompt even if we're living in the tray.
        crate::tray::show_main(app);
    }
    if tracked {
        let done = auto_backup(app, &rg.game_id, name);
        if !crashed {
            emit_summary(app, &rg.game_id, name, secs, done);
        }
    }
}

/// What the post-session toast shows.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    pub game_id: String,
    pub game_name: String,
    pub duration_seconds: i64,
    /// `None` when the game has no save locations.
    pub backup: Option<crate::backup::BackupOutcome>,
    pub backup_error: Option<String>,
    /// Paired devices this game is shared with.
    pub paired_devices: Vec<String>,
}

fn emit_summary(app: &AppHandle, game_id: &str, name: &str, secs: i64, done: Option<BackupDone>) {
    let paired_devices = app
        .state::<AppState>()
        .db
        .lock()
        .ok()
        .and_then(|c| crate::pairs::paired_devices_for_game(&c, game_id).ok())
        .unwrap_or_default();
    let (backup, backup_error) = done.map(|d| (d.outcome, d.error)).unwrap_or((None, None));
    let _ = app.emit("session://summary", SessionSummary { game_id: game_id.into(), game_name: name.into(), duration_seconds: secs, backup, backup_error, paired_devices });
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupDone {
    pub game_id: String,
    pub game_name: String,
    pub outcome: Option<crate::backup::BackupOutcome>,
    pub error: Option<String>,
}

/// Back up a game's saves after a session. Games without save locations are skipped.
fn auto_backup(app: &AppHandle, game_id: &str, name: &str) -> Option<BackupDone> {
    crate::autosaves::after_session(app, game_id);
    let state = app.state::<AppState>();
    let has_paths = state
        .db
        .lock()
        .ok()
        .and_then(|c| crate::savepaths::list(&c, game_id).ok())
        .is_some_and(|p| !p.is_empty());
    if !has_paths {
        return None;
    }
    let result = crate::commands::backup_ctx(&state).and_then(|ctx| {
        crate::backup::backup(&ctx, crate::backup::BackupRequest { game_id, kind: "auto", tag: None, force: false })
    });
    let (outcome, error) = match result {
        Ok(o) => (Some(o), None),
        Err(e) => {
            if let Ok(conn) = state.db.lock() {
                let _ = conn.execute("UPDATE games SET sync_status = 'error' WHERE id = ?1", [game_id]);
            }
            (None, Some(e.to_string()))
        }
    };
    let done = BackupDone { game_id: game_id.into(), game_name: name.into(), outcome, error };
    let _ = app.emit("backup://done", done.clone());
    Some(done)
}

fn set_tray_tooltip(app: &AppHandle, playing: Option<&str>) {
    if let Some(tray) = app.tray_by_id(crate::tray::TRAY_ID) {
        let text = playing.map(|n| format!("Games Cloud — playing {n}")).unwrap_or_else(|| "Games Cloud".into());
        let _ = tray.set_tooltip(Some(text));
    }
}

pub fn stop(app: &AppHandle, game_id: &str) -> AppResult<()> {
    let running = app.state::<Running>();
    let map = running.0.lock().unwrap();
    let rg = map.get(game_id).ok_or_else(|| AppError::Msg("That game isn't running".into()))?;
    rg.stop.store(true, Ordering::Relaxed);
    Ok(())
}

pub fn list_running(app: &AppHandle) -> Vec<RunningInfo> {
    app.state::<Running>()
        .0
        .lock()
        .unwrap()
        .values()
        .map(|r| RunningInfo { game_id: r.game_id.clone(), session_id: r.session_id.clone(), started_at: r.started_at.clone(), pid: *r.pid.lock().unwrap() })
        .collect()
}

/// Last `max_bytes` of a session log, for the crash prompt and (Phase 5) the Crash Doctor.
pub fn log_tail(path: &Path, max_bytes: u64) -> AppResult<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = File::open(path)?;
    let len = f.metadata()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(max_bytes)))?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(source: &str) -> Game {
        Game {
            id: "g".into(), name: "Test".into(), source: source.into(), exec_path: None, working_dir: None,
            launch_args: String::new(), env: BTreeMap::new(), bottle_id: None, graphics_backend: None, steam_app_id: None,
            sgdb_id: None, cover_url: None, hero_url: None, logo_url: None, playtime_seconds: 0, last_played_at: None,
            last_backup_at: None, sync_status: "offline".into(), favorite: false, created_at: String::new(),
            store_id: None, install_dir: None, origin: "manual".into(), steam_seconds: 0,
        }
    }

    #[test]
    fn splits_quoted_args() {
        assert_eq!(split_args(r#"-w  --name "Big Save" '' x"#), vec!["-w", "--name", "Big Save", "", "x"]);
        assert!(split_args("   ").is_empty());
    }

    #[test]
    fn steam_plans() {
        let mut g = game("steam");
        assert!(plan(&g, None).is_err());
        g.steam_app_id = Some("413150".into());
        let p = plan(&g, None).unwrap();
        assert_eq!(p.url.as_deref(), Some("steam://rungameid/413150"));
        assert_eq!(p.mode, Mode::Untracked);
        g.exec_path = Some("/games/sv".into());
        assert_eq!(plan(&g, None).unwrap().mode, Mode::Watch("/games/sv".into()));
        g.exec_path = None;
        g.install_dir = Some(std::env::temp_dir().to_string_lossy().into_owned());
        assert_eq!(plan(&g, None).unwrap().mode, Mode::Watch(std::env::temp_dir()));
        g.install_dir = Some("/definitely/not/here".into());
        assert_eq!(plan(&g, None).unwrap().mode, Mode::Untracked);
        let mut e = game("epic");
        e.store_id = Some("Min".into());
        assert_eq!(plan(&e, None).unwrap().url.as_deref(), Some("com.epicgames.launcher://apps/Min?action=launch&silent=true"));
        e.store_id = Some("x&evil=1".into());
        assert!(plan(&e, None).is_err());
        g.steam_app_id = Some("41; rm".into());
        assert!(plan(&g, None).is_err());
    }

    #[test]
    fn local_plan_requires_existing_exe() {
        let mut g = game("local");
        assert!(plan(&g, None).is_err());
        g.exec_path = Some("/definitely/not/here".into());
        assert!(plan(&g, None).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn local_plan_runs_and_reports_exit_code() {
        let mut g = game("local");
        g.exec_path = Some("/bin/sh".into());
        g.launch_args = r#"-c "echo hi; exit 3""#.into();
        let p = plan(&g, None).unwrap();
        assert_eq!(p.cwd.as_deref(), Some(Path::new("/bin")));
        let tmp = std::env::temp_dir().join(format!("gc-log-{}.log", uuid::Uuid::new_v4()));
        let f = File::create(&tmp).unwrap();
        let child = spawn(&p, &f).unwrap();
        let rg = RunningGame { game_id: "g".into(), session_id: "s".into(), started_at: String::new(), started: Arc::new(Mutex::new(Instant::now())), pid: Arc::default(), stop: Arc::default() };
        let (code, sig, seen) = wait_child(child, &rg);
        assert_eq!((code, sig, seen), (Some(3), false, true));
        assert_eq!(log_tail(&tmp, 100).unwrap().trim(), "hi");
        std::fs::remove_file(tmp).unwrap();
    }

    #[test]
    fn wine_plan_uses_bottle() {
        let tmp = std::env::temp_dir().join(format!("gc-bottle-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(tmp.join("drive_c/Games/X")).unwrap();
        let b = wine::Bottle { id: "b".into(), kind: "whisky".into(), name: "B".into(), path: tmp.to_string_lossy().into(),
            graphics_backend: Some("dxvk".into()), runner: Some("/w/wine64".into()), exists: true };
        let mut g = game("wine");
        g.exec_path = Some(r"C:\Games\X\x.exe".into());
        g.launch_args = "-dx11".into();
        g.env.insert("DXVK_HUD".into(), "fps".into());
        let p = plan(&g, Some(&b)).unwrap();
        assert_eq!(p.program, PathBuf::from("/w/wine64"));
        assert_eq!(p.args, vec![r"C:\Games\X\x.exe", "-dx11"]);
        assert_eq!(p.cwd, Some(tmp.join("drive_c/Games/X")));
        assert_eq!(p.env.get("WINEPREFIX").map(String::as_str), Some(tmp.to_str().unwrap()));
        assert_eq!(p.env.get("DXVK_HUD").map(String::as_str), Some("fps"));
        assert!(p.env.contains_key("WINEDLLOVERRIDES"));
        assert!(plan(&g, None).is_err());
        std::fs::remove_dir_all(tmp).unwrap();
    }
}
