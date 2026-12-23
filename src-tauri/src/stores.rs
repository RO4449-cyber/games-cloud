//! Store library scanner: finds installed Steam, GOG and Epic games from their
//! on-disk manifests, and merges them into the library without duplicates.
//!
//! * Steam — `libraryfolders.vdf` lists library roots; each root's
//!   `steamapps/appmanifest_<id>.acf` describes one installed app.
//! * GOG — every install ships a `goggame-<id>.info` JSON file (on macOS inside
//!   the `.app` bundle's `Contents/Resources`). On Windows, Galaxy also records
//!   install paths in the registry.
//! * Epic — the launcher keeps one `<hash>.item` JSON file per install in its
//!   `Data/Manifests` folder.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::AppResult;
use crate::games::{self, Game};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalArt {
    pub cover: Option<PathBuf>,
    pub hero: Option<PathBuf>,
    pub logo: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreGame {
    pub source: &'static str, // steam | gog | epic
    pub store_id: String,
    pub name: String,
    pub install_dir: PathBuf,
    /// Executable (or `.app` bundle) to run or watch, when the manifest names one.
    pub exec_path: Option<PathBuf>,
    pub launch_args: String,
    pub working_dir: Option<PathBuf>,
    pub art: LocalArt,
}

// ------------------------------------------------------------------ VDF (Valve KeyValues)

#[derive(Debug, Clone, PartialEq)]
pub enum Vdf {
    Str(String),
    Obj(Vec<(String, Vdf)>),
}

impl Vdf {
    /// Case-insensitive child lookup (Steam isn't consistent about key case).
    pub fn get(&self, key: &str) -> Option<&Vdf> {
        match self {
            Vdf::Obj(items) => items.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v),
            Vdf::Str(_) => None,
        }
    }
    pub fn str(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Vdf::Str(s) => Some(s),
            Vdf::Obj(_) => None,
        }
    }
    pub fn entries(&self) -> &[(String, Vdf)] {
        match self {
            Vdf::Obj(items) => items,
            Vdf::Str(_) => &[],
        }
    }
}

/// Parse text KeyValues. Tolerant: unknown tokens and `//` comments are skipped,
/// and an unterminated document returns what was read.
pub fn parse_vdf(text: &str) -> Vdf {
    fn token(chars: &mut std::iter::Peekable<std::str::Chars>) -> Option<Tok> {
        loop {
            let c = *chars.peek()?;
            if c.is_whitespace() {
                chars.next();
            } else if c == '/' {
                // `// comment` to end of line
                chars.next();
                if chars.peek() == Some(&'/') {
                    for c in chars.by_ref() {
                        if c == '\n' {
                            break;
                        }
                    }
                }
            } else if c == '{' {
                chars.next();
                return Some(Tok::Open);
            } else if c == '}' {
                chars.next();
                return Some(Tok::Close);
            } else if c == '"' {
                chars.next();
                let mut s = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some(o) => s.push(o),
                            None => break,
                        },
                        o => s.push(o),
                    }
                }
                return Some(Tok::Str(s));
            } else {
                // Unquoted token (rare); read to whitespace or brace.
                let mut s = String::new();
                while let Some(&c) = chars.peek() {
                    if c.is_whitespace() || c == '{' || c == '}' || c == '"' {
                        break;
                    }
                    s.push(c);
                    chars.next();
                }
                return Some(Tok::Str(s));
            }
        }
    }
    enum Tok {
        Open,
        Close,
        Str(String),
    }
    fn object(chars: &mut std::iter::Peekable<std::str::Chars>) -> Vec<(String, Vdf)> {
        let mut items = Vec::new();
        while let Some(t) = token(chars) {
            match t {
                Tok::Close => break,
                Tok::Open => {
                    object(chars); // value without a key: skip
                }
                Tok::Str(key) => match token(chars) {
                    Some(Tok::Str(v)) => items.push((key, Vdf::Str(v))),
                    Some(Tok::Open) => items.push((key, Vdf::Obj(object(chars)))),
                    Some(Tok::Close) | None => break,
                },
            }
        }
        items
    }
    Vdf::Obj(object(&mut text.chars().peekable()))
}

// ------------------------------------------------------------------ Steam

/// Tools and runtimes that show up as "installed apps" but aren't games.
const STEAM_NON_GAMES: &[&str] = &["228980", "1070560", "1391110", "1628350", "1493710", "2180100", "1826330"];

