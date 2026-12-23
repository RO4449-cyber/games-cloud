//! Google Drive storage provider (Drive API v3).
//!
//! * Default root: the hidden `appDataFolder` (scope `drive.appdata`) — invisible
//!   in the user's Drive, removed if they disconnect the app.
//! * Optional: a visible folder (default "Games Cloud") created by the app (scope
//!   `drive.file`, which only grants access to files this app created).
//!
//! Each storage key (`games/<id>/<snapshot>/meta.json`, `manifest.json`) is one
//! Drive file whose name is the full key, directly inside the root. Uploads up to
//! `multipart_max` bytes go in one multipart request; larger ones use a resumable
//! session in `chunk`-sized pieces and pick up where they left off after a
//! dropped connection. Drive only creates the file when an upload completes, so
//! a failure never leaves a partial object behind. Every upload is checked
//! against Drive's own SHA-256 of what it stored, and every download is checked
//! against the SHA-256 recorded at upload.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use reqwest::blocking::{RequestBuilder, Response};
use reqwest::StatusCode;
use serde::Deserialize;
use serde_json::json;

use crate::backup::sha256_file;
use crate::error::{AppError, AppResult};
use crate::oauth::{net, TokenSource, SCOPE_FILE};
use crate::storage::CloudProvider;

const FOLDER_MIME: &str = "application/vnd.google-apps.folder";
const FIELDS: &str = "id,name,size,sha256Checksum,appProperties,modifiedTime";

