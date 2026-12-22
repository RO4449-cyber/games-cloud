//! Crash context for the AI Crash Doctor and Support Bundles.
//!
//! [`collect_files`] gathers, within fixed size caps:
//! - the tail of the session's captured stdout/stderr
//! - macOS crash reports (`.ips` / `.crash`) written during the session
//! - Wine / CrossOver / Whisky / DXVK / D3DMetal logs next to the game or in the runner's log folder
//! - small config files (`.ini`, `.json`, `.cfg`) from the game's config and save folders
//!
//! Nothing here leaves the machine by itself: [`build_payload`] and [`write_bundle`]
//! run every byte through the [`Redactor`] first.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::error::{AppError, AppResult};
use crate::redact::{RedactionReport, Redactor};

// ------------------------------------------------------------------ limits

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Bytes kept from the end of the session log.
    pub session_log: usize,
    /// Bytes kept from the end of any other log or crash report.
    pub per_log: usize,
    /// Config files larger than this are listed but not read.
    pub config_max: u64,
    /// Bytes of all files together.
    pub total: usize,
    pub max_logs: usize,
    pub max_configs: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self { session_log: 64 * 1024, per_log: 32 * 1024, config_max: 64 * 1024, total: 256 * 1024, max_logs: 8, max_configs: 8 }
    }
}

const CONFIG_EXTS: &[&str] = &["ini", "json", "cfg"];
/// Config files whose names suggest credentials are never read.
const SECRET_NAMES: &[&str] = &["credential", "token", "auth", "password", "passwd", "secret", "account", "login", "license", "cookie", "session"];
/// Folders never searched for configs.
const SKIP_DIRS: &[&str] = &["node_modules", ".git", "__pycache__", "shadercache", "shader_cache", "cache", "logs", "crashdumps"];

// ------------------------------------------------------------------ types

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextFile {
    /// Stable within one collection, e.g. `config-1`. AI fixes refer to files by id.
    pub id: String,
    /// `session_log` | `crash_report` | `wine_log` | `config`
    pub kind: String,
    pub name: String,
    /// Absolute local path. Shown in the app; redacted in anything that leaves it.
    pub path: String,
    pub size_bytes: u64,
    pub included_bytes: usize,
    pub truncated: bool,
    /// Why a file was listed but not read.
    pub skipped: Option<String>,
    #[serde(skip)]
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    pub os: String,
    pub os_version: String,
    pub arch: String,
    pub gpu: Option<String>,
    pub runner: Option<String>,
    pub wine_version: Option<String>,
    pub graphics_backend: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub id: String,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub exit_code: Option<i64>,
    pub duration_seconds: Option<i64>,
    pub crashed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashContext {
    pub game_id: String,
    pub game_name: String,
    pub source: String,
    pub launch_args: String,
    /// Only the names: values can hold secrets and are rarely needed.
    pub env_keys: Vec<String>,
    pub session: SessionInfo,
    pub system: SystemInfo,
    pub files: Vec<ContextFile>,
}

/// Where to look. Built from the database by the command layer; tests build it by hand.
#[derive(Debug, Clone, Default)]
pub struct Sources {
    pub session_log: Option<PathBuf>,
    /// Folder of the game's executable (DXVK writes `<exe>_d3d11.log` there).
    pub exe_dir: Option<PathBuf>,
    pub exe_stem: Option<String>,
    /// Folders holding runner logs (Whisky, CrossOver) and crash reports.
    pub log_dirs: Vec<PathBuf>,
    pub crash_report_dirs: Vec<PathBuf>,
    /// Config/save folders, searched two levels deep for config files.
    pub config_dirs: Vec<PathBuf>,
    /// Logs and reports older than this are ignored.
    pub since: Option<SystemTime>,
}

// ------------------------------------------------------------------ reading

/// Decode bytes as text (UTF-8, or UTF-16 with a BOM). `None` for binary data.
fn decode(bytes: &[u8]) -> Option<String> {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let u: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return Some(String::from_utf16_lossy(&u));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let u: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        return Some(String::from_utf16_lossy(&u));
    }
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if bytes.iter().take(8192).any(|&b| b == 0) {
        return None;
    }
    Some(String::from_utf8_lossy(bytes).into_owned())
}