fn steam_is_tool(app_id: &str, name: &str) -> bool {
    STEAM_NON_GAMES.contains(&app_id)
        || name.starts_with("Proton ")
        || name == "Proton Experimental"
        || name.starts_with("Steam Linux Runtime")
        || name.starts_with("Steamworks")
}

/// `steamapps` folders for every library listed in `<root>/steamapps/libraryfolders.vdf`.
pub fn steam_libraries(steam_root: &Path) -> Vec<PathBuf> {
    let main = steam_root.join("steamapps");
    let mut out = vec![main.clone()];
    let vdf = std::fs::read_to_string(main.join("libraryfolders.vdf")).map(|t| parse_vdf(&t)).unwrap_or(Vdf::Obj(vec![]));
    let root = vdf.get("libraryfolders").or_else(|| vdf.get("LibraryFolders"));
    for (key, val) in root.map(Vdf::entries).unwrap_or_default() {
        if !key.chars().all(|c| c.is_ascii_digit()) {
            continue; // e.g. "contentstatsid"
        }
        // New format: "0" { "path" "…" }; old format: "1" "D:\\Games"
        let path = match val {
            Vdf::Obj(_) => val.str("path"),
            Vdf::Str(s) => Some(s.as_str()),
        };
        if let Some(p) = path {
            let lib = PathBuf::from(p).join("steamapps");
            if !out.iter().any(|o| same_path(o, &lib)) {
                out.push(lib);
            }
        }
    }
    out.into_iter().filter(|p| p.is_dir()).collect()
}

fn same_path(a: &Path, b: &Path) -> bool {
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    canon(a) == canon(b)
}

/// Every installed game in the given `steamapps` folders.
pub fn scan_steam(steamapps: &[PathBuf], librarycache: Option<&Path>) -> Vec<StoreGame> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for lib in steamapps {
        let Ok(rd) = std::fs::read_dir(lib) else { continue };
        let mut manifests: Vec<_> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                let n = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                n.starts_with("appmanifest_") && n.ends_with(".acf")
            })
            .collect();
        manifests.sort();
        for m in manifests {
            let Ok(text) = std::fs::read_to_string(&m) else { continue };
            let vdf = parse_vdf(&text);
            let Some(app) = vdf.get("AppState") else { continue };
            let (Some(id), Some(name)) = (app.str("appid"), app.str("name")) else { continue };
            let installdir = app.str("installdir").unwrap_or(name);
            // StateFlags bit 4 = fully installed. Missing flags: assume installed.
            let installed = app.str("StateFlags").and_then(|f| f.parse::<u32>().ok()).is_none_or(|f| f & 4 != 0);
            if !installed || steam_is_tool(id, name) || !seen.insert(id.to_string()) {
                continue;
            }
            out.push(StoreGame {
                source: "steam",
                store_id: id.to_string(),
                name: name.trim().to_string(),
                install_dir: lib.join("common").join(installdir),
                exec_path: None,
                launch_args: String::new(),
                working_dir: None,
                art: librarycache.map(|c| steam_cached_art(c, id)).unwrap_or_default(),
            });
        }
    }
    out
}

/// Find Steam's cached library artwork. Older clients store `<id>_library_600x900.jpg`
/// flat; newer ones use `<id>/library_600x900.jpg`, sometimes one hashed folder deeper.
pub fn steam_cached_art(cache: &Path, app_id: &str) -> LocalArt {
    let find = |flat: &str, nested: &[&str]| -> Option<PathBuf> {
        let p = cache.join(format!("{app_id}_{flat}"));
        if p.is_file() {
            return Some(p);
        }
        let dir = cache.join(app_id);
        for name in nested {
            if dir.join(name).is_file() {
                return Some(dir.join(name));
            }
        }
        for sub in std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
            for name in nested {
                if sub.join(name).is_file() {
                    return Some(sub.join(name));
                }
            }
        }
        None
    };
    LocalArt {
        cover: find("library_600x900.jpg", &["library_600x900.jpg", "library_capsule.jpg"]),
        hero: find("library_hero.jpg", &["library_hero.jpg"]),
        logo: find("logo.png", &["logo.png"]),
    }
}

/// Steam's public CDN artwork, used when there's no local cache and no SteamGridDB key.
pub fn steam_cdn_art(app_id: &str) -> (String, String, String) {
    let base = format!("https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/{app_id}");
    (format!("{base}/library_600x900.jpg"), format!("{base}/library_hero.jpg"), format!("{base}/logo.png"))
}