#[derive(Debug, Clone, PartialEq)]
pub enum DriveRoot {
    /// Hidden per-app storage.
    AppData,
    /// A visible top-level folder with this name.
    Folder(String),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DriveFile {
    id: String,
    name: String,
    #[serde(default)]
    sha256_checksum: Option<String>,
    #[serde(default)]
    app_properties: std::collections::HashMap<String, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileList {
    #[serde(default)]
    files: Vec<DriveFile>,
    next_page_token: Option<String>,
}

pub struct DriveProvider {
    auth: Arc<dyn TokenSource>,
    http: reqwest::blocking::Client,
    api: String,
    root: DriveRoot,
    root_id: OnceLock<String>,
    pub multipart_max: u64,
    pub chunk: usize,
    pub retry_delay: Duration,
}

/// Drive query string literal.
fn q_str(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

impl DriveProvider {
    pub fn new(auth: Arc<dyn TokenSource>, root: DriveRoot) -> Self {
        Self::with_api(auth, root, "https://www.googleapis.com")
    }

    pub fn with_api(auth: Arc<dyn TokenSource>, root: DriveRoot, api: &str) -> Self {
        Self {
            auth,
            http: crate::oauth::http_client(),
            api: api.trim_end_matches('/').to_string(),
            root,
            root_id: OnceLock::new(),
            multipart_max: 5 * 1024 * 1024,
            chunk: 8 * 1024 * 1024, // must be a multiple of 256 KiB
            retry_delay: Duration::from_millis(800),
        }
    }

    fn spaces(&self) -> &'static str {
        if self.root == DriveRoot::AppData { "appDataFolder" } else { "drive" }
    }

    /// Send with auth. 401 → refresh the token once; 429/5xx/network → retry with backoff.
    fn send(&self, build: impl Fn(&str) -> RequestBuilder) -> AppResult<Response> {
        let mut force = false;
        let mut attempt = 0u32;
        loop {
            let token = self.auth.token(force)?;
            let result = build(&token).send();
            let retryable = match &result {
                Err(_) => true,
                Ok(r) => r.status() == StatusCode::TOO_MANY_REQUESTS || r.status().is_server_error(),
            };
            if retryable && attempt < 3 {
                attempt += 1;
                std::thread::sleep(self.retry_delay * 2u32.pow(attempt - 1));
                continue;
            }
            let resp = result.map_err(net)?;
            if resp.status() == StatusCode::UNAUTHORIZED && !force {
                force = true;
                continue;
            }
            return check(resp, &self.auth.scope());
        }
    }

    fn get_json<T: for<'de> Deserialize<'de>>(&self, build: impl Fn(&str) -> RequestBuilder) -> AppResult<T> {
        self.send(build)?.json().map_err(net)
    }

    fn root_id(&self) -> AppResult<String> {
        if let Some(id) = self.root_id.get() {
            return Ok(id.clone());
        }
        let id = match &self.root {
            DriveRoot::AppData => "appDataFolder".to_string(),
            DriveRoot::Folder(name) => {
                let q = format!("name = {} and mimeType = '{FOLDER_MIME}' and 'root' in parents and trashed = false", q_str(name));
                let found: FileList = self.get_json(|t| {
                    self.http.get(format!("{}/drive/v3/files", self.api)).bearer_auth(t).query(&[("q", q.as_str()), ("spaces", "drive"), ("fields", "files(id,name)")])
                })?;
                match found.files.into_iter().next() {
                    Some(f) => f.id,
                    None => {
                        let f: DriveFile = self.get_json(|t| {
                            self.http
                                .post(format!("{}/drive/v3/files", self.api))
                                .bearer_auth(t)
                                .query(&[("fields", "id,name")])
                                .json(&json!({ "name": name, "mimeType": FOLDER_MIME, "parents": ["root"] }))
                        })?;
                        f.id
                    }
                }
            }
        };
        Ok(self.root_id.get_or_init(|| id).clone())
    }

    fn query(&self, q: &str) -> AppResult<Vec<DriveFile>> {
        let mut out = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let list: FileList = self.get_json(|t| {
                let mut params = vec![("q", q.to_string()), ("spaces", self.spaces().into()), ("fields", format!("nextPageToken,files({FIELDS})")), ("pageSize", "1000".into()), ("orderBy", "modifiedTime desc".into())];
                if let Some(p) = &page {
                    params.push(("pageToken", p.clone()));
                }
                self.http.get(format!("{}/drive/v3/files", self.api)).bearer_auth(t).query(&params)
            })?;
            out.extend(list.files);
            match list.next_page_token {
                Some(p) => page = Some(p),
                None => return Ok(out),
            }
        }
    }

    /// Files with this exact key, newest first.
    fn find(&self, key: &str) -> AppResult<Vec<DriveFile>> {
        let root = self.root_id()?;
        self.query(&format!("name = {} and {} in parents and trashed = false", q_str(key), q_str(&root)))
    }

    fn find_one(&self, key: &str) -> AppResult<DriveFile> {
        self.find(key)?.into_iter().next().ok_or_else(|| AppError::Msg(format!("Not found in Google Drive: {key}")))
    }

    fn delete_id(&self, id: &str) -> AppResult<()> {
        match self.send(|t| self.http.delete(format!("{}/drive/v3/files/{id}", self.api)).bearer_auth(t)) {
            Ok(_) => Ok(()),
            Err(AppError::Msg(m)) if m.starts_with("Not found") => Ok(()),
            Err(e) => Err(e),
        }
    }

    fn upload(&self, key: &str, src: &Path) -> AppResult<()> {
        let size = fs::metadata(src)?.len();
        let sha = sha256_file(src)?;
        let existing = self.find(key)?;
        let target = existing.first().map(|f| f.id.clone());
        let meta = match &target {
            // Content update: name and parent stay.
            Some(_) => json!({ "appProperties": { "sha256": sha } }),
            None => json!({ "name": key, "parents": [self.root_id()?], "appProperties": { "sha256": sha } }),
        };
        let file = if size <= self.multipart_max {
            self.upload_multipart(target.as_deref(), &meta, &fs::read(src)?)?
        } else {
            self.upload_resumable(target.as_deref(), &meta, src, size)?
        };
        // Drive hashes what it stored; it must match what we sent.
        if let Some(remote) = &file.sha256_checksum {
            if !remote.eq_ignore_ascii_case(&sha) {
                if target.is_none() {
                    let _ = self.delete_id(&file.id);
                }
                return Err(AppError::Msg(format!("Upload of {key} was corrupted in transit (SHA-256 mismatch) — it will be retried")));
            }
        }
        // Tidy duplicates a crash or a concurrent device may have left.
        for dup in existing.iter().skip(1) {
            let _ = self.delete_id(&dup.id);
        }
        Ok(())
    }

    fn upload_url(&self, target: Option<&str>, kind: &str) -> (reqwest::Method, String) {
        match target {
            Some(id) => (reqwest::Method::PATCH, format!("{}/upload/drive/v3/files/{id}?uploadType={kind}&fields={FIELDS}", self.api)),
            None => (reqwest::Method::POST, format!("{}/upload/drive/v3/files?uploadType={kind}&fields={FIELDS}", self.api)),
        }
    }

    fn upload_multipart(&self, target: Option<&str>, meta: &serde_json::Value, bytes: &[u8]) -> AppResult<DriveFile> {
        let boundary = format!("gc{}", crate::oauth::random_token(12).replace(['-', '_'], "x"));
        let mut body = format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n--{boundary}\r\nContent-Type: application/octet-stream\r\n\r\n").into_bytes();
        body.extend_from_slice(bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let (method, url) = self.upload_url(target, "multipart");
        self.get_json(|t| {
            self.http
                .request(method.clone(), &url)
                .bearer_auth(t)
                .header("Content-Type", format!("multipart/related; boundary={boundary}"))
                .body(body.clone())
        })
    }

    fn upload_resumable(&self, target: Option<&str>, meta: &serde_json::Value, src: &Path, size: u64) -> AppResult<DriveFile> {
        let (method, url) = self.upload_url(target, "resumable");
        let start = self.send(|t| {
            self.http
                .request(method.clone(), &url)
                .bearer_auth(t)
                .header("X-Upload-Content-Type", "application/octet-stream")
                .header("X-Upload-Content-Length", size.to_string())
                .json(meta)
        })?;
        let session = start
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| AppError::Msg("Google Drive didn't start an upload session".into()))?
            .to_string();

        let mut file = File::open(src)?;
        let mut offset = 0u64;
        let mut failures = 0;
        let mut buf = vec![0u8; self.chunk];
        loop {
            file.seek(SeekFrom::Start(offset))?;
            let n = read_full(&mut file, &mut buf)?;
            let end = offset + n as u64;
            let sent = self
                .http
                .put(&session)
                .header("Content-Range", format!("bytes {offset}-{}/{size}", end.saturating_sub(1)))
                .body(buf[..n].to_vec())
                .send();
            match sent {
                Ok(r) if r.status().is_success() => return r.json().map_err(net),
                Ok(r) if r.status().as_u16() == 308 => {
                    offset = committed(&r).unwrap_or(0);
                    failures = 0;
                }
                Ok(r) if r.status() == StatusCode::NOT_FOUND || r.status() == StatusCode::GONE => {
                    return Err(AppError::Msg("Google Drive upload session expired — it will be retried".into()));
                }
                other => {
                    // Dropped connection or server error: ask Drive how much it has, then resume.
                    failures += 1;
                    if failures > 5 {
                        return Err(match other {
                            Ok(r) => AppError::Msg(format!("Google Drive upload failed ({})", r.status())),
                            Err(e) => net(e),
                        });
                    }
                    std::thread::sleep(self.retry_delay * failures);
                    let status = self.http.put(&session).header("Content-Range", format!("bytes */{size}")).body(Vec::new()).send().map_err(net)?;
                    if status.status().is_success() {
                        return status.json().map_err(net);
                    }
                    offset = committed(&status).unwrap_or(0);
                }
            }
        }
    }

    /// The signed-in account's email (works with the app-folder scope alone).
    pub fn account_email(&self) -> AppResult<Option<String>> {
        let v: serde_json::Value = self.get_json(|t| self.http.get(format!("{}/drive/v3/about", self.api)).bearer_auth(t).query(&[("fields", "user(emailAddress)")]))?;
        Ok(v["user"]["emailAddress"].as_str().map(String::from))
    }

    fn download(&self, f: &DriveFile) -> AppResult<Response> {
        self.send(|t| self.http.get(format!("{}/drive/v3/files/{}", self.api, f.id)).bearer_auth(t).query(&[("alt", "media")]))
    }

    /// The SHA-256 we recorded at upload (falls back to Drive's checksum for files
    /// another tool wrote). Ours wins: Drive's checksum describes whatever is stored
    /// now, so it can't catch content changed after upload.
    fn expected_sha(f: &DriveFile) -> Option<String> {
        f.app_properties.get("sha256").cloned().or_else(|| f.sha256_checksum.clone()).map(|s| s.to_ascii_lowercase())
    }
}

fn read_full(f: &mut File, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

/// Bytes Drive has committed, from a 308 `Range: bytes=0-N` header.
fn committed(r: &Response) -> Option<u64> {
    let range = r.headers().get("range")?.to_str().ok()?;
    range.rsplit('-').next()?.parse::<u64>().ok().map(|n| n + 1)
}

/// Map Drive errors to messages a user can act on.
fn check(resp: Response, scope: &str) -> AppResult<Response> {
    let status = resp.status();
    if status.is_success() || status.as_u16() == 308 {
        return Ok(resp);
    }
    let body: serde_json::Value = resp.json().unwrap_or_default();
    Err(AppError::Msg(explain(status, &body, scope)))
}

fn explain(status: reqwest::StatusCode, body: &serde_json::Value, scope: &str) -> String {
    let reason = body["error"]["errors"][0]["reason"].as_str().or(body["error"]["status"].as_str()).unwrap_or("");
    let msg = body["error"]["message"].as_str().unwrap_or("");
    match status.as_u16() {
        401 => "Google sign-in expired — sign in again in Settings".into(),
        403 if reason.contains("insufficient") || msg.contains("insufficient") => {
            if scope.contains(SCOPE_FILE) {
                "Google Drive refused access to this folder".into()
            } else {
                "Reconnect Google in Settings to allow Games Cloud to use a visible Drive folder".into()
            }
        }
        403 if reason.contains("storageQuotaExceeded") || reason.contains("quotaExceeded") => "Your Google Drive is full".into(),
        403 if reason.contains("rateLimit") => "Google Drive is rate-limiting requests — will retry".into(),
        404 => "Not found in Google Drive".into(),
        500..=599 => format!("Network error: Google Drive is temporarily unavailable ({status})"),
        // The Google Cloud project behind the OAuth client has never had the Drive API turned on.
        403 if reason == "accessNotConfigured" || msg.contains("has not been used in project") => {
            "The Google Drive API is turned off for this app's Google Cloud project. Turn it on at console.cloud.google.com → APIs & Services, wait a few minutes, then try again. Backups are kept on this device until then.".into()
        }
        _ => format!("Google Drive error {status}: {msg}"),
    }
}

impl CloudProvider for DriveProvider {
    fn id(&self) -> &'static str {
        "gdrive"
    }

    fn describe(&self) -> String {
        match &self.root {
            DriveRoot::AppData => "Google Drive (hidden app folder)".into(),
            DriveRoot::Folder(n) => format!("Google Drive › {n}"),
        }
    }

    fn put_file(&self, key: &str, src: &Path) -> AppResult<()> {
        self.upload(key, src)
    }

    fn put_bytes(&self, key: &str, bytes: &[u8]) -> AppResult<()> {
        let tmp = tempfile::NamedTempFile::new()?;
        fs::write(tmp.path(), bytes)?;
        self.upload(key, tmp.path())
    }

    fn get_file(&self, key: &str, dst: &Path) -> AppResult<()> {
        let f = self.find_one(key)?;
        let mut resp = self.download(&f)?;
        let partial = dst.with_extension("partial");
        if let Some(p) = dst.parent() {
            fs::create_dir_all(p)?;
        }
        let result = (|| -> AppResult<()> {
            let mut out = File::create(&partial)?;
            resp.copy_to(&mut out).map_err(net)?;
            if let Some(want) = Self::expected_sha(&f) {
                if sha256_file(&partial)? != want {
                    return Err(AppError::Msg(format!("Integrity check failed downloading {key} (SHA-256 mismatch)")));
                }
            }
            fs::rename(&partial, dst)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&partial);
        }
        result
    }

    fn get_bytes(&self, key: &str) -> AppResult<Vec<u8>> {
        let f = self.find_one(key)?;
        let bytes = self.download(&f)?.bytes().map_err(net)?.to_vec();
        if let Some(want) = Self::expected_sha(&f) {
            if crate::backup::sha256_bytes(&bytes) != want {
                return Err(AppError::Msg(format!("Integrity check failed downloading {key} (SHA-256 mismatch)")));
            }
        }
        Ok(bytes)
    }

    fn exists(&self, key: &str) -> AppResult<bool> {
        Ok(!self.find(key)?.is_empty())
    }

    fn delete(&self, key: &str) -> AppResult<()> {
        let targets = if key.ends_with('/') {
            let root = self.root_id()?;
            self.query(&format!("{} in parents and trashed = false", q_str(&root)))?.into_iter().filter(|f| f.name.starts_with(key)).collect()
        } else {
            self.find(key)?
        };
        for f in targets {
            self.delete_id(&f.id)?;
        }
        Ok(())
    }

    fn list(&self, prefix: &str) -> AppResult<Vec<String>> {
        let root = self.root_id()?;
        let mut names: Vec<String> =
            self.query(&format!("{} in parents and trashed = false", q_str(&root)))?.into_iter().map(|f| f.name).filter(|n| n.starts_with(prefix)).collect();
        names.sort();
        names.dedup();
        Ok(names)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake_drive::FakeDrive;
    use crate::oauth::StaticToken;
    use std::sync::Mutex;

    fn provider(fake: &FakeDrive, root: DriveRoot) -> DriveProvider {
        let mut p = DriveProvider::with_api(Arc::new(StaticToken(Mutex::new(vec!["tok-1".into()]))), root, &fake.url);
        p.retry_delay = Duration::from_millis(5);
        p
    }

    #[test]
    fn roundtrip_overwrite_list_delete_in_app_folder() {
        let fake = FakeDrive::start(&["tok-1"]);
        let p = provider(&fake, DriveRoot::AppData);
        p.put_bytes("games/g1/s1/meta.json", b"{\"v\":1}").unwrap();
        p.put_bytes("games/g1/s2/meta.json", b"{\"v\":2}").unwrap();
        p.put_bytes("manifest.json", b"one").unwrap();
        p.put_bytes("manifest.json", b"two").unwrap(); // update in place, not a duplicate
        assert_eq!(p.get_bytes("manifest.json").unwrap(), b"two");
        assert_eq!(fake.count_named("manifest.json"), 1);
        assert_eq!(p.list("games/g1/").unwrap(), ["games/g1/s1/meta.json", "games/g1/s2/meta.json"]);
        assert!(p.exists("games/g1/s1/meta.json").unwrap());
        p.delete("games/g1/").unwrap();
        assert!(p.list("games/").unwrap().is_empty());
        assert!(!p.exists("games/g1/s1/meta.json").unwrap());
        assert!(fake.all_parents_are("appDataFolder"));
    }

    #[test]
    fn resumable_upload_survives_a_dropped_chunk() {
        let fake = FakeDrive::start(&["tok-1"]);
        let mut p = provider(&fake, DriveRoot::AppData);
        p.multipart_max = 1024;
        p.chunk = 256 * 1024;
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("big.bin");
        let data: Vec<u8> = (0..(900 * 1024)).map(|i| (i * 31 % 251) as u8).collect();
        fs::write(&src, &data).unwrap();
        fake.drop_response_after_chunk(2);
        p.put_file("games/g/s/data.tar.zst", &src).unwrap();
        let dst = tmp.path().join("back.bin");
        p.get_file("games/g/s/data.tar.zst", &dst).unwrap();
        assert_eq!(fs::read(&dst).unwrap(), data);
        assert!(fake.saw("PUT /upload/session/") >= 4, "uploaded in chunks");
        assert!(fake.saw_header("Content-Range", "bytes */"), "asked Drive where to resume");
    }

    #[test]
    fn expired_token_is_refreshed_and_transient_errors_retried() {
        let fake = FakeDrive::start(&["tok-2"]); // tok-1 is rejected
        let mut p = DriveProvider::with_api(Arc::new(StaticToken(Mutex::new(vec!["tok-1".into(), "tok-2".into()]))), DriveRoot::AppData, &fake.url);
        p.retry_delay = Duration::from_millis(5);
        fake.fail_next(2); // two 503s
        p.put_bytes("a", b"x").unwrap();
        assert_eq!(p.get_bytes("a").unwrap(), b"x");
    }

    #[test]
    fn corrupted_download_is_rejected() {
        let fake = FakeDrive::start(&["tok-1"]);
        let p = provider(&fake, DriveRoot::AppData);
        p.put_bytes("games/g/s/data.tar.zst", b"real archive").unwrap();
        fake.corrupt("games/g/s/data.tar.zst");
        let tmp = tempfile::tempdir().unwrap();
        let dst = tmp.path().join("x");
        let err = p.get_file("games/g/s/data.tar.zst", &dst).unwrap_err().to_string();
        assert!(err.contains("Integrity"), "{err}");
        assert!(!dst.exists() && !dst.with_extension("partial").exists(), "nothing half-written left behind");
    }

    #[test]
    fn visible_folder_is_created_once_and_used() {
        let fake = FakeDrive::start(&["tok-1"]);
        let p = provider(&fake, DriveRoot::Folder("Games Cloud".into()));
        p.put_bytes("manifest.json", b"{}").unwrap();
        let p2 = provider(&fake, DriveRoot::Folder("Games Cloud".into()));
        p2.put_bytes("games/x/y/meta.json", b"{}").unwrap();
        assert_eq!(fake.count_named("Games Cloud"), 1, "second device finds the existing folder");
        assert_eq!(p2.list("").unwrap().len(), 2);
        assert!(p.describe().contains("Games Cloud"));
        assert_eq!(p.account_email().unwrap().as_deref(), Some("player@example.com"));
    }

    #[test]
    fn disabled_api_is_explained() {
        // As Google really answers when the project hasn't enabled Drive.
        let body = serde_json::json!({"error": {"code": 403, "status": "PERMISSION_DENIED",
            "message": "Google Drive API has not been used in project 1 before or it is disabled. Enable it by visiting https://…",
            "errors": [{"reason": "accessNotConfigured"}]}});
        assert!(explain(reqwest::StatusCode::FORBIDDEN, &body, crate::oauth::SCOPE_APPDATA).starts_with("The Google Drive API is turned off"));
    }

    #[test]
    fn insufficient_scope_message_says_reconnect() {
        let fake = FakeDrive::start(&["tok-1"]);
        fake.forbid_scope();
        let p = DriveProvider::with_api(Arc::new(crate::fake_drive::AppDataOnly), DriveRoot::Folder("Games Cloud".into()), &fake.url);
        let err = p.put_bytes("x", b"1").unwrap_err().to_string();
        assert!(err.contains("Reconnect Google"), "{err}");
    }
}
