//! Wine-style bottles (CrossOver, Whisky, Porting Kit, plain Wine prefixes):
//! runner resolution, graphics-backend environment, path mapping and
//! discovery of installed Windows apps inside a bottle.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bottle {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub path: String,
    pub graphics_backend: Option<String>,
    /// Wine binary that will run this bottle, if one was found.
    pub runner: Option<String>,
    pub exists: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredApp {
    pub name: String,
    /// Host path to the .exe inside drive_c.
    pub exe_path: String,
    /// The same file as Wine sees it (C:\...).
    pub windows_path: String,
    pub size_bytes: u64,
}

fn from_row(r: &Row) -> rusqlite::Result<Bottle> {
    let kind: String = r.get(1)?;
    let path: String = r.get(3)?;
    let runner = find_runner(&kind, Path::new(&path)).map(|p| p.to_string_lossy().into_owned());
    Ok(Bottle {
        id: r.get(0)?,
        exists: Path::new(&path).join("drive_c").is_dir(),
        kind,
        name: r.get(2)?,
        path,
        graphics_backend: r.get(4)?,
        runner,
    })
}

pub fn list(conn: &Connection) -> AppResult<Vec<Bottle>> {
    let mut stmt = conn.prepare("SELECT id, kind, name, path, graphics_backend FROM bottles ORDER BY kind, name")?;
    let rows = stmt.query_map([], from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn get(conn: &Connection, id: &str) -> AppResult<Bottle> {
    conn.query_row("SELECT id, kind, name, path, graphics_backend FROM bottles WHERE id = ?1", [id], from_row)
        .optional()?
        .ok_or_else(|| AppError::Msg("Bottle not found — rescan in Settings → Wine & Paths".into()))
}

pub fn set_backend(conn: &Connection, id: &str, backend: Option<&str>) -> AppResult<Bottle> {
    if let Some(b) = backend {
        if !crate::games::BACKENDS.contains(&b) {
            return Err(AppError::Msg(format!("Unknown graphics backend '{b}'")));
        }
    }
    conn.execute("UPDATE bottles SET graphics_backend = ?2 WHERE id = ?1", params![id, backend])?;
    get(conn, id)
}

// ------------------------------------------------------------------ runners

fn first_file(cands: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    cands.into_iter().find(|p| p.is_file())
}

fn which(bin: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(bin)).find(|p| p.is_file())
}

/// Locate the wine binary that should run a bottle of this kind.
pub fn find_runner(kind: &str, prefix: &Path) -> Option<PathBuf> {
    let home = dirs::home_dir().unwrap_or_default();
    match kind {
        "crossover" => first_file([
            PathBuf::from("/Applications/CrossOver.app/Contents/SharedSupport/CrossOver/bin/wine"),
            home.join("Applications/CrossOver.app/Contents/SharedSupport/CrossOver/bin/wine"),
        ]),
        "whisky" => {
            let wine = home.join("Library/Application Support/com.isaacmarovitz.Whisky/Libraries/Wine/bin");
            first_file([wine.join("wine64"), wine.join("wine")])
        }
        "porting_kit" => {
            // prefix = <Wrapper>.app/Contents/SharedSupport/prefix
            let support = prefix.parent()?;
            first_file([
                support.join("wine/bin/wine64"),
                support.join("wine/bin/wine"),
                support.join("wswine.bundle/bin/wine64"),
                support.join("wswine.bundle/bin/wine"),
            ])
        }
        _ => which("wine64").or_else(|| which("wine")).or_else(|| {
            first_file([
                PathBuf::from("/opt/homebrew/bin/wine64"),
                PathBuf::from("/opt/homebrew/bin/wine"),
                PathBuf::from("/usr/local/bin/wine64"),
                PathBuf::from("/usr/local/bin/wine"),
                PathBuf::from("/Applications/Wine Stable.app/Contents/Resources/wine/bin/wine"),
                PathBuf::from("/Applications/Wine Devel.app/Contents/Resources/wine/bin/wine"),
            ])
        }),
    }
}

/// Program + leading args to run `exe` in this bottle (game args are appended by the caller).
pub fn command_for(b: &Bottle, exe: &str) -> AppResult<(PathBuf, Vec<String>)> {
    let runner = b
        .runner
        .as_ref()
        .map(PathBuf::from)
        .ok_or_else(|| AppError::Msg(format!("No Wine runner found for the {} bottle '{}'", b.kind, b.name)))?;
    let args = if b.kind == "crossover" {
        // CrossOver addresses bottles by name and manages WINEPREFIX itself.
        vec!["--bottle".into(), b.name.clone(), exe.into()]
    } else {
        vec![exe.into()]
    };
    Ok((runner, args))
}

/// Environment for a bottle + graphics backend. User env vars are layered on top by the caller.
pub fn env_for(b: &Bottle, backend: Option<&str>) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    if b.kind != "crossover" {
        env.insert("WINEPREFIX".into(), b.path.clone());
    }
    // Keep warnings/errors for the Crash Doctor, drop the noisy fixme channel.
    env.insert("WINEDEBUG".into(), "fixme-all".into());
    let overrides = match backend {
        Some("dxvk") => Some("dxgi,d3d9,d3d10core,d3d11=n,b"),
        Some("dxmt") => Some("dxgi,d3d10core,d3d11=n,b"),
        Some("wined3d") => Some("dxgi,d3d9,d3d10core,d3d11=b"),
        _ => None, // d3dmetal: GPTK-based Wine builds use it by default
    };
    if let Some(o) = overrides {
        if b.kind != "crossover" {
            env.insert("WINEDLLOVERRIDES".into(), o.into());
        }
    }
    if let (Some(bk), "crossover") = (backend, b.kind.as_str()) {
        // CrossOver 24+ reads its backend choice from this variable.
        env.insert("CX_GRAPHICS_BACKEND".into(), bk.into());
    }
    env
}

