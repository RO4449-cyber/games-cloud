use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

use rusqlite::Connection;

pub struct AppState {
    pub db: Mutex<Connection>,
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    /// Mirrors `settings.ui.run_in_background` so the close handler needn't touch the DB.
    pub run_in_background: AtomicBool,
}
