//! First-pass environment scan used by the Setup Wizard.
//! Detects Wine-style prefixes on macOS and common game/save roots on Windows.
//! Phase 2 extends this with per-bottle app discovery and Wine version probing.

use std::path::{Path, PathBuf};

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedBottle {
    pub kind: &'static str, // crossover | whisky | porting_kit | wine
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedDir {
    pub label: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvScan {
    pub os: &'static str,
    pub bottles: Vec<DetectedBottle>,
    pub game_dirs: Vec<DetectedDir>,
    pub save_roots: Vec<DetectedDir>,
}

fn is_prefix(p: &Path) -> bool {
    p.join("drive_c").is_dir()
}

fn subdirs(p: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(p)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect())
        .unwrap_or_default()
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn push_dir(out: &mut Vec<DetectedDir>, label: &str, p: PathBuf) {
    if p.is_dir() {
        out.push(DetectedDir { label: label.into(), path: p.to_string_lossy().into_owned() });
    }
}

/// Read a Whisky bottle's display name from Metadata.plist, falling back to its folder name.
fn whisky_name(p: &Path) -> String {
    let plist = std::fs::read_to_string(p.join("Metadata.plist")).unwrap_or_default();
    // Minimal extraction: <key>name</key>\n<string>Foo</string>
    plist
        .split("<key>name</key>")
        .nth(1)
        .and_then(|rest| rest.split("<string>").nth(1))
        .and_then(|rest| rest.split("</string>").next())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| name_of(p))
}

pub fn scan(extra_prefixes: &[String]) -> EnvScan {
    let home = dirs::home_dir().unwrap_or_default();
    let mut bottles = Vec::new();
    let mut game_dirs = Vec::new();
    let mut save_roots = Vec::new();

    if cfg!(target_os = "macos") {
        let lib = home.join("Library");
        for b in subdirs(&lib.join("Application Support/CrossOver/Bottles")) {
            if is_prefix(&b) {
                bottles.push(DetectedBottle { kind: "crossover", name: name_of(&b), path: b.to_string_lossy().into() });
            }
        }
        for b in subdirs(&lib.join("Containers/com.isaacmarovitz.Whisky/Bottles")) {
            if is_prefix(&b) {
                bottles.push(DetectedBottle { kind: "whisky", name: whisky_name(&b), path: b.to_string_lossy().into() });
            }
        }
        // Porting Kit wrappers: *.app/Contents/SharedSupport/prefix
        for apps in [home.join("Applications"), home.join("Applications/Porting Kit"), PathBuf::from("/Applications/Porting Kit")] {
            for app in subdirs(&apps).into_iter().filter(|p| p.extension().is_some_and(|e| e == "app")) {
                let prefix = app.join("Contents/SharedSupport/prefix");
                if is_prefix(&prefix) {
                    let name = name_of(&app).trim_end_matches(".app").to_string();
                    bottles.push(DetectedBottle { kind: "porting_kit", name, path: prefix.to_string_lossy().into() });
                }
            }
        }
        let default_wine = home.join(".wine");
        if is_prefix(&default_wine) {
            bottles.push(DetectedBottle { kind: "wine", name: "Default (~/.wine)".into(), path: default_wine.to_string_lossy().into() });
        }
        push_dir(&mut game_dirs, "Steam (macOS)", lib.join("Application Support/Steam/steamapps/common"));
        push_dir(&mut game_dirs, "GOG Galaxy (macOS)", PathBuf::from("/Applications/GOG Galaxy.app"));
        push_dir(&mut save_roots, "Application Support", lib.join("Application Support"));
    }

    if cfg!(target_os = "windows") {
        let pf86 = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into());
        let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
        push_dir(&mut game_dirs, "Steam", PathBuf::from(&pf86).join(r"Steam\steamapps\common"));
        push_dir(&mut game_dirs, "GOG Galaxy", PathBuf::from(&pf86).join(r"GOG Galaxy\Games"));
        push_dir(&mut game_dirs, "GOG Games", PathBuf::from(r"C:\GOG Games"));
        push_dir(&mut game_dirs, "Epic Games", PathBuf::from(&pf).join("Epic Games"));
        if let Some(d) = dirs::config_dir() { push_dir(&mut save_roots, "%AppData% (Roaming)", d); }
        if let Some(d) = dirs::data_local_dir() { push_dir(&mut save_roots, "%LocalAppData%", d); }
        if let Some(d) = dirs::document_dir() {
            push_dir(&mut save_roots, "Documents\\My Games", d.join("My Games"));
        }
        push_dir(&mut save_roots, "Saved Games", home.join("Saved Games"));
    }

    // User-specified prefixes (any OS)
    for p in extra_prefixes.iter().map(PathBuf::from) {
        if is_prefix(&p) && !bottles.iter().any(|b| Path::new(&b.path) == p) {
            bottles.push(DetectedBottle { kind: "wine", name: name_of(&p), path: p.to_string_lossy().into() });
        }
    }

    EnvScan {
        os: if cfg!(target_os = "macos") { "macos" } else if cfg!(target_os = "windows") { "windows" } else { "linux" },
        bottles,
        game_dirs,
        save_roots,
    }
}