/// Map `C:\Games\Foo\foo.exe` (or a host path) to a host path inside the prefix.
pub fn to_host_path(prefix: &Path, p: &str) -> PathBuf {
    let bytes = p.as_bytes();
    if bytes.len() >= 3 && bytes[1] == b':' && (bytes[2] == b'\\' || bytes[2] == b'/') {
        let drive = (bytes[0] as char).to_ascii_lowercase();
        let rest = p[3..].replace('\\', "/");
        let root = if drive == 'c' { prefix.join("drive_c") } else { prefix.join("dosdevices").join(format!("{drive}:")) };
        root.join(rest)
    } else {
        PathBuf::from(p)
    }
}

/// Host path inside drive_c -> `C:\...`.
pub fn to_windows_path(prefix: &Path, host: &Path) -> Option<String> {
    let rel = host.strip_prefix(prefix.join("drive_c")).ok()?;
    Some(format!("C:\\{}", rel.to_string_lossy().replace('/', "\\")))
}

// ------------------------------------------------------------------ discovery

const SKIP_DIRS: &[&str] = &[
    "common files", "internet explorer", "windows nt", "windows media player", "windows mail", "windows photo viewer",
    "windows defender", "windows sidebar", "microsoft.net", "msbuild", "reference assemblies", "crossover", "wine",
    "uninstall information", "windowsapps", "modifiablewindowsapps",
];

const JUNK_EXE: &[&str] = &[
    "unins", "uninst", "setup", "install", "vcredist", "vc_redist", "dxsetup", "dotnet", "crashreport", "crashhandler",
    "crashpad", "unitycrash", "errorreport", "bugreport", "update", "patch", "redist", "helper", "cefprocess",
    "webhelper", "easyanticheat", "be_service", "steamservice", "ue4prereq", "physx", "oalinst", "directx",
];

fn is_junk(exe_name: &str) -> bool {
    let n = exe_name.to_ascii_lowercase();
    JUNK_EXE.iter().any(|j| n.contains(j))
}

fn collect_exes(dir: &Path, depth: u8, out: &mut Vec<(PathBuf, u64)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() && depth > 0 {
            collect_exes(&p, depth - 1, out);
        } else if ft.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            if !is_junk(&name) {
                out.push((p.clone(), e.metadata().map(|m| m.len()).unwrap_or(0)));
            }
        }
    }
}

fn normalize(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase()
}

/// Pick the most likely game executable in an install folder: name match first, then size.
fn best_exe(folder: &Path) -> Option<(PathBuf, u64)> {
    let mut exes = Vec::new();
    collect_exes(folder, 3, &mut exes);
    let want = normalize(&folder.file_name()?.to_string_lossy());
    exes.into_iter().max_by_key(|(p, size)| {
        let stem = normalize(&p.file_stem().unwrap_or_default().to_string_lossy());
        let name_score = if !want.is_empty() && (stem.contains(&want) || want.contains(&stem)) { 2 } else { 0 };
        // Prefer shallower paths a little (game.exe over bin/tools/thing.exe).
        let depth = p.strip_prefix(folder).map(|r| r.components().count()).unwrap_or(9) as i64;
        (name_score, -depth.min(3), *size)
    })
}