// ------------------------------------------------------------------ GOG

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GogInfo {
    game_id: String,
    #[serde(default)]
    root_game_id: Option<String>,
    name: String,
    #[serde(default)]
    play_tasks: Vec<GogTask>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GogTask {
    #[serde(default)]
    is_primary: bool,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    arguments: Option<String>,
    #[serde(default)]
    working_dir: Option<String>,
    #[serde(default)]
    category: Option<String>,
    #[serde(rename = "type", default)]
    kind: Option<String>,
}

/// Read the `goggame-*.info` directly inside `dir`, ignoring DLC manifests.
fn gog_info_in(dir: &Path) -> Option<GogInfo> {
    let mut infos: Vec<GogInfo> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let n = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            n.starts_with("goggame-") && n.ends_with(".info")
        })
        .filter_map(|p| std::fs::read(&p).ok())
        // Some files carry a UTF-8 BOM.
        .filter_map(|b| serde_json::from_slice::<GogInfo>(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&b)).ok())
        .collect();
    // The base game is the one whose rootGameId is itself (or unset); DLC point elsewhere.
    infos.sort_by_key(|i| i.root_game_id.as_ref().is_some_and(|r| r != &i.game_id));
    infos.into_iter().next().filter(|i| i.root_game_id.as_ref().is_none_or(|r| r == &i.game_id))
}

/// GOG games under `candidates`. Each candidate may be an install folder, a
/// `.app` bundle, or a parent folder whose children are installs.
pub fn scan_gog(candidates: &[PathBuf]) -> Vec<StoreGame> {
    /// Add the install at `install` if it has a GOG manifest; true when it did.
    fn visit(out: &mut Vec<StoreGame>, install: &Path) -> bool {
        let is_app = install.extension().is_some_and(|e| e == "app");
        let info_dir = if is_app { install.join("Contents/Resources") } else { install.to_path_buf() };
        let Some(info) = gog_info_in(&info_dir) else { return false };
        if out.iter().any(|g| g.store_id == info.game_id) {
            return true;
        }
        let task = info
            .play_tasks
            .iter()
            .filter(|t| t.kind.as_deref().is_none_or(|k| k == "FileTask") && t.category.as_deref().is_none_or(|c| c == "game"))
            .max_by_key(|t| t.is_primary);
        let (exec, args, cwd) = if is_app {
            (Some(install.to_path_buf()), String::new(), None)
        } else {
            let exe = task.and_then(|t| t.path.as_deref()).map(|p| install.join(p.replace('\\', std::path::MAIN_SEPARATOR_STR)));
            let cwd = task.and_then(|t| t.working_dir.as_deref()).filter(|w| !w.is_empty()).map(|w| install.join(w.replace('\\', std::path::MAIN_SEPARATOR_STR)));
            (exe, task.and_then(|t| t.arguments.clone()).unwrap_or_default(), cwd)
        };
        out.push(StoreGame {
            source: "gog",
            store_id: info.game_id,
            name: info.name.trim().to_string(),
            install_dir: install.to_path_buf(),
            exec_path: exec,
            launch_args: args,
            working_dir: cwd,
            art: LocalArt::default(),
        });
        true
    }
    let mut out: Vec<StoreGame> = Vec::new();
    for c in candidates.iter().filter(|c| c.is_dir()) {
        if !visit(&mut out, c) {
            for child in std::fs::read_dir(c).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
                visit(&mut out, &child);
            }
        }
    }
    out
}

// ------------------------------------------------------------------ Epic

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct EpicItem {
    display_name: String,
    app_name: String,
    #[serde(default)]
    install_location: String,
    #[serde(default)]
    launch_executable: String,
    #[serde(default)]
    launch_command: String,
    #[serde(default)]
    main_game_app_name: Option<String>,
    #[serde(default)]
    app_categories: Vec<String>,
    #[serde(default, rename = "bIsIncompleteInstall")]
    incomplete: bool,
    #[serde(default, rename = "bIsApplication")]
    is_application: Option<bool>,
}