/// The last `max` bytes of a file, starting at a line boundary when cut.
pub fn read_tail(path: &Path, max: usize) -> std::io::Result<(String, bool)> {
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    let start = len.saturating_sub(max as u64);
    f.seek(SeekFrom::Start(start))?;
    let mut buf = Vec::with_capacity(max.min(len as usize));
    f.take(max as u64).read_to_end(&mut buf)?;
    let cut = start > 0;
    let mut text = decode(&buf).unwrap_or_default();
    if cut {
        if let Some(i) = text.find('\n') {
            text = text[i + 1..].to_string();
        }
    }
    Ok((text, cut))
}

/// The first `max` bytes of a file, ending at a line boundary when cut.
fn read_head(path: &Path, max: usize) -> std::io::Result<Option<(String, bool)>> {
    let f = std::fs::File::open(path)?;
    let mut buf = Vec::new();
    f.take(max as u64 + 1).read_to_end(&mut buf)?;
    let cut = buf.len() > max;
    buf.truncate(max);
    let Some(mut text) = decode(&buf) else { return Ok(None) };
    if cut {
        if let Some(i) = text.rfind('\n') {
            text.truncate(i + 1);
        }
    }
    Ok(Some((text, cut)))
}

fn modified(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn ext_of(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Files directly in `dir` matching `keep`, newest first, modified after `since`.
fn recent_files(dir: &Path, since: Option<SystemTime>, keep: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut v: Vec<(SystemTime, PathBuf)> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && keep(p))
        .filter_map(|p| modified(&p).map(|m| (m, p)))
        .filter(|(m, _)| since.is_none_or(|s| *m >= s))
        .collect();
    v.sort_by_key(|e| std::cmp::Reverse(e.0));
    v.into_iter().map(|(_, p)| p).collect()
}

fn is_secret_name(name: &str) -> bool {
    let n = name.to_lowercase();
    SECRET_NAMES.iter().any(|s| n.contains(s))
}

fn config_candidates(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen = std::collections::BTreeSet::new();
    let mut v: Vec<(SystemTime, PathBuf)> = vec![];
    for d in dirs {
        let walker = walkdir::WalkDir::new(d).max_depth(2).follow_links(false).into_iter().filter_entry(|e| {
            e.depth() == 0 || !(e.file_type().is_dir() && SKIP_DIRS.contains(&e.file_name().to_string_lossy().to_lowercase().as_str()))
        });
        for e in walker.flatten() {
            let p = e.path();
            if !e.file_type().is_file() || !CONFIG_EXTS.contains(&ext_of(p).as_str()) || crate::backup::IGNORED.contains(&name_of(p).as_str()) {
                continue;
            }
            if seen.insert(p.to_path_buf()) {
                v.push((modified(p).unwrap_or(SystemTime::UNIX_EPOCH), p.to_path_buf()));
            }
        }
    }
    v.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    v.into_iter().map(|(_, p)| p).collect()
}

// ------------------------------------------------------------------ collection

struct Budget {
    left: usize,
}

impl Budget {
    fn take(&mut self, want: usize) -> usize {
        let n = want.min(self.left);
        self.left -= n;
        n
    }
}

fn file_entry(id: String, kind: &str, p: &Path) -> ContextFile {
    ContextFile {
        id,
        kind: kind.into(),
        name: name_of(p),
        path: p.to_string_lossy().into_owned(),
        size_bytes: std::fs::metadata(p).map(|m| m.len()).unwrap_or(0),
        included_bytes: 0,
        truncated: false,
        skipped: None,
        content: String::new(),
    }
}

fn add_log(out: &mut Vec<ContextFile>, budget: &mut Budget, id: String, kind: &str, p: &Path, cap: usize) {
    let mut f = file_entry(id, kind, p);
    let allowed = budget.take(cap);
    if allowed == 0 {
        f.skipped = Some("Size budget reached".into());
    } else {
        match read_tail(p, allowed) {
            Ok((text, cut)) => {
                budget.left += allowed.saturating_sub(text.len());
                f.included_bytes = text.len();
                f.truncated = cut;
                f.content = text;
            }
            Err(e) => {
                budget.left += allowed;
                f.skipped = Some(format!("Unreadable: {e}"));
            }
        }
    }
    out.push(f);
}

/// Gather every file for the context, applying `limits`. Order: session log, crash
/// reports, runner/graphics logs, configs — so the most useful text survives the cap.
pub fn collect_files(src: &Sources, limits: &Limits) -> Vec<ContextFile> {
    let mut out = vec![];
    let mut budget = Budget { left: limits.total };

    if let Some(p) = src.session_log.as_ref().filter(|p| p.is_file()) {
        add_log(&mut out, &mut budget, "session-log".into(), "session_log", p, limits.session_log);
    }

    // Crash reports that mention the game (or Wine, which runs it).
    let stem = src.exe_stem.as_ref().map(|s| s.to_lowercase());
    let mut logs: Vec<(&str, PathBuf)> = vec![];
    for d in &src.crash_report_dirs {
        for p in recent_files(d, src.since, |p| matches!(ext_of(p).as_str(), "ips" | "crash")) {
            let n = name_of(&p).to_lowercase();
            if stem.as_ref().is_some_and(|s| n.contains(s.as_str())) || n.contains("wine") || n.contains("preloader") {
                logs.push(("crash_report", p));
            }
        }
    }
    // DXVK / D3DMetal / game logs beside the executable.
    if let Some(dir) = &src.exe_dir {
        for p in recent_files(dir, src.since, |p| ext_of(p) == "log") {
            logs.push(("wine_log", p));
        }
    }
    // Runner logs (Whisky, CrossOver).
    for d in &src.log_dirs {
        for p in recent_files(d, src.since, |p| ext_of(p) == "log").into_iter().take(2) {
            logs.push(("wine_log", p));
        }
    }
    for (i, (kind, p)) in logs.iter().enumerate() {
        if i >= limits.max_logs {
            let mut f = file_entry(format!("log-{i}"), kind, p);
            f.skipped = Some(format!("Only the {} newest logs are included", limits.max_logs));
            out.push(f);
            continue;
        }
        add_log(&mut out, &mut budget, format!("log-{i}"), kind, p, limits.per_log);
    }

    // Configs: whole small files, never secret-looking ones.
    let mut n = 0;
    for p in config_candidates(&src.config_dirs) {
        let id = format!("config-{n}");
        let mut f = file_entry(id, "config", &p);
        if is_secret_name(&f.name) {
            continue; // never even listed
        }
        n += 1;
        if n > limits.max_configs {
            f.skipped = Some(format!("Only the {} most recently changed configs are included", limits.max_configs));
        } else if f.size_bytes > limits.config_max {
            f.skipped = Some(format!("Larger than {} KB", limits.config_max / 1024));
        } else {
            let want = f.size_bytes as usize;
            let allowed = budget.take(want);
            if allowed < want {
                budget.left += allowed;
                f.skipped = Some("Size budget reached".into());
            } else {
                match read_head(&p, allowed) {
                    Ok(Some((text, cut))) => {
                        f.included_bytes = text.len();
                        f.truncated = cut;
                        f.content = text;
                    }
                    Ok(None) => {
                        budget.left += allowed;
                        f.skipped = Some("Binary file".into());
                    }
                    Err(e) => {
                        budget.left += allowed;
                        f.skipped = Some(format!("Unreadable: {e}"));
                    }
                }
            }
        }
        out.push(f);
    }
    out
}

// ------------------------------------------------------------------ system info

/// Run a command with a timeout; returns trimmed stdout.
pub fn run_quick(program: &Path, args: &[&str], timeout: Duration) -> Option<String> {
    let mut child = Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(25)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut s = String::new();
    child.stdout.take()?.read_to_string(&mut s).ok()?;
    let s = s.trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn gpu_name() -> Option<String> {
    static GPU: OnceLock<Option<String>> = OnceLock::new();
    GPU.get_or_init(|| {
        let t = Duration::from_secs(6);
        if cfg!(target_os = "macos") {
            let out = run_quick(Path::new("/usr/sbin/system_profiler"), &["SPDisplaysDataType", "-json"], t)?;
            let v: serde_json::Value = serde_json::from_str(&out).ok()?;
            let names: Vec<String> = v["SPDisplaysDataType"]
                .as_array()?
                .iter()
                .filter_map(|g| g["sppci_model"].as_str().or(g["_name"].as_str()).map(str::to_string))
                .collect();
            (!names.is_empty()).then(|| names.join(", "))
        } else if cfg!(windows) {
            run_quick(
                Path::new("powershell"),
                &["-NoProfile", "-Command", "(Get-CimInstance Win32_VideoController | Select-Object -ExpandProperty Name) -join ', '"],
                t,
            )
        } else {
            None
        }
    })
    .clone()
}

pub fn system_info(runner: Option<&str>, runner_kind: Option<&str>, backend: Option<&str>) -> SystemInfo {
    let wine_version = runner.and_then(|r| run_quick(Path::new(r), &["--version"], Duration::from_secs(4)));
    SystemInfo {
        os: std::env::consts::OS.into(),
        os_version: sysinfo::System::long_os_version().unwrap_or_default(),
        arch: std::env::consts::ARCH.into(),
        gpu: gpu_name(),
        runner: runner_kind.map(str::to_string),
        wine_version,
        graphics_backend: backend.map(str::to_string),
    }
}

/// macOS folders where crash reports and runner logs appear.
pub fn platform_dirs() -> (Vec<PathBuf>, Vec<PathBuf>) {
    let Some(home) = dirs::home_dir() else { return (vec![], vec![]) };
    if cfg!(target_os = "macos") {
        let logs = home.join("Library/Logs");
        (
            vec![logs.join("DiagnosticReports")],
            vec![logs.join("com.isaacmarovitz.Whisky"), logs.join("CrossOver"), logs.join("Whisky")],
        )
    } else {
        (vec![], vec![])
    }
}

// ------------------------------------------------------------------ payload

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Payload {
    /// Exactly what is sent to the AI provider.
    pub text: String,
    pub sha256: String,
    pub redacted: bool,
    pub report: RedactionReport,
}

fn fmt_duration(s: i64) -> String {
    if s >= 3600 { format!("{}h {}m", s / 3600, (s % 3600) / 60) } else if s >= 60 { format!("{}m {}s", s / 60, s % 60) } else { format!("{s}s") }
}

/// Render the context as text. `redactor` is `None` only for a local model when the
/// user has turned redaction off.
pub fn build_payload(ctx: &CrashContext, redactor: Option<&Redactor>) -> Payload {
    let mut t = String::new();
    let s = &ctx.session;
    let sys = &ctx.system;
    t.push_str(&format!("# Crash report: {}\n\n", ctx.game_name));
    t.push_str(&format!("- Launcher source: {}\n", ctx.source));
    t.push_str(&format!(
        "- Exit: {}\n",
        match s.exit_code {
            Some(c) => format!("code {c}"),
            None if s.ended_at.is_some() => "terminated by a signal / the system".into(),
            None => "unknown".into(),
        }
    ));
    if let Some(d) = s.duration_seconds {
        t.push_str(&format!("- Ran for: {}\n", fmt_duration(d)));
    }
    t.push_str(&format!("- Flagged as crash: {}\n", if s.crashed { "yes" } else { "no" }));
    t.push_str(&format!("- Launch arguments: {}\n", if ctx.launch_args.is_empty() { "(none)" } else { &ctx.launch_args }));
    if !ctx.env_keys.is_empty() {
        t.push_str(&format!("- Custom environment variables (names only): {}\n", ctx.env_keys.join(", ")));
    }
    t.push_str(&format!("- OS: {} {} ({})\n", sys.os, sys.os_version, sys.arch));
    if let Some(g) = &sys.gpu {
        t.push_str(&format!("- GPU: {g}\n"));
    }
    if let Some(r) = &sys.runner {
        t.push_str(&format!("- Compatibility layer: {r}{}\n", sys.wine_version.as_ref().map(|v| format!(" ({v})")).unwrap_or_default()));
    }
    if let Some(b) = &sys.graphics_backend {
        t.push_str(&format!("- Graphics backend: {b}\n"));
    }
    t.push_str("\n## Files\n");
    for f in &ctx.files {
        let note = match (&f.skipped, f.truncated) {
            (Some(why), _) => format!(" — not included: {why}"),
            (None, true) => format!(" — truncated to {} of {} bytes", f.included_bytes, f.size_bytes),
            _ => String::new(),
        };
        t.push_str(&format!("- [{}] {} ({}){note}\n", f.id, f.path, f.kind));
    }
    for f in ctx.files.iter().filter(|f| f.skipped.is_none() && !f.content.is_empty()) {
        t.push_str(&format!("\n## [{}] {} — {}\n```\n{}\n```\n", f.id, f.kind, f.name, f.content.trim_end()));
    }
    let (text, report, redacted) = match redactor {
        Some(r) => {
            let (text, rep) = r.redact(&t);
            (text, rep, true)
        }
        None => (t, RedactionReport::default(), false),
    };
    let sha256 = hex::encode(Sha256::digest(text.as_bytes()));
    Payload { text, sha256, redacted, report }
}

// ------------------------------------------------------------------ support bundle

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BundleEntry {
    pub name: String,
    pub source: String,
    pub bytes: usize,
    pub redactions: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BundlePreview {
    pub entries: Vec<BundleEntry>,
    pub total_bytes: usize,
    pub report: RedactionReport,
}

fn safe_name(s: &str) -> String {
    let n: String = s.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' }).collect();
    n.chars().take(80).collect()
}

/// The bundle's files, already redacted. The bundle is always sanitized.
fn bundle_files(ctx: &CrashContext, r: &Redactor) -> (Vec<(String, String, String)>, Vec<BundleEntry>, RedactionReport) {
    let mut files = vec![];
    let mut entries = vec![];
    let mut total = RedactionReport::default();
    let mut push = |name: String, source: String, raw: &str| {
        let (text, rep) = r.redact(raw);
        let (src_red, rep2) = r.redact(&source);
        total.merge(&rep);
        total.merge(&rep2);
        entries.push(BundleEntry { name: name.clone(), source: src_red.clone(), bytes: text.len(), redactions: rep.total() + rep2.total() });
        files.push((name, src_red, text));
    };
    let summary = build_payload(ctx, None).text;
    push("summary.md".into(), "Crash summary".into(), &summary);
    let meta = serde_json::to_string_pretty(ctx).unwrap_or_default();
    push("context.json".into(), "Session, system and file list".into(), &meta);
    for (i, f) in ctx.files.iter().filter(|f| f.skipped.is_none() && !f.content.is_empty()).enumerate() {
        push(format!("files/{:02}-{}-{}.txt", i + 1, f.kind, safe_name(&f.name)), f.path.clone(), &f.content);
    }
    (files, entries, total)
}

pub fn bundle_preview(ctx: &CrashContext, r: &Redactor) -> BundlePreview {
    let (_, entries, report) = bundle_files(ctx, r);
    BundlePreview { total_bytes: entries.iter().map(|e| e.bytes).sum(), entries, report }
}

pub fn write_bundle(ctx: &CrashContext, r: &Redactor, dest: &Path) -> AppResult<BundlePreview> {
    if dest.extension().is_none_or(|e| !e.eq_ignore_ascii_case("zip")) {
        return Err(AppError::Msg("Support bundles are saved as .zip files".into()));
    }
    let dir = dest.parent().filter(|p| p.is_dir()).ok_or_else(|| AppError::Msg("That folder doesn't exist".into()))?;
    let (files, entries, report) = bundle_files(ctx, r);
    let tmp = tempfile::NamedTempFile::new_in(dir)?;
    {
        let mut zip = zip::ZipWriter::new(tmp.as_file());
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let readme = format!(
            "Games Cloud support bundle\n\nGame: {}\nCreated (UTC): {}\n\nEvery file in this bundle was sanitized: home folders, account names, e-mail\naddresses, tokens, API keys and cookies were replaced with placeholders\n({} replacements).\n",
            r.redact(&ctx.game_name).0,
            chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            report.total()
        );
        zip.start_file("README.txt", opts).map_err(|e| AppError::Msg(e.to_string()))?;
        zip.write_all(readme.as_bytes())?;
        for (name, _, text) in &files {
            zip.start_file(name.as_str(), opts).map_err(|e| AppError::Msg(e.to_string()))?;
            zip.write_all(text.as_bytes())?;
        }
        zip.finish().map_err(|e| AppError::Msg(e.to_string()))?;
    }
    tmp.persist(dest).map_err(|e| AppError::Msg(e.to_string()))?;
    Ok(BundlePreview { total_bytes: entries.iter().map(|e| e.bytes).sum(), entries, report })
}

// ------------------------------------------------------------------ tests

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::fs;

    pub fn sample_ctx(files: Vec<ContextFile>) -> CrashContext {
        CrashContext {
            game_id: "g1".into(),
            game_name: "Test Game".into(),
            source: "wine".into(),
            launch_args: "-dx11".into(),
            env_keys: vec!["DXVK_HUD".into()],
            session: SessionInfo { id: "s1".into(), started_at: "2026-12-01T10:00:00Z".into(), ended_at: Some("2026-12-01T10:00:04Z".into()), exit_code: Some(3), duration_seconds: Some(4), crashed: true },
            system: SystemInfo { os: "macos".into(), os_version: "26.1".into(), arch: "aarch64".into(), gpu: Some("Apple M3".into()), runner: Some("crossover".into()), wine_version: Some("wine-9.0".into()), graphics_backend: Some("dxvk".into()) },
            files,
        }
    }

    #[test]
    fn caps_are_enforced() {
        let d = tempfile::tempdir().unwrap();
        let log = d.path().join("session.log");
        fs::write(&log, format!("{}\nLAST LINE\n", "x".repeat(200_000))).unwrap();
        let exe = d.path().join("game");
        fs::create_dir(&exe).unwrap();
        for i in 0..12 {
            fs::write(exe.join(format!("game_{i}.log")), "dxvk: info\n".repeat(10_000)).unwrap();
        }
        let cfg = d.path().join("cfg");
        fs::create_dir_all(cfg.join("sub/deeper/deepest")).unwrap();
        fs::write(cfg.join("settings.ini"), "[video]\nvsync=1\n").unwrap();
        fs::write(cfg.join("huge.json"), "{}".repeat(50_000)).unwrap();
        fs::write(cfg.join("auth_tokens.json"), "{\"t\":\"x\"}").unwrap();
        fs::write(cfg.join("binary.cfg"), [0u8, 1, 2, 3]).unwrap();
        fs::write(cfg.join("sub/deeper/deepest/too_deep.ini"), "a=1").unwrap();
        fs::write(cfg.join("notes.txt"), "not a config").unwrap();

        let limits = Limits { session_log: 1000, per_log: 500, config_max: 10_000, total: 3000, max_logs: 4, max_configs: 8 };
        let src = Sources { session_log: Some(log), exe_dir: Some(exe), exe_stem: Some("game".into()), config_dirs: vec![cfg], ..Default::default() };
        let files = collect_files(&src, &limits);

        let total: usize = files.iter().map(|f| f.content.len()).sum();
        assert!(total <= limits.total, "total {total} over cap");
        let s = &files[0];
        assert_eq!(s.kind, "session_log");
        assert!(s.truncated && s.included_bytes <= 1000 && s.content.ends_with("LAST LINE\n"), "tail keeps the end");
        assert!(!s.content.starts_with('x') || s.content.len() < 1000, "cut at a line boundary");
        let logs: Vec<_> = files.iter().filter(|f| f.kind == "wine_log").collect();
        assert_eq!(logs.len(), 12);
        assert_eq!(logs.iter().filter(|f| f.skipped.as_deref().is_some_and(|s| s.starts_with("Only the"))).count(), 8);
        assert!(logs.iter().all(|f| f.included_bytes <= 500));
        let names: Vec<_> = files.iter().filter(|f| f.kind == "config").map(|f| f.name.as_str()).collect();
        assert!(names.contains(&"settings.ini") && names.contains(&"huge.json") && names.contains(&"binary.cfg"));
        assert!(!names.contains(&"auth_tokens.json"), "secret-looking configs are never listed");
        assert!(!names.contains(&"too_deep.ini") && !names.contains(&"notes.txt"));
        let huge = files.iter().find(|f| f.name == "huge.json").unwrap();
        assert!(huge.skipped.as_deref().unwrap().starts_with("Larger than") && huge.content.is_empty());
        let bin = files.iter().find(|f| f.name == "binary.cfg").unwrap();
        assert_eq!(bin.skipped.as_deref(), Some("Binary file"));
        // Budget is shared: once spent, later files are listed but skipped.
        assert!(files.iter().any(|f| f.skipped.as_deref() == Some("Size budget reached")) || total < limits.total);
    }

    #[test]
    fn budget_exhaustion_skips_but_lists() {
        let d = tempfile::tempdir().unwrap();
        let log = d.path().join("s.log");
        fs::write(&log, "line\n".repeat(1000)).unwrap();
        fs::write(d.path().join("a.ini"), "k=v\n".repeat(50)).unwrap();
        let limits = Limits { session_log: 4000, per_log: 100, config_max: 10_000, total: 4000, max_logs: 4, max_configs: 4 };
        let files = collect_files(&Sources { session_log: Some(log), config_dirs: vec![d.path().into()], ..Default::default() }, &limits);
        let a = files.iter().find(|f| f.name == "a.ini").unwrap();
        assert_eq!(a.skipped.as_deref(), Some("Size budget reached"));
        assert!(files.iter().map(|f| f.content.len()).sum::<usize>() <= 4000);
    }

    #[test]
    fn utf16_configs_are_decoded() {
        let d = tempfile::tempdir().unwrap();
        let mut bytes = vec![0xFF, 0xFE];
        for u in "[Engine]\r\nWindowed=1\r\n".encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        fs::write(d.path().join("Engine.ini"), bytes).unwrap();
        let files = collect_files(&Sources { config_dirs: vec![d.path().into()], ..Default::default() }, &Limits::default());
        assert!(files[0].content.contains("Windowed=1"));
    }

    #[test]
    fn payload_and_bundle_are_redacted() {
        let home = if cfg!(windows) { r"C:\Users\jdoe" } else { "/Users/jdoe" };
        let f = ContextFile {
            id: "session-log".into(),
            kind: "session_log".into(),
            name: "s.log".into(),
            path: format!("{home}/Games/s.log"),
            size_bytes: 100,
            included_bytes: 100,
            truncated: false,
            skipped: None,
            content: format!("loading {home}/Games/save.dat\nAuthorization: Bearer abcdefghijklmnopqrstuvwxyz\nmail jdoe@example.com\n"),
        };
        let ctx = sample_ctx(vec![f]);
        let r = Redactor::new(vec!["jdoe".into()], vec![]);
        let p = build_payload(&ctx, Some(&r));
        assert!(p.redacted && p.report.total() >= 4, "{:?}", p.report);
        for leak in ["jdoe", "abcdefghijklmnop", "example.com"] {
            assert!(!p.text.contains(leak), "{leak} leaked into payload");
        }
        assert!(p.text.contains("[session-log]") && p.text.contains("code 3"));
        assert_eq!(p.sha256.len(), 64);
        let raw = build_payload(&ctx, None);
        assert!(!raw.redacted && raw.text.contains("jdoe"));

        let d = tempfile::tempdir().unwrap();
        let dest = d.path().join("bundle.zip");
        let prev = write_bundle(&ctx, &r, &dest).unwrap();
        assert!(prev.entries.iter().any(|e| e.name.starts_with("files/01-session_log")));
        let mut z = zip::ZipArchive::new(fs::File::open(&dest).unwrap()).unwrap();
        for i in 0..z.len() {
            let mut s = String::new();
            z.by_index(i).unwrap().read_to_string(&mut s).unwrap();
            assert!(!s.contains("jdoe") && !s.contains("abcdefghijklmnop"), "leak in {}", z.by_index(i).unwrap().name());
        }
        assert!(write_bundle(&ctx, &r, &d.path().join("bundle.txt")).is_err());
    }
}
