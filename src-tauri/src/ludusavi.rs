//! Ludusavi manifest support: download, compact index, game lookup, and
//! placeholder/glob resolution of save locations.
//!
//! Manifest format: https://github.com/mtkennerly/ludusavi-manifest
//! The YAML is large, so after each download we parse it once and keep a
//! compact JSON index (only the fields we use) that loads quickly.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

pub const MANIFEST_URL: &str = "https://raw.githubusercontent.com/mtkennerly/ludusavi-manifest/master/data/manifest.yaml";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct When {
    pub os: Option<String>,
    pub store: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FileRule {
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub when: Vec<When>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SteamInfo {
    pub id: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Entry {
    #[serde(default)]
    pub files: HashMap<String, FileRule>,
    #[serde(default, rename = "installDir")]
    pub install_dir: HashMap<String, serde_json::Value>,
    #[serde(default)]
    pub steam: SteamInfo,
}

/// Raw YAML shape (only the keys we read; everything else is ignored).
#[derive(Deserialize)]
struct RawEntry {
    #[serde(default)]
    files: HashMap<String, RawRule>,
    #[serde(default, rename = "installDir")]
    install_dir: HashMap<String, serde_yaml::Value>,
    #[serde(default)]
    steam: Option<SteamInfo>,
}

#[derive(Deserialize, Default)]
struct RawRule {
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    when: Vec<When>,
}

pub type Manifest = HashMap<String, Entry>;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestStatus {
    pub downloaded_at: Option<String>,
    pub game_count: usize,
    pub etag: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub kind: String, // save | config
    pub path: String,
    pub template: String,
    pub exists: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detection {
    pub manifest_name: Option<String>,
    pub suggestions: Vec<Suggestion>,
    /// Templates we couldn't resolve (e.g. need an install folder we don't know).
    pub unresolved: Vec<String>,
}

static CACHE: Mutex<Option<Arc<Manifest>>> = Mutex::new(None);

fn dir(data_dir: &Path) -> PathBuf {
    data_dir.join("ludusavi")
}

pub fn status(data_dir: &Path) -> ManifestStatus {
    std::fs::read(dir(data_dir).join("status.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(ManifestStatus { downloaded_at: None, game_count: 0, etag: None })
}

/// Parse manifest YAML into the compact index.
pub fn parse_yaml(yaml: &[u8]) -> AppResult<Manifest> {
    let raw: HashMap<String, RawEntry> =
        serde_yaml::from_slice(yaml).map_err(|e| AppError::Msg(format!("Ludusavi manifest didn't parse: {e}")))?;
    Ok(raw
        .into_iter()
        .filter(|(_, e)| !e.files.is_empty())
        .map(|(name, e)| {
            let entry = Entry {
                files: e.files.into_iter().map(|(k, r)| (k, FileRule { tags: r.tags, when: r.when })).collect(),
                install_dir: e.install_dir.into_keys().map(|k| (k, serde_json::Value::Null)).collect(),
                steam: e.steam.unwrap_or_default(),
            };
            (name, entry)
        })
        .collect())
}

/// Download (if changed) and rebuild the index. Returns the new status.
pub async fn update(data_dir: &Path) -> AppResult<ManifestStatus> {
    let d = dir(data_dir);
    std::fs::create_dir_all(&d)?;
    let prev = status(data_dir);
    let client = reqwest::Client::builder()
        .user_agent(concat!("GamesCloud/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| AppError::Msg(e.to_string()))?;
    let mut req = client.get(MANIFEST_URL);
    if let (Some(etag), true) = (&prev.etag, d.join("index.json").exists()) {
        req = req.header(reqwest::header::IF_NONE_MATCH, etag);
    }
    let res = req.send().await.map_err(|e| AppError::Msg(format!("Couldn't download the Ludusavi manifest: {e}")))?;
    if res.status() == reqwest::StatusCode::NOT_MODIFIED {
        let mut s = prev;
        s.downloaded_at = Some(chrono::Utc::now().to_rfc3339());
        std::fs::write(d.join("status.json"), serde_json::to_vec(&s)?)?;
        return Ok(s);
    }
    if !res.status().is_success() {
        return Err(AppError::Msg(format!("Ludusavi manifest download failed: HTTP {}", res.status())));
    }
    let etag = res.headers().get(reqwest::header::ETAG).and_then(|v| v.to_str().ok()).map(String::from);
    let bytes = res.bytes().await.map_err(|e| AppError::Msg(format!("Download interrupted: {e}")))?;
    let d2 = d.clone();
    let manifest = tauri::async_runtime::spawn_blocking(move || -> AppResult<Manifest> {
        let m = parse_yaml(&bytes)?;
        let tmp = d2.join("index.json.partial");
        std::fs::write(&tmp, serde_json::to_vec(&m)?)?;
        std::fs::rename(tmp, d2.join("index.json"))?;
        Ok(m)
    })
    .await
    .map_err(|e| AppError::Msg(e.to_string()))??;

    let s = ManifestStatus { downloaded_at: Some(chrono::Utc::now().to_rfc3339()), game_count: manifest.len(), etag };
    std::fs::write(d.join("status.json"), serde_json::to_vec(&s)?)?;
    *CACHE.lock().unwrap() = Some(Arc::new(manifest));
    Ok(s)
}

pub fn load(data_dir: &Path) -> AppResult<Arc<Manifest>> {
    if let Some(m) = CACHE.lock().unwrap().as_ref() {
        return Ok(m.clone());
    }
    let path = dir(data_dir).join("index.json");
    let bytes = std::fs::read(&path)
        .map_err(|_| AppError::Msg("Download the Ludusavi manifest first (Settings → Wine & Paths)".into()))?;
    let m: Arc<Manifest> = Arc::new(serde_json::from_slice(&bytes)?);
    *CACHE.lock().unwrap() = Some(m.clone());
    Ok(m)
}

fn normalize(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Find a game by Steam App ID, then exact name, then normalized name.
pub fn find<'a>(m: &'a Manifest, name: &str, steam_id: Option<&str>) -> Option<(&'a String, &'a Entry)> {
    if let Some(id) = steam_id.and_then(|s| s.parse::<u64>().ok()) {
        if let Some(hit) = m.iter().find(|(_, e)| e.steam.id == Some(id)) {
            return Some(hit);
        }
    }
    if let Some(hit) = m.get_key_value(name) {
        return Some(hit);
    }
    let want = normalize(name);
    m.iter().find(|(k, _)| normalize(k) == want)
}

// ------------------------------------------------------------------ resolution

/// Everything needed to turn `<placeholders>` into real paths.
#[derive(Debug, Clone)]
pub struct Context {
    /// Ludusavi OS name the game runs as: `windows`, `mac` or `linux`.
    pub os: &'static str,
    /// Store filter for `when` clauses (`steam`, `gog`), if known.
    pub store: Option<&'static str>,
    pub home: PathBuf,
    pub user_name: String,
    /// Windows-style roots; for Wine games these point inside the prefix.
    pub win_app_data: PathBuf,
    pub win_local_app_data: PathBuf,
    pub win_local_app_data_low: PathBuf,
    pub win_documents: PathBuf,
    pub win_public: PathBuf,
    pub win_program_data: PathBuf,
    pub win_dir: PathBuf,
    pub xdg_data: PathBuf,
    pub xdg_config: PathBuf,
    /// Game install folder (`<base>`), if known.
    pub base: Option<PathBuf>,
}

impl Context {
    /// Native game on this machine.
    pub fn native(store: Option<&'static str>, base: Option<PathBuf>) -> Self {
        let home = dirs::home_dir().unwrap_or_default();
        let user_name = home.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let (os, xdg_data, xdg_config) = if cfg!(target_os = "macos") {
            ("mac", home.join("Library/Application Support"), home.join("Library/Preferences"))
        } else if cfg!(windows) {
            ("windows", home.join(".local/share"), home.join(".config"))
        } else {
            ("linux", home.join(".local/share"), home.join(".config"))
        };
        let app_data = dirs::config_dir().unwrap_or_else(|| home.join("AppData/Roaming"));
        let local = dirs::data_local_dir().unwrap_or_else(|| home.join("AppData/Local"));
        Self {
            os,
            store,
            user_name,
            win_app_data: app_data,
            win_local_app_data_low: home.join("AppData/LocalLow"),
            win_local_app_data: local,
            win_documents: dirs::document_dir().unwrap_or_else(|| home.join("Documents")),
            win_public: PathBuf::from(std::env::var("PUBLIC").unwrap_or_else(|_| r"C:\Users\Public".into())),
            win_program_data: PathBuf::from(std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into())),
            win_dir: PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into())),
            xdg_data,
            xdg_config,
            home,
            base,
        }
    }

    /// Windows game inside a Wine prefix: Windows placeholders map into drive_c.
    pub fn wine(prefix: &Path, store: Option<&'static str>, base: Option<PathBuf>) -> Self {
        let c = prefix.join("drive_c");
        let user_name = std::fs::read_dir(c.join("users"))
            .ok()
            .and_then(|rd| {
                rd.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .find(|n| !n.eq_ignore_ascii_case("public") && !n.starts_with('.'))
            })
            .unwrap_or_else(|| "crossover".into());
        let home = c.join("users").join(&user_name);
        Self {
            os: "windows",
            store,
            win_app_data: home.join("AppData/Roaming"),
            win_local_app_data: home.join("AppData/Local"),
            win_local_app_data_low: home.join("AppData/LocalLow"),
            win_documents: home.join("Documents"),
            win_public: c.join("users/Public"),
            win_program_data: c.join("ProgramData"),
            win_dir: c.join("windows"),
            xdg_data: home.join(".local/share"),
            xdg_config: home.join(".config"),
            user_name,
            home,
            base,
        }
    }
}

fn rule_applies(rule: &FileRule, ctx: &Context) -> bool {
    rule.when.is_empty()
        || rule.when.iter().any(|w| {
            w.os.as_deref().is_none_or(|os| os == ctx.os)
                && match (w.store.as_deref(), ctx.store) {
                    (Some(want), Some(have)) => want == have,
                    _ => true,
                }
        })
}

fn esc(p: &Path) -> String {
    glob::Pattern::escape(&p.to_string_lossy().replace('\\', "/"))
}

/// Ludusavi's `<root>`: the store's own folder. For Steam that is above `steamapps/common`.
fn store_root(base: &Path) -> Option<&Path> {
    let parent = base.parent()?;
    let named = |p: &Path, n: &str| p.file_name().is_some_and(|f| f.eq_ignore_ascii_case(n));
    match parent.parent() {
        Some(apps) if named(parent, "common") && named(apps, "steamapps") => apps.parent(),
        _ => Some(parent),
    }
}

/// Substitute placeholders. None if the template needs something we don't know.
fn substitute(template: &str, ctx: &Context, game_folder: Option<&str>) -> Option<String> {
    let mut s = template.to_string();
    let base = ctx.base.as_ref();
    let pairs: [(&str, Option<String>); 17] = [
        ("<base>", base.map(|b| esc(b))),
        ("<root>", base.and_then(|b| store_root(b)).map(esc)),
        ("<game>", base.and_then(|b| b.file_name()).map(|n| glob::Pattern::escape(&n.to_string_lossy())).or_else(|| game_folder.map(glob::Pattern::escape))),
        ("<home>", Some(esc(&ctx.home))),
        ("<storeUserId>", Some("*".into())),
        ("<storeGameId>", Some("*".into())),
        ("<osUserName>", Some(glob::Pattern::escape(&ctx.user_name))),
        ("<winAppData>", Some(esc(&ctx.win_app_data))),
        ("<winLocalAppDataLow>", Some(esc(&ctx.win_local_app_data_low))),
        ("<winLocalAppData>", Some(esc(&ctx.win_local_app_data))),
        ("<winDocuments>", Some(esc(&ctx.win_documents))),
        ("<winPublic>", Some(esc(&ctx.win_public))),
        ("<winProgramData>", Some(esc(&ctx.win_program_data))),
        ("<winDir>", Some(esc(&ctx.win_dir))),
        ("<xdgData>", Some(esc(&ctx.xdg_data))),
        ("<xdgConfig>", Some(esc(&ctx.xdg_config))),
        ("<regHkcu>", None),
    ];
    for (ph, val) in pairs {
        if s.contains(ph) {
            s = s.replace(ph, val.as_deref()?);
        }
    }
    if s.contains('<') && s.contains('>') {
        return None; // unknown placeholder
    }
    Some(s)
}

/// Resolve an entry's file rules to concrete paths for this context.
pub fn resolve(entry: &Entry, ctx: &Context) -> (Vec<Suggestion>, Vec<String>) {
    let game_folder = entry.install_dir.keys().next().map(String::as_str);
    let mut out: Vec<Suggestion> = Vec::new();
    let mut unresolved = Vec::new();
    let mut templates: Vec<_> = entry.files.iter().filter(|(_, r)| rule_applies(r, ctx)).collect();
    templates.sort_by(|a, b| a.0.cmp(b.0));

    for (template, rule) in templates {
        let kind = if rule.tags.iter().any(|t| t == "config") && !rule.tags.iter().any(|t| t == "save") { "config" } else { "save" };
        let Some(pattern) = substitute(template, ctx, game_folder) else {
            unresolved.push(template.clone());
            continue;
        };
        let matches: Vec<PathBuf> = glob::glob_with(&pattern, glob::MatchOptions { case_sensitive: !cfg!(windows) && ctx.os != "windows", ..Default::default() })
            .map(|it| it.flatten().collect())
            .unwrap_or_default();
        if matches.is_empty() {
            if !pattern.contains(['*', '?', '[']) {
                out.push(Suggestion { kind: kind.into(), path: pattern.clone(), template: template.clone(), exists: false });
            }
        } else {
            for m in matches.into_iter().take(20) {
                out.push(Suggestion { kind: kind.into(), path: m.to_string_lossy().into_owned(), template: template.clone(), exists: true });
            }
        }
    }
    // Drop paths nested inside another suggested path of the same kind.
    out.sort_by_key(|s| s.path.len());
    let mut kept: Vec<Suggestion> = Vec::new();
    for s in out {
        let nested = kept.iter().any(|k| k.kind == s.kind && Path::new(&s.path).starts_with(&k.path) && k.path != s.path);
        if !nested && !kept.iter().any(|k| k.path == s.path) {
            kept.push(s);
        }
    }
    kept.sort_by(|a, b| b.exists.cmp(&a.exists).then(a.path.cmp(&b.path)));
    (kept, unresolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    const YAML: &str = r#"
Stardew Valley:
  files:
    <winAppData>/StardewValley:
      tags: [save]
      when:
        - os: windows
    <xdgConfig>/StardewValley:
      tags: [save]
      when:
        - os: mac
        - os: linux
    <base>/settings.ini:
      tags: [config]
  installDir:
    Stardew Valley: {}
  steam:
    id: 413150
  registry:
    HKEY_CURRENT_USER/Software/Foo: {}
NoFiles:
  steam:
    id: 1
"#;

    #[test]
    fn parses_and_finds() {
        let m = parse_yaml(YAML.as_bytes()).unwrap();
        assert_eq!(m.len(), 1, "entries without files are dropped");
        assert_eq!(find(&m, "x", Some("413150")).unwrap().0, "Stardew Valley");
        assert_eq!(find(&m, "stardew valley", None).unwrap().0, "Stardew Valley");
        assert!(find(&m, "Hades", None).is_none());
    }

    #[test]
    fn root_is_the_store_folder() {
        assert_eq!(store_root(Path::new("/x/Steam/steamapps/common/Hades")), Some(Path::new("/x/Steam")));
        assert_eq!(store_root(Path::new("/x/GOG Games/Hades")), Some(Path::new("/x/GOG Games")));
    }

    #[test]
    fn resolves_inside_wine_prefix() {
        let m = parse_yaml(YAML.as_bytes()).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let save = tmp.path().join("drive_c/users/crossover/AppData/Roaming/StardewValley");
        std::fs::create_dir_all(&save).unwrap();
        std::fs::create_dir_all(tmp.path().join("drive_c/users/Public")).unwrap();

        let ctx = Context::wine(tmp.path(), Some("steam"), None);
        let (sugg, unresolved) = resolve(&m["Stardew Valley"], &ctx);
        assert_eq!(sugg.len(), 1);
        assert!(sugg[0].exists);
        assert_eq!(sugg[0].kind, "save");
        assert_eq!(PathBuf::from(&sugg[0].path), save);
        assert_eq!(unresolved, vec!["<base>/settings.ini"]);

        // With an install folder, the config resolves too (even if not created yet).
        let ctx = Context::wine(tmp.path(), None, Some(tmp.path().join("drive_c/Games/Stardew Valley")));
        let (sugg, _) = resolve(&m["Stardew Valley"], &ctx);
        assert!(sugg.iter().any(|s| s.kind == "config" && !s.exists && s.path.ends_with("settings.ini")));
    }
}
