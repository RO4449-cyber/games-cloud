mod autosaves;
mod backup;
mod branches;
mod commands;
mod cloud;
mod cloud_cmds;
mod ai;
mod crash;
mod db;
mod doctor_cmds;
mod fixes;
mod redact;
mod drive;
#[cfg(test)]
mod fake_drive;
mod error;
mod games;
mod launcher;
mod library;
mod library_cmds;
mod ludusavi;
mod metadata;
mod oauth;
mod pairs;
mod scanner;
mod steam_play;
mod secrets;
mod savepaths;
mod settings;
mod stats;
mod storage;
mod stores;
mod state;
mod tray;
mod vault;
mod wine;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use tauri::{Emitter, Manager, RunEvent, WindowEvent};

use crate::state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Must be first: a second launch just focuses the running instance.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| tray::show_main(app)))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(launcher::Running::default())
        .manage(doctor_cmds::Doctor::default())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--hidden"]),
        ))
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let db_path = data_dir.join("games-cloud.sqlite3");
            let conn = db::open(&db_path).map_err(|e| e.to_string())?;
            let s = settings::load(&conn).map_err(|e| e.to_string())?;
            let orphans = games::close_orphan_sessions(&conn).map_err(|e| e.to_string())?;
            if orphans > 0 {
                log::warn!("closed {orphans} play session(s) left open by a previous run");
            }

            app.manage(AppState {
                db: Mutex::new(conn),
                data_dir,
                db_path,
                run_in_background: AtomicBool::new(s.ui.run_in_background),
            });

            tray::build(app.handle())?;
            cloud_cmds::start_worker(app.handle());

            // Pick up newly installed store games in the background.
            if s.onboarding_complete && s.library.auto_scan_on_startup {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    match commands::run_library_scan(handle.clone()).await {
                        Ok(rep) => {
                            log::info!("startup library scan: {} found, {} added", rep.found, rep.added.len());
                            let _ = handle.emit("library://scanned", rep);
                        }
                        Err(e) => log::warn!("startup library scan failed: {e}"),
                    }
                    autosaves::spawn(&handle, None);
                });
            } else if s.onboarding_complete {
                autosaves::spawn(app.handle(), None);
            }

            // Started by the login item: stay in the tray/menu bar.
            if std::env::args().any(|a| a == "--hidden") && s.onboarding_complete {
                tray::hide_main(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    let bg = window.state::<AppState>().run_in_background.load(Ordering::Relaxed);
                    if bg {
                        api.prevent_close();
                        tray::hide_main(window.app_handle());
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_info,
            commands::get_settings,
            commands::update_settings,
            commands::list_games,
            commands::add_game,
            commands::update_game,
            commands::delete_game,
            commands::set_game_favorite,
            commands::scan_environment,
            commands::set_secret,
            commands::secret_status,
            commands::launch_game,
            commands::stop_game,
            commands::running_games,
            commands::list_sessions,
            commands::read_session_log,
            commands::list_bottles,
            commands::set_bottle_backend,
            commands::discover_bottle_apps,
            commands::sgdb_search,
            commands::sgdb_apply,
            commands::sgdb_auto,
            commands::list_game_paths,
            commands::add_game_path,
            commands::set_game_path_kind,
            commands::remove_game_path,
            commands::ludusavi_status,
            commands::ludusavi_update,
            commands::detect_save_paths,
            commands::backup_now,
            commands::list_snapshots,
            commands::recent_activity,
            commands::tag_snapshot,
            commands::delete_snapshot,
            commands::restore_snapshot,
            commands::export_snapshot_zip,
            commands::import_save_zip,
            commands::verify_snapshots,
            commands::storage_info,
            doctor_cmds::crash_sessions,
            doctor_cmds::crash_context,
            doctor_cmds::analyze_crash,
            doctor_cmds::ollama_models,
            doctor_cmds::preview_fix,
            doctor_cmds::apply_fix,
            doctor_cmds::undo_fix,
            doctor_cmds::support_bundle_preview,
            doctor_cmds::export_support_bundle,
            cloud_cmds::google_status,
            cloud_cmds::google_sign_in,
            cloud_cmds::google_cancel_sign_in,
            cloud_cmds::google_sign_out,
            cloud_cmds::sync_now,
            cloud_cmds::sync_queue,
            cloud_cmds::sync_retry_queue,
            cloud_cmds::cloud_attention,
            cloud_cmds::resolve_conflict,
            cloud_cmds::list_devices,
            cloud_cmds::list_pairs,
            cloud_cmds::create_pair,
            cloud_cmds::delete_pair,
            cloud_cmds::share_pair_game,
            cloud_cmds::unshare_pair_game,
            cloud_cmds::cloud_games,
            cloud_cmds::suggest_pair_mapping,
            cloud_cmds::dry_run_pair,
            commands::vault_status,
            commands::vault_generate,
            commands::vault_export,
            commands::vault_import,
            commands::find_saves,
            commands::play_history,
            cloud_cmds::test_drive,
            library_cmds::organized,
            library_cmds::create_collection,
            library_cmds::rename_collection,
            library_cmds::delete_collection,
            library_cmds::set_in_collection,
            library_cmds::set_tags,
            library_cmds::get_note,
            library_cmds::set_note,
            library_cmds::list_screenshots,
            library_cmds::add_screenshots,
            library_cmds::import_steam_screenshots,
            library_cmds::delete_screenshot,
            library_cmds::list_branches,
            library_cmds::create_branch,
            library_cmds::switch_branch,
            library_cmds::rename_branch,
            library_cmds::delete_branch,
            library_cmds::copy_snapshot_to_folder,
            commands::scan_libraries,
            commands::refresh_steam_playtime,
            commands::scan_ignored_count,
            commands::clear_scan_ignores,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Games Cloud")
        .run(|app, event| match event {
            // macOS: clicking the Dock icon while hidden brings the window back.
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { has_visible_windows: false, .. } => tray::show_main(app),
            // Closing the last window quits only when background mode is off.
            RunEvent::ExitRequested { api, code: None, .. }
                if app.state::<AppState>().run_in_background.load(Ordering::Relaxed) =>
            {
                api.prevent_exit();
            }
            _ => {}
        });
}