/// Find installed Windows programs inside a prefix (Program Files, GOG, Steam libraries…).
pub fn discover_apps(prefix: &Path) -> Vec<DiscoveredApp> {
    let c = prefix.join("drive_c");
    let mut roots: Vec<PathBuf> = ["Program Files", "Program Files (x86)", "GOG Games", "Games"].iter().map(|r| c.join(r)).collect();
    for pf in ["Program Files (x86)", "Program Files"] {
        roots.push(c.join(pf).join("Steam/steamapps/common"));
    }

    let mut out = Vec::new();
    for root in roots {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        for e in rd.flatten() {
            let folder = e.path();
            if !folder.is_dir() {
                continue;
            }
            let name = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let lower = name.to_ascii_lowercase();
            if SKIP_DIRS.contains(&lower.as_str()) || lower == "steam" || lower.starts_with("microsoft") || lower.starts_with("windows") {
                continue;
            }
            if let Some((exe, size)) = best_exe(&folder) {
                let windows_path = to_windows_path(prefix, &exe).unwrap_or_default();
                out.push(DiscoveredApp { name, exe_path: exe.to_string_lossy().into_owned(), windows_path, size_bytes: size });
            }
        }
    }
    out.sort_by_key(|a| a.name.to_ascii_lowercase());
    out.dedup_by(|a, b| a.exe_path == b.exe_path);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bottle(kind: &str) -> Bottle {
        Bottle { id: "b".into(), kind: kind.into(), name: "Steam".into(), path: "/p".into(), graphics_backend: None, runner: Some("/w".into()), exists: true }
    }

    // Wine prefixes only exist on macOS and Linux, and `d:` is a drive on Windows.
    #[cfg(unix)]
    #[test]
    fn path_mapping_round_trips() {
        let prefix = Path::new("/bottles/x");
        let host = to_host_path(prefix, r"C:\Games\Foo\foo.exe");
        assert_eq!(host, PathBuf::from("/bottles/x/drive_c/Games/Foo/foo.exe"));
        assert_eq!(to_windows_path(prefix, &host).unwrap(), r"C:\Games\Foo\foo.exe");
        assert_eq!(to_host_path(prefix, "/abs/x.exe"), PathBuf::from("/abs/x.exe"));
        assert_eq!(to_host_path(prefix, r"D:\a"), PathBuf::from("/bottles/x/dosdevices/d:/a"));
    }

    #[test]
    fn env_and_command_per_kind() {
        let w = env_for(&bottle("whisky"), Some("dxvk"));
        assert_eq!(w.get("WINEPREFIX").unwrap(), "/p");
        assert!(w.get("WINEDLLOVERRIDES").unwrap().contains("d3d11=n,b"));
        let cx = env_for(&bottle("crossover"), Some("dxmt"));
        assert!(!cx.contains_key("WINEPREFIX"));
        assert_eq!(cx.get("CX_GRAPHICS_BACKEND").unwrap(), "dxmt");
        let (_, args) = command_for(&bottle("crossover"), r"C:\g.exe").unwrap();
        assert_eq!(args, vec!["--bottle", "Steam", r"C:\g.exe"]);
        let mut none = bottle("wine");
        none.runner = None;
        assert!(command_for(&none, "x").is_err());
    }

    #[test]
    fn discovers_games_and_skips_junk() {
        let tmp = std::env::temp_dir().join(format!("gc-test-{}", uuid::Uuid::new_v4()));
        let game = tmp.join("drive_c/Program Files/Hollow Knight");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("hollow_knight.exe"), b"x").unwrap();
        std::fs::write(game.join("unins000.exe"), vec![0u8; 5000]).unwrap();
        let steam = tmp.join("drive_c/Program Files (x86)/Steam/steamapps/common/Celeste");
        std::fs::create_dir_all(&steam).unwrap();
        std::fs::write(steam.join("Celeste.exe"), b"x").unwrap();
        std::fs::create_dir_all(tmp.join("drive_c/Program Files/Common Files/x")).unwrap();
        std::fs::write(tmp.join("drive_c/Program Files/Common Files/x/a.exe"), b"x").unwrap();

        let apps = discover_apps(&tmp);
        let names: Vec<_> = apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, vec!["Celeste", "Hollow Knight"]);
        assert!(apps[1].exe_path.ends_with("hollow_knight.exe"));
        assert_eq!(apps[1].windows_path, r"C:\Program Files\Hollow Knight\hollow_knight.exe");
        std::fs::remove_dir_all(&tmp).unwrap();
    }
}