/// Installed games from the Epic Games Launcher's `Manifests` folder.
pub fn scan_epic(manifests: &Path) -> Vec<StoreGame> {
    let mut files: Vec<_> = std::fs::read_dir(manifests)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "item"))
        .collect();
    files.sort();
    let mut out: Vec<StoreGame> = Vec::new();
    for f in files {
        let Some(item) = std::fs::read(&f).ok().and_then(|b| serde_json::from_slice::<EpicItem>(&b).ok()) else { continue };
        let is_dlc = item.main_game_app_name.as_ref().is_some_and(|m| m != &item.app_name);
        let is_game = item.app_categories.is_empty() || item.app_categories.iter().any(|c| c == "games");
        if item.incomplete || is_dlc || !is_game || item.is_application == Some(false) || out.iter().any(|g| g.store_id == item.app_name) {
            continue;
        }
        let install = PathBuf::from(&item.install_location);
        let exe = Some(item.launch_executable.trim()).filter(|e| !e.is_empty()).map(|e| install.join(e.replace('\\', std::path::MAIN_SEPARATOR_STR)));
        out.push(StoreGame {
            source: "epic",
            store_id: item.app_name,
            name: item.display_name.trim().to_string(),
            install_dir: install,
            exec_path: exe,
            launch_args: item.launch_command.trim().to_string(),
            working_dir: None,
            art: LocalArt::default(),
        });
    }
    out
}

pub fn epic_launch_url(app_name: &str) -> String {
    format!("com.epicgames.launcher://apps/{app_name}?action=launch&silent=true")
}

// ------------------------------------------------------------------ default locations

pub struct Roots {
    pub steam_root: Option<PathBuf>,
    pub steam: Vec<PathBuf>,
    pub steam_cache: Option<PathBuf>,
    pub gog: Vec<PathBuf>,
    pub epic: Option<PathBuf>,
}

pub fn default_roots() -> Roots {
    #[cfg(windows)]
    let (steam_root, gog, epic) = {
        let pf86 = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into());
        let program_data = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
        let mut gog = win::gog_paths();
        gog.extend([PathBuf::from(r"C:\GOG Games"), PathBuf::from(&pf86).join(r"GOG Galaxy\Games")]);
        (
            win::steam_path().or_else(|| Some(PathBuf::from(&pf86).join("Steam"))),
            gog,
            Some(PathBuf::from(program_data).join(r"Epic\EpicGamesLauncher\Data\Manifests")),
        )
    };
    #[cfg(target_os = "macos")]
    let (steam_root, gog, epic) = {
        let home = dirs::home_dir().unwrap_or_default();
        (
            Some(home.join("Library/Application Support/Steam")),
            vec![PathBuf::from("/Applications"), home.join("Applications"), PathBuf::from("/Applications/GOG Games")],
            Some(home.join("Library/Application Support/Epic/EpicGamesLauncher/Data/Manifests")),
        )
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let (steam_root, gog, epic): (Option<PathBuf>, Vec<PathBuf>, Option<PathBuf>) = (None, vec![], None);
    let steam = steam_root.as_deref().map(steam_libraries).unwrap_or_default();
    Roots {
        steam_root: steam_root.clone(),
        steam_cache: steam_root.map(|r| r.join("appcache/librarycache")).filter(|p| p.is_dir()),
        steam,
        gog,
        epic,
    }
}

#[cfg(windows)]
mod win {
    use std::path::PathBuf;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;

    pub fn steam_path() -> Option<PathBuf> {
        let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Valve\Steam").ok()?;
        let p: String = key.get_value("SteamPath").ok()?;
        Some(PathBuf::from(p))
    }

    /// Install folders Galaxy records under HKLM\…\GOG.com\Games\<id>.
    pub fn gog_paths() -> Vec<PathBuf> {
        let mut out = Vec::new();
        for base in [r"SOFTWARE\WOW6432Node\GOG.com\Games", r"SOFTWARE\GOG.com\Games"] {
            let Ok(games) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(base) else { continue };
            for id in games.enum_keys().flatten() {
                if let Ok(k) = games.open_subkey(&id) {
                    if let Ok(p) = k.get_value::<String, _>("path") {
                        out.push(PathBuf::from(p));
                    }
                }
            }
        }
        out
    }
}

pub fn scan_all(roots: &Roots) -> Vec<StoreGame> {
    let mut all = scan_steam(&roots.steam, roots.steam_cache.as_deref());
    all.extend(scan_gog(&roots.gog));
    if let Some(e) = &roots.epic {
        all.extend(scan_epic(e));
    }
    all
}

// ------------------------------------------------------------------ merge into the library

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanReport {
    pub found: usize,
    pub added: Vec<Game>,
    /// Already in the library; only empty fields were filled in.
    pub matched: usize,
    /// The user removed these before, so they stay out.
    pub ignored: usize,
    pub steam: usize,
    pub gog: usize,
    pub epic: usize,
}

