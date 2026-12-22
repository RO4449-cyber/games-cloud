//! Tauri commands for the AI Crash Doctor: context, redacted payload, analysis,
//! fix preview/apply/undo, and Support Bundles.
//!
//! The frontend never supplies file paths or fix contents: it refers to a session and a
//! fix index, and every fix is taken from the analysis stored here.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::ai::{self, AiConfig, Diagnosis, FixKind};
use crate::crash::{self, BundlePreview, CrashContext, Limits, Payload, SessionInfo, Sources};
use crate::error::{AppError, AppResult};
use crate::fixes::{self, FixPreview, Plan};
use crate::redact::Redactor;
use crate::settings::{self, AiProvider};
use crate::state::AppState;
use crate::{games, savepaths, secrets, wine};

/// The latest analysis per session, kept in memory.
#[derive(Default)]
pub struct Doctor(Mutex<HashMap<String, Stored>>);

struct Stored {
    game_id: String,
    started_at: String,
    /// id → (kind, path) for every file the AI could see.
    files: HashMap<String, (String, PathBuf)>,
    diagnosis: Diagnosis,
}

fn lock(state: &AppState) -> AppResult<std::sync::MutexGuard<'_, rusqlite::Connection>> {
    state.db.lock().map_err(|_| AppError::Msg("db lock poisoned".into()))
}

async fn blocking<T: Send + 'static>(app: AppHandle, f: impl FnOnce(&AppHandle, &AppState) -> AppResult<T> + Send + 'static) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(move || f(&app, &app.state::<AppState>())).await.map_err(|e| AppError::Msg(e.to_string()))?
}

// ------------------------------------------------------------------ sessions

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashSession {
    pub id: String,
    pub game_id: String,
    pub game_name: String,
    pub cover_url: Option<String>,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub exit_code: Option<i64>,
    pub crashed: bool,
    pub has_log: bool,
    pub duration_seconds: Option<i64>,
}

fn secs_between(a: &str, b: Option<&str>) -> Option<i64> {
    let a = chrono::DateTime::parse_from_rfc3339(a).ok()?;
    let b = chrono::DateTime::parse_from_rfc3339(b?).ok()?;
    Some((b - a).num_seconds().max(0))
}