fn norm(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn path_str(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// Find an existing game for a store entry: same store id, then (for Steam) a
/// manually added game with the same App ID, then an executable inside the
/// install folder, then the same name.
fn find_existing(conn: &Connection, g: &StoreGame, library: &[Game]) -> AppResult<Option<String>> {
    let by_store: Option<String> = conn
        .query_row("SELECT id FROM games WHERE source = ?1 AND store_id = ?2", params![g.source, g.store_id], |r| r.get(0))
        .optional()?;
    if by_store.is_some() {
        return Ok(by_store);
    }
    let key = norm(&g.name);
    Ok(library
        .iter()
        .find(|x| g.source == "steam" && x.steam_app_id.as_deref() == Some(&g.store_id))
        .or_else(|| library.iter().find(|x| x.exec_path.as_deref().is_some_and(|e| !g.install_dir.as_os_str().is_empty() && Path::new(e).starts_with(&g.install_dir))))
        .or_else(|| library.iter().find(|x| norm(&x.name) == key))
        .map(|x| x.id.clone()))
}

/// Merge scanned games into the library. Existing games keep every value the user
/// set; only empty fields are filled. Games the user removed are not re-added.
pub fn import(conn: &Connection, found: &[StoreGame]) -> AppResult<ScanReport> {
    let mut rep = ScanReport { found: found.len(), ..Default::default() };
    let library = games::list(conn)?;
    for g in found {
        match g.source {
            "steam" => rep.steam += 1,
            "gog" => rep.gog += 1,
            _ => rep.epic += 1,
        }
        let ignored: bool = conn
            .query_row("SELECT 1 FROM scan_ignores WHERE source = ?1 AND store_id = ?2", params![g.source, g.store_id], |_| Ok(true))
            .optional()?
            .unwrap_or(false);
        if ignored {
            rep.ignored += 1;
            continue;
        }
        let exec = g.exec_path.as_deref().map(path_str);
        let cwd = g.working_dir.as_deref().map(path_str);
        let install = path_str(&g.install_dir);
        let steam_id = (g.source == "steam").then_some(g.store_id.as_str());
        if let Some(id) = find_existing(conn, g, &library)? {
            // Claim the store id only if this row has none and the source matches.
            conn.execute(
                "UPDATE games SET
                    store_id    = CASE WHEN store_id IS NULL AND source = ?2 THEN ?3 ELSE store_id END,
                    install_dir = COALESCE(install_dir, CASE WHEN source = ?2 THEN ?4 END),
                    exec_path   = COALESCE(exec_path, CASE WHEN source = ?2 THEN ?5 END),
                    steam_app_id = COALESCE(steam_app_id, ?6)
                 WHERE id = ?1",
                params![id, g.source, g.store_id, install, exec, steam_id],
            )?;
            rep.matched += 1;
            continue;
        }
        let id = uuid::Uuid::new_v4().to_string();
        let now = chrono::Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO games (id, name, source, exec_path, working_dir, launch_args, steam_app_id, store_id, install_dir, origin, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'scan', ?10, ?10)",
            params![id, g.name, g.source, exec, cwd, g.launch_args, steam_id, g.store_id, install, now],
        )?;
        rep.added.push(games::get(conn, &id)?);
    }
    Ok(rep)
}

pub fn ignored_count(conn: &Connection) -> AppResult<i64> {
    Ok(conn.query_row("SELECT count(*) FROM scan_ignores", [], |r| r.get(0))?)
}

pub fn clear_ignored(conn: &Connection) -> AppResult<()> {
    conn.execute("DELETE FROM scan_ignores", [])?;
    Ok(())
}

/// Copy locally cached artwork into the app's artwork folder, which the webview
/// may read through the asset protocol. Returns (cover, hero, logo) file paths.
pub fn stash_art(data_dir: &Path, game_id: &str, art: &LocalArt) -> (Option<String>, Option<String>, Option<String>) {
    let dir = data_dir.join("artwork").join(game_id);
    let copy = |src: &Option<PathBuf>, name: &str| -> Option<String> {
        let src = src.as_ref()?;
        std::fs::create_dir_all(&dir).ok()?;
        let ext = src.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_else(|| "jpg".into());
        let dest = dir.join(format!("{name}.{ext}"));
        std::fs::copy(src, &dest).ok()?;
        Some(path_str(&dest))
    };
    (copy(&art.cover, "cover"), copy(&art.hero, "hero"), copy(&art.logo, "logo"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn db() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        crate::db::migrate(&mut c).unwrap();
        c
    }

    fn acf(id: &str, name: &str, dir: &str, flags: u32) -> String {
        format!("\"AppState\"\n{{\n\t\"appid\"\t\t\"{id}\"\n\t\"Universe\"\t\t\"1\"\n\t\"name\"\t\t\"{name}\"\n\t\"StateFlags\"\t\t\"{flags}\"\n\t\"installdir\"\t\t\"{dir}\"\n\t\"UserConfig\"\n\t{{\n\t\t\"language\"\t\t\"english\"\n\t}}\n}}\n")
    }

    /// A Steam root with a second library on another "drive".
    fn mock_steam(root: &Path) -> PathBuf {
        let steam = root.join("Steam");
        let main = steam.join("steamapps");
        let extra = root.join("Drive D/SteamLibrary/steamapps");
        fs::create_dir_all(&main).unwrap();
        fs::create_dir_all(&extra).unwrap();
        let extra_root = extra.parent().unwrap().to_string_lossy().replace('\\', "\\\\");
        let main_root = steam.to_string_lossy().replace('\\', "\\\\");
        fs::write(
            main.join("libraryfolders.vdf"),
            format!(
                "\"libraryfolders\"\n{{\n\t\"contentstatsid\"\t\t\"-123\"\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{main_root}\"\n\t\t\"apps\"\n\t\t{{\n\t\t\t\"413150\"\t\t\"1\"\n\t\t}}\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{extra_root}\"\n\t}}\n}}\n"
            ),
        )
        .unwrap();
        fs::write(main.join("appmanifest_413150.acf"), acf("413150", "Stardew Valley", "Stardew Valley", 4)).unwrap();
        fs::write(main.join("appmanifest_228980.acf"), acf("228980", "Steamworks Common Redistributables", "Steamworks Shared", 4)).unwrap();
        fs::write(main.join("appmanifest_1145360.acf"), acf("1145360", "Hades", "Hades", 1026)).unwrap(); // updating: 2|1024 → not bit 4
        fs::write(extra.join("appmanifest_1091500.acf"), acf("1091500", "Cyberpunk 2077", "Cyberpunk 2077", 6)).unwrap();
        // Art: old flat layout for one game, new nested layout for the other.
        let cache = steam.join("appcache/librarycache");
        fs::create_dir_all(cache.join("1091500/a1b2c3")).unwrap();
        fs::write(cache.join("413150_library_600x900.jpg"), b"jpg").unwrap();
        fs::write(cache.join("1091500/a1b2c3/library_600x900.jpg"), b"jpg").unwrap();
        fs::write(cache.join("1091500/library_hero.jpg"), b"jpg").unwrap();
        steam
    }

    #[test]
    fn vdf_parses_nesting_escapes_and_comments() {
        let v = parse_vdf("// header\n\"Root\"\n{\n  \"path\" \"C:\\\\Games\\\\Steam\"\n  \"Quote\" \"say \\\"hi\\\"\"\n  \"Child\" { \"k\" \"v\" }\n}\n");
        let root = v.get("root").unwrap();
        assert_eq!(root.str("PATH"), Some(r"C:\Games\Steam"));
        assert_eq!(root.str("quote"), Some("say \"hi\""));
        assert_eq!(root.get("child").unwrap().str("k"), Some("v"));
        // Truncated input doesn't panic.
        let _ = parse_vdf("\"a\" { \"b\" ");
    }

    #[test]
    fn steam_libraries_and_manifests() {
        let tmp = tempfile::tempdir().unwrap();
        let steam = mock_steam(tmp.path());
        let libs = steam_libraries(&steam);
        assert_eq!(libs.len(), 2, "main + extra library, no duplicate of the main one");

        let games = scan_steam(&libs, Some(&steam.join("appcache/librarycache")));
        let names: Vec<_> = games.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["Stardew Valley", "Cyberpunk 2077"], "tools and half-installed apps are skipped");
        let sdv = &games[0];
        assert_eq!(sdv.store_id, "413150");
        assert!(sdv.install_dir.ends_with("steamapps/common/Stardew Valley"));
        assert!(sdv.art.cover.as_ref().unwrap().ends_with("413150_library_600x900.jpg"));
        let cp = &games[1];
        assert!(cp.art.cover.as_ref().unwrap().ends_with("a1b2c3/library_600x900.jpg"));
        assert!(cp.art.hero.is_some() && cp.art.logo.is_none());
    }

    #[test]
    fn steam_old_libraryfolders_format() {
        let tmp = tempfile::tempdir().unwrap();
        let steam = tmp.path().join("Steam");
        let other = tmp.path().join("Lib2");
        fs::create_dir_all(steam.join("steamapps")).unwrap();
        fs::create_dir_all(other.join("steamapps")).unwrap();
        let p = other.to_string_lossy().replace('\\', "\\\\");
        fs::write(steam.join("steamapps/libraryfolders.vdf"), format!("\"LibraryFolders\"\n{{\n\t\"TimeNextStatsReport\"\t\t\"1\"\n\t\"1\"\t\t\"{p}\"\n}}\n")).unwrap();
        assert_eq!(steam_libraries(&steam).len(), 2);
    }

    #[test]
    fn gog_info_windows_and_mac_bundles() {
        let tmp = tempfile::tempdir().unwrap();
        let games_dir = tmp.path().join("GOG Games");
        let witcher = games_dir.join("The Witcher 3");
        fs::create_dir_all(&witcher).unwrap();
        fs::write(
            witcher.join("goggame-1207664663.info"),
            "\u{feff}{\"gameId\":\"1207664663\",\"rootGameId\":\"1207664663\",\"name\":\"The Witcher 3: Wild Hunt\",\
             \"playTasks\":[{\"category\":\"tool\",\"isPrimary\":false,\"path\":\"redkit.exe\",\"type\":\"FileTask\"},\
             {\"category\":\"game\",\"isPrimary\":true,\"path\":\"bin\\\\x64\\\\witcher3.exe\",\"arguments\":\"-net\",\"workingDir\":\"bin\\\\x64\",\"type\":\"FileTask\"}]}",
        )
        .unwrap();
        // A DLC manifest in the same folder must not win.
        fs::write(witcher.join("goggame-1640424747.info"), "{\"gameId\":\"1640424747\",\"rootGameId\":\"1207664663\",\"name\":\"Blood and Wine\"}").unwrap();

        let apps = tmp.path().join("Applications");
        let bundle = apps.join("Return to Monkey Island.app/Contents/Resources");
        fs::create_dir_all(&bundle).unwrap();
        fs::write(bundle.join("goggame-1440384733.info"), "{\"gameId\":\"1440384733\",\"name\":\"Return to Monkey Island\",\"playTasks\":[]}").unwrap();
        fs::create_dir_all(apps.join("Safari.app/Contents/Resources")).unwrap();

        let games = scan_gog(&[games_dir, apps.clone(), tmp.path().join("missing")]);
        assert_eq!(games.len(), 2);
        let w = &games[0];
        assert_eq!((w.store_id.as_str(), w.name.as_str()), ("1207664663", "The Witcher 3: Wild Hunt"));
        let sep = std::path::MAIN_SEPARATOR;
        assert!(w.exec_path.as_ref().unwrap().to_string_lossy().ends_with(&format!("bin{sep}x64{sep}witcher3.exe")));
        assert_eq!(w.launch_args, "-net");
        let m = &games[1];
        assert_eq!(m.exec_path.as_deref(), Some(apps.join("Return to Monkey Island.app").as_path()));
    }

    #[test]
    fn epic_items_skip_dlc_engines_and_partial_installs() {
        let tmp = tempfile::tempdir().unwrap();
        let m = tmp.path().join("Manifests");
        fs::create_dir_all(&m).unwrap();
        let item = |file: &str, json: &str| fs::write(m.join(file), json).unwrap();
        item("A1.item", r#"{"FormatVersion":0,"DisplayName":"Hades","AppName":"Min","InstallLocation":"C:\\Epic\\Hades","LaunchExecutable":"x64\\Hades.exe","LaunchCommand":"","MainGameAppName":"Min","AppCategories":["public","games","applications"],"bIsIncompleteInstall":false}"#);
        item("B2.item", r#"{"DisplayName":"Unreal Engine","AppName":"UE_5.3","InstallLocation":"C:\\UE","LaunchExecutable":"Engine\\Binaries\\UE.exe","AppCategories":["engines"]}"#);
        item("C3.item", r#"{"DisplayName":"Some DLC","AppName":"Dlc1","MainGameAppName":"Min","InstallLocation":"C:\\Epic\\Hades","AppCategories":["addons","games"]}"#);
        item("D4.item", r#"{"DisplayName":"Half Done","AppName":"Half","InstallLocation":"C:\\Epic\\Half","AppCategories":["games"],"bIsIncompleteInstall":true}"#);
        item("E5.item", "not json");
        item("notes.txt", "ignored");
        let games = scan_epic(&m);
        assert_eq!(games.len(), 1);
        assert_eq!((games[0].store_id.as_str(), games[0].name.as_str()), ("Min", "Hades"));
        assert!(games[0].exec_path.as_ref().unwrap().to_string_lossy().ends_with("Hades.exe"));
        assert_eq!(epic_launch_url("Min"), "com.epicgames.launcher://apps/Min?action=launch&silent=true");
        assert!(scan_epic(&tmp.path().join("nope")).is_empty());
    }

    fn sg(source: &'static str, id: &str, name: &str, install: &str) -> StoreGame {
        StoreGame {
            source,
            store_id: id.into(),
            name: name.into(),
            install_dir: PathBuf::from(install),
            exec_path: None,
            launch_args: String::new(),
            working_dir: None,
            art: LocalArt::default(),
        }
    }

    #[test]
    fn import_dedupes_keeps_overrides_and_respects_removals() {
        let c = db();
        // A manually added Steam game with a custom name and the same App ID.
        let manual = games::add(&c, games::NewGame { name: "SDV (modded)".into(), source: "steam".into(), exec_path: None, bottle_id: None, steam_app_id: Some("413150".into()), cover_url: None }).unwrap();
        // A manual local game whose exe lives in the Epic install folder.
        let local = games::add(&c, games::NewGame { name: "My Hades".into(), source: "local".into(), exec_path: Some("/Epic/Hades/Hades.app".into()), bottle_id: None, steam_app_id: None, cover_url: None }).unwrap();

        let found = vec![
            sg("steam", "413150", "Stardew Valley", "/Steam/common/Stardew Valley"),
            sg("steam", "1091500", "Cyberpunk 2077", "/Steam/common/Cyberpunk 2077"),
            sg("epic", "Min", "Hades", "/Epic/Hades"),
            sg("gog", "1207664663", "The Witcher 3: Wild Hunt", "/GOG/Witcher3"),
        ];
        let rep = import(&c, &found).unwrap();
        assert_eq!((rep.added.len(), rep.matched, rep.ignored), (2, 2, 0));
        assert_eq!((rep.steam, rep.gog, rep.epic), (2, 1, 1));

        let sdv = games::get(&c, &manual.id).unwrap();
        assert_eq!(sdv.name, "SDV (modded)", "user's name kept");
        assert_eq!(sdv.store_id.as_deref(), Some("413150"));
        assert_eq!(sdv.install_dir.as_deref(), Some("/Steam/common/Stardew Valley"));
        let hades = games::get(&c, &local.id).unwrap();
        assert_eq!((hades.source.as_str(), hades.store_id.as_deref()), ("local", None), "different source: matched but not re-labelled");

        // Re-scan: nothing new.
        let again = import(&c, &found).unwrap();
        assert_eq!((again.added.len(), again.matched), (0, 4));
        assert_eq!(games::list(&c).unwrap().len(), 4);

        // Removing a scanned game keeps it out of later scans until reset.
        let cp = rep.added.iter().find(|g| g.name == "Cyberpunk 2077").unwrap();
        assert_eq!(cp.origin, "scan");
        games::delete(&c, &cp.id).unwrap();
        let third = import(&c, &found).unwrap();
        assert_eq!((third.added.len(), third.ignored), (0, 1));
        assert_eq!(ignored_count(&c).unwrap(), 1);
        clear_ignored(&c).unwrap();
        assert_eq!(import(&c, &found).unwrap().added.len(), 1);
    }

    /// Read-only scan of this machine's real store folders: `cargo test scan_this_machine -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn scan_this_machine() {
        let roots = default_roots();
        println!("steam libraries: {:?}\nsteam cache: {:?}\nepic: {:?}", roots.steam, roots.steam_cache, roots.epic);
        for g in scan_all(&roots) {
            println!("{:5} {:12} {} (cover cached: {})", g.source, g.store_id, g.name, g.art.cover.is_some());
        }
    }

    #[test]
    fn stash_art_copies_into_artwork_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("c.jpg");
        fs::write(&src, b"img").unwrap();
        let (cover, hero, _) = stash_art(tmp.path(), "g1", &LocalArt { cover: Some(src), hero: None, logo: None });
        assert!(cover.unwrap().ends_with("artwork/g1/cover.jpg".replace('/', std::path::MAIN_SEPARATOR_STR).as_str()));
        assert!(hero.is_none());
    }
}