/// Recent finished sessions, newest first (crashes and clean exits; the UI filters).
#[tauri::command]
pub fn crash_sessions(state: tauri::State<AppState>) -> AppResult<Vec<CrashSession>> {
    let conn = lock(&state)?;
    let mut st = conn.prepare(
        "SELECT s.id, s.game_id, g.name, g.cover_url, s.started_at, s.ended_at, s.exit_code, s.crashed, s.log_path IS NOT NULL
         FROM play_sessions s JOIN games g ON g.id = s.game_id
         WHERE s.ended_at IS NOT NULL ORDER BY s.started_at DESC LIMIT 60",
    )?;
    let rows = st
        .query_map([], |r| {
            let started: String = r.get(4)?;
            let ended: Option<String> = r.get(5)?;
            Ok(CrashSession {
                id: r.get(0)?,
                game_id: r.get(1)?,
                game_name: r.get(2)?,
                cover_url: r.get(3)?,
                duration_seconds: secs_between(&started, ended.as_deref()),
                started_at: started,
                ended_at: ended,
                exit_code: r.get(6)?,
                crashed: r.get(7)?,
                has_log: r.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

// ------------------------------------------------------------------ context

/// Build the crash context for a session from the database and the filesystem.
fn gather(state: &AppState, session_id: &str) -> AppResult<CrashContext> {
    let (session, log_path, game, bottle, paths) = {
        let conn = lock(state)?;
        let (s, log_path): (SessionInfo, Option<String>) = conn
            .query_row("SELECT id, started_at, ended_at, exit_code, crashed, log_path, game_id FROM play_sessions WHERE id = ?1", [session_id], |r| {
                let started: String = r.get(1)?;
                let ended: Option<String> = r.get(2)?;
                Ok((
                    SessionInfo { id: r.get(0)?, duration_seconds: secs_between(&started, ended.as_deref()), started_at: started, ended_at: ended, exit_code: r.get(3)?, crashed: r.get(4)? },
                    r.get(5)?,
                ))
            })
            .map_err(|_| AppError::Msg("That session no longer exists".into()))?;
        let game_id: String = conn.query_row("SELECT game_id FROM play_sessions WHERE id = ?1", [session_id], |r| r.get(0))?;
        let game = games::get(&conn, &game_id)?;
        let bottle = game.bottle_id.as_deref().and_then(|b| wine::get(&conn, b).ok());
        let paths = savepaths::list(&conn, &game.id)?;
        (s, log_path, game, bottle, paths)
    };

    // Only logs we wrote ourselves.
    let logs_root = state.data_dir.join("logs");
    let session_log = log_path.map(PathBuf::from).filter(|p| p.starts_with(&logs_root));

    let exe = game.exec_path.as_deref().filter(|e| !e.is_empty()).map(|e| match &bottle {
        Some(b) if game.source == "wine" => wine::to_host_path(Path::new(&b.path), e),
        _ => PathBuf::from(e),
    });
    let exe_dir = exe.as_ref().and_then(|e| if e.extension().is_some_and(|x| x == "app") { Some(e.join("Contents/MacOS")) } else { e.parent().map(Path::to_path_buf) }).filter(|d| d.is_dir());
    let exe_stem = exe.as_ref().and_then(|e| e.file_stem()).map(|s| s.to_string_lossy().into_owned());

    let mut config_dirs: Vec<PathBuf> = paths.iter().filter(|p| p.exists).map(|p| PathBuf::from(&p.path)).collect();
    if let Some(d) = &exe_dir {
        config_dirs.push(d.clone());
    }
    if let Some(d) = game.install_dir.as_deref().map(PathBuf::from).filter(|d| d.is_dir()) {
        config_dirs.push(d);
    }
    let since = chrono::DateTime::parse_from_rfc3339(&session.started_at)
        .ok()
        .map(|t| SystemTime::UNIX_EPOCH + Duration::from_secs(t.timestamp().max(0) as u64))
        .map(|t| t - Duration::from_secs(120));
    let (crash_report_dirs, log_dirs) = crash::platform_dirs();
    let src = Sources { session_log, exe_dir, exe_stem, log_dirs: if bottle.is_some() { log_dirs } else { vec![] }, crash_report_dirs, config_dirs, since };
    let files = crash::collect_files(&src, &Limits::default());

    let backend = game.graphics_backend.clone().or_else(|| bottle.as_ref().and_then(|b| b.graphics_backend.clone()));
    let system = crash::system_info(bottle.as_ref().and_then(|b| b.runner.as_deref()), bottle.as_ref().map(|b| b.kind.as_str()), if game.source == "wine" { backend.as_deref() } else { None });
    Ok(CrashContext {
        game_id: game.id.clone(),
        game_name: game.name.clone(),
        source: game.source.clone(),
        launch_args: game.launch_args.clone(),
        env_keys: game.env.keys().cloned().collect(),
        session,
        system,
        files,
    })
}

/// Account names, home paths and every secret the app holds in the keychain.
fn redactor() -> Redactor {
    let mut known = vec![];
    for name in secrets::ALLOWED {
        if let Ok(Some(v)) = secrets::get(name) {
            if let Ok(j) = serde_json::from_str::<serde_json::Value>(&v) {
                if let Some(t) = j.get("access_token").and_then(|t| t.as_str()) {
                    known.push(t.to_string());
                }
            }
            known.push(v);
        }
    }
    Redactor::for_this_machine().with_known_secrets(known)
}

fn ai_config(state: &AppState) -> AppResult<AiConfig> {
    let s = settings::load(&*lock(state)?)?;
    let api_key = ai::key_name(&s.ai.provider).and_then(|k| secrets::get(k).ok().flatten());
    Ok(AiConfig { provider: s.ai.provider, model: s.ai.model.unwrap_or_default(), api_key, ollama_url: s.ai.ollama_url, base_url: None })
}

/// Cloud providers always get a redacted payload; the setting only applies to Ollama.
fn payload_for(state: &AppState, ctx: &CrashContext) -> AppResult<(Payload, AiConfig)> {
    let cfg = ai_config(state)?;
    let redact_local = settings::load(&*lock(state)?)?.ai.redact_secrets;
    let r = redactor();
    let use_redactor = !ai::is_local(&cfg.provider) || redact_local;
    Ok((crash::build_payload(ctx, use_redactor.then_some(&r)), cfg))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextView {
    pub context: CrashContext,
    pub payload: Payload,
    pub provider: AiProvider,
    pub model: String,
    /// `cloud` | `local` | `none`
    pub destination: String,
    pub key_present: bool,
    pub last_good_snapshot: Option<crate::backup::Snapshot>,
}

fn destination(p: &AiProvider) -> &'static str {
    match p {
        AiProvider::None => "none",
        AiProvider::Ollama => "local",
        _ => "cloud",
    }
}

#[tauri::command]
pub async fn crash_context(app: AppHandle, session_id: String) -> AppResult<ContextView> {
    blocking(app, move |_, state| {
        let context = gather(state, &session_id)?;
        let (payload, cfg) = payload_for(state, &context)?;
        let last_good_snapshot = fixes::last_good_snapshot(&*lock(state)?, &context.game_id, &context.session.started_at)?;
        Ok(ContextView {
            destination: destination(&cfg.provider).into(),
            key_present: ai::key_name(&cfg.provider).is_none() || cfg.api_key.is_some(),
            model: if cfg.model.is_empty() { ai::default_model(&cfg.provider).to_string() } else { cfg.model.clone() },
            provider: cfg.provider,
            context,
            payload,
            last_good_snapshot,
        })
    })
    .await
}

// ------------------------------------------------------------------ analysis

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisView {
    pub diagnosis: Diagnosis,
    pub provider: AiProvider,
    pub model: String,
    pub payload_sha256: String,
    pub payload_bytes: usize,
    pub redacted: bool,
    pub redactions: usize,
}

#[tauri::command]
pub async fn analyze_crash(app: AppHandle, session_id: String) -> AppResult<AnalysisView> {
    let sid = session_id.clone();
    let (ctx, payload, cfg) = blocking(app.clone(), move |_, state| {
        let ctx = gather(state, &sid)?;
        let (payload, cfg) = payload_for(state, &ctx)?;
        Ok((ctx, payload, cfg))
    })
    .await?;
    if !ai::is_local(&cfg.provider) && !payload.redacted {
        // Defence in depth: never send an unredacted payload to a cloud provider.
        return Err(AppError::Msg("Refusing to send an unredacted report to a cloud provider".into()));
    }
    let (mut diagnosis, model) = ai::diagnose(&cfg, &payload.text).await?;
    diagnosis.fixes.truncate(6);
    diagnosis.causes.truncate(8);

    let files = ctx.files.iter().filter(|f| f.skipped.is_none()).map(|f| (f.id.clone(), (f.kind.clone(), PathBuf::from(&f.path)))).collect();
    app.state::<Doctor>().0.lock().unwrap().insert(
        session_id,
        Stored { game_id: ctx.game_id.clone(), started_at: ctx.session.started_at.clone(), files, diagnosis: diagnosis.clone() },
    );
    Ok(AnalysisView {
        diagnosis,
        provider: cfg.provider,
        model,
        payload_sha256: payload.sha256,
        payload_bytes: payload.text.len(),
        redacted: payload.redacted,
        redactions: payload.report.total(),
    })
}

#[tauri::command]
pub async fn ollama_models(url: String) -> AppResult<Vec<String>> {
    ai::ollama_models(&url).await
}

// ------------------------------------------------------------------ fixes

/// Turn stored fix `index` into a plan plus what the user will see.
fn plan_fix(state: &AppState, doctor: &Doctor, session_id: &str, index: usize) -> AppResult<(FixPreview, Plan, String)> {
    let (fix, game_id, started_at, file) = {
        let map = doctor.0.lock().unwrap();
        let s = map.get(session_id).ok_or_else(|| AppError::Msg("Analyze the crash again — the diagnosis has expired".into()))?;
        let fix = s.diagnosis.fixes.get(index).cloned().ok_or_else(|| AppError::Msg("Unknown fix".into()))?;
        let file = s.files.get(fix.file_id.trim()).cloned();
        (fix, s.game_id.clone(), s.started_at.clone(), file)
    };
    let mut p = FixPreview { kind: fix.kind, title: fix.title.clone(), target: String::new(), diff: vec![], changes: vec![], snapshot: None, steps: fix.steps.clone(), token: None, blocked: None };
    let plan = match fix.kind {
        FixKind::ConfigEdit => {
            let Some((kind, path)) = file.filter(|(k, _)| k == "config") else {
                p.blocked = Some("This fix refers to a file that wasn't part of the crash report, so it can't be applied".into());
                return Ok((p, Plan::Manual, game_id));
            };
            debug_assert_eq!(kind, "config");
            p.target = path.to_string_lossy().into_owned();
            match fixes::plan_config_edit(&path, &fix.find, &fix.replace) {
                Ok((before, plan)) => {
                    if let Plan::Config { after, .. } = &plan {
                        p.diff = fixes::line_diff(&before, after);
                    }
                    plan
                }
                Err(e) => {
                    p.blocked = Some(e.to_string());
                    Plan::Manual
                }
            }
        }
        FixKind::LaunchArgs | FixKind::EnvVar | FixKind::GraphicsBackend => {
            let g = games::get(&*lock(state)?, &game_id)?;
            p.target = format!("{} launch settings", g.name);
            match fixes::plan_settings(&g, &fix) {
                Ok((changes, plan)) => {
                    p.changes = changes;
                    plan
                }
                Err(e) => {
                    p.blocked = Some(e.to_string());
                    Plan::Manual
                }
            }
        }
        FixKind::RestoreSnapshot => match fixes::last_good_snapshot(&*lock(state)?, &game_id, &started_at)? {
            Some(s) => {
                p.target = "Saves".into();
                let id = s.id.clone();
                p.snapshot = Some(s);
                Plan::Restore { snapshot_id: id }
            }
            None => {
                p.blocked = Some("There's no backup from before this session to restore".into());
                Plan::Manual
            }
        },
        FixKind::Manual => Plan::Manual,
    };
    p.token = plan.token();
    Ok((p, plan, game_id))
}

#[tauri::command]
pub async fn preview_fix(app: AppHandle, session_id: String, index: usize) -> AppResult<FixPreview> {
    blocking(app, move |app, state| Ok(plan_fix(state, &app.state::<Doctor>(), &session_id, index)?.0)).await
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FixResult {
    pub message: String,
    /// For `undo_fix` (config and launch-settings fixes).
    pub backup_id: Option<String>,
    /// The snapshot taken before a restore.
    pub safety_snapshot_id: Option<String>,
}

/// Apply a previewed fix. `token` must match the preview the user confirmed.
#[tauri::command]
pub async fn apply_fix(app: AppHandle, session_id: String, index: usize, token: String) -> AppResult<FixResult> {
    blocking(app, move |app, state| {
        let (preview, plan, game_id) = plan_fix(state, &app.state::<Doctor>(), &session_id, index)?;
        if let Some(why) = preview.blocked {
            return Err(AppError::Msg(why));
        }
        if preview.token.as_deref() != Some(token.as_str()) {
            return Err(AppError::Msg("Something changed since the preview — review the fix again before applying".into()));
        }
        if crate::launcher::list_running(app).iter().any(|r| r.game_id == game_id) {
            return Err(AppError::Msg("Quit the game before applying a fix".into()));
        }
        match plan {
            Plan::Config { path, before_sha, after } => {
                let id = fixes::apply_config(&state.data_dir, &game_id, &preview.title, &path, &before_sha, &after)?;
                Ok(FixResult { message: format!("Updated {} (the original is backed up)", path.file_name().unwrap_or_default().to_string_lossy()), backup_id: Some(id), safety_snapshot_id: None })
            }
            Plan::Settings { args, env, backend } => {
                let conn = lock(state)?;
                let g = games::get(&conn, &game_id)?;
                let id = fixes::apply_settings(&conn, &state.data_dir, &g, &preview.title, &args, &env, backend.as_deref())?;
                Ok(FixResult { message: format!("Updated {}'s launch settings", g.name), backup_id: Some(id), safety_snapshot_id: None })
            }
            Plan::Restore { snapshot_id } => {
                let ctx = crate::commands::backup_ctx(state)?;
                let rep = crate::backup::restore(&ctx, &snapshot_id, false)?;
                Ok(FixResult { message: format!("Restored {} files from the backup", rep.files_restored), backup_id: None, safety_snapshot_id: rep.safety_snapshot_id })
            }
            Plan::Manual => Err(AppError::Msg("This fix is done by hand — follow its steps".into())),
        }
    })
    .await
}

#[tauri::command]
pub async fn undo_fix(app: AppHandle, backup_id: String) -> AppResult<String> {
    blocking(app, move |_, state| fixes::undo(&*lock(state)?, &state.data_dir, &backup_id)).await
}

// ------------------------------------------------------------------ support bundle

#[tauri::command]
pub async fn support_bundle_preview(app: AppHandle, session_id: String) -> AppResult<BundlePreview> {
    blocking(app, move |_, state| Ok(crash::bundle_preview(&gather(state, &session_id)?, &redactor()))).await
}

#[tauri::command]
pub async fn export_support_bundle(app: AppHandle, session_id: String, dest: String) -> AppResult<BundlePreview> {
    blocking(app, move |_, state| crash::write_bundle(&gather(state, &session_id)?, &redactor(), Path::new(&dest))).await
}
