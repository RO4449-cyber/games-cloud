//! In-process fake of the Drive v3 endpoints Games Cloud uses, for tests:
//! files.list (q: name / parent / mimeType), files.get (+ alt=media), files.create
//! (folders), files.delete, multipart and resumable uploads (create + update),
//! bearer-token checks, and fault injection (503s, a dropped chunk response,
//! corrupted content, insufficient scope).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::error::AppResult;
use crate::oauth::{TokenSource, SCOPE_APPDATA};

#[derive(Clone)]
struct FFile {
    id: String,
    name: String,
    parents: Vec<String>,
    mime: String,
    data: Vec<u8>,
    app_properties: serde_json::Map<String, Value>,
    version: u64,
}

struct Session {
    target: Option<String>,
    meta: Value,
    total: u64,
    data: Vec<u8>,
}

pub struct FakeDrive {
    pub url: String,
    files: Mutex<Vec<FFile>>,
    sessions: Mutex<HashMap<String, Session>>,
    tokens: HashSet<String>,
    next: AtomicU64,
    fail: AtomicUsize,
    drop_after_chunk: AtomicUsize,
    chunks: AtomicUsize,
    no_scope: AtomicBool,
    offline: AtomicBool,
    log: Mutex<Vec<String>>,
}

/// A token source with only the app-folder scope.
pub struct AppDataOnly;
impl TokenSource for AppDataOnly {
    fn token(&self, _: bool) -> AppResult<String> {
        Ok("tok-1".into())
    }
    fn scope(&self) -> String {
        SCOPE_APPDATA.into()
    }
}

impl FakeDrive {
    pub fn start(valid_tokens: &[&str]) -> Arc<FakeDrive> {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.server_addr().to_ip().unwrap());
        let fake = Arc::new(FakeDrive {
            url,
            files: Mutex::new(vec![]),
            sessions: Mutex::new(HashMap::new()),
            tokens: valid_tokens.iter().map(|s| s.to_string()).collect(),
            next: AtomicU64::new(1),
            fail: AtomicUsize::new(0),
            drop_after_chunk: AtomicUsize::new(0),
            chunks: AtomicUsize::new(0),
            no_scope: AtomicBool::new(false),
            offline: AtomicBool::new(false),
            log: Mutex::new(vec![]),
        });
        let f = fake.clone();
        std::thread::spawn(move || {
            for req in server.incoming_requests() {
                f.handle(req);
            }
        });
        fake
    }

    // ---- fault injection & inspection
    pub fn fail_next(&self, n: usize) {
        self.fail.store(n, Ordering::SeqCst);
    }
    /// Store chunk `n` (1-based) but answer 503, as if the response was lost.
    pub fn drop_response_after_chunk(&self, n: usize) {
        self.drop_after_chunk.store(n, Ordering::SeqCst);
    }
    pub fn forbid_scope(&self) {
        self.no_scope.store(true, Ordering::SeqCst);
    }
    /// Every request fails with 503 until switched back.
    pub fn set_offline(&self, v: bool) {
        self.offline.store(v, Ordering::SeqCst);
    }
    pub fn corrupt(&self, name: &str) {
        for f in self.files.lock().unwrap().iter_mut().filter(|f| f.name == name) {
            f.data.push(b'!'); // stored content changes; the uploader's recorded SHA-256 doesn't
        }
    }
    pub fn count_named(&self, name: &str) -> usize {
        self.files.lock().unwrap().iter().filter(|f| f.name == name).count()
    }
    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.files.lock().unwrap().iter().filter(|f| f.mime != "application/vnd.google-apps.folder").map(|f| f.name.clone()).collect();
        v.sort();
        v
    }
    pub fn all_parents_are(&self, parent: &str) -> bool {
        self.files.lock().unwrap().iter().all(|f| f.parents == [parent])
    }
    pub fn saw(&self, prefix: &str) -> usize {
        self.log.lock().unwrap().iter().filter(|l| l.starts_with(prefix)).count()
    }
    pub fn saw_header(&self, name: &str, value_prefix: &str) -> bool {
        let needle = format!("{name}: {value_prefix}");
        self.log.lock().unwrap().iter().any(|l| l.contains(&needle))
    }

    fn meta(f: &FFile) -> Value {
        json!({
            "id": f.id, "name": f.name, "mimeType": f.mime, "parents": f.parents,
            "size": f.data.len().to_string(),
            "sha256Checksum": if f.mime.starts_with("application/vnd.google-apps") { Value::Null } else { json!(hex::encode(Sha256::digest(&f.data))) },
            "appProperties": f.app_properties, "version": f.version.to_string(),
        })
    }

    fn new_id(&self) -> String {
        format!("f{}", self.next.fetch_add(1, Ordering::SeqCst))
    }

    fn create(&self, meta: &Value, data: Vec<u8>) -> Value {
        let f = FFile {
            id: self.new_id(),
            name: meta["name"].as_str().unwrap_or("untitled").into(),
            parents: meta["parents"].as_array().map(|a| a.iter().filter_map(|p| p.as_str().map(String::from)).collect()).unwrap_or_else(|| vec!["root".into()]),
            mime: meta["mimeType"].as_str().unwrap_or("application/octet-stream").into(),
            data,
            app_properties: meta["appProperties"].as_object().cloned().unwrap_or_default(),
            version: 1,
        };
        let m = Self::meta(&f);
        self.files.lock().unwrap().push(f);
        m
    }

    fn update(&self, id: &str, meta: &Value, data: Vec<u8>) -> Option<Value> {
        let mut files = self.files.lock().unwrap();
        let f = files.iter_mut().find(|f| f.id == id)?;
        f.data = data;
        f.version += 1;
        if let Some(props) = meta["appProperties"].as_object() {
            f.app_properties.extend(props.clone());
        }
        Some(Self::meta(f))
    }

    fn matches(f: &FFile, q: &str) -> bool {
        q.split(" and ").all(|clause| {
            let c = clause.trim();
            let lit = |s: &str| s.trim().trim_matches('\'').replace("\\'", "'").replace("\\\\", "\\");
            if let Some(v) = c.strip_prefix("name = ") {
                f.name == lit(v)
            } else if let Some(v) = c.strip_prefix("mimeType = ") {
                f.mime == lit(v)
            } else if let Some(v) = c.strip_suffix(" in parents") {
                f.parents.contains(&lit(v))
            } else {
                c == "trashed = false"
            }
        })
    }

    fn handle(&self, mut req: tiny_http::Request) {
        let method = req.method().as_str().to_string();
        let raw = req.url().to_string();
        let headers: HashMap<String, String> = req.headers().iter().map(|h| (h.field.as_str().as_str().to_ascii_lowercase(), h.value.as_str().to_string())).collect();
        let mut body = Vec::new();
        let _ = std::io::Read::read_to_end(req.as_reader(), &mut body);
        let range = headers.get("content-range").map(|r| format!(" Content-Range: {r}")).unwrap_or_default();
        self.log.lock().unwrap().push(format!("{method} {raw}{range}"));

        let url = url::Url::parse(&format!("http://x{raw}")).unwrap();
        let q: HashMap<String, String> = url.query_pairs().into_owned().collect();
        let path = url.path().to_string();

        let reply = |status: u16, v: Value| tiny_http::Response::from_string(v.to_string()).with_status_code(status).with_header("Content-Type: application/json".parse::<tiny_http::Header>().unwrap());

        if self.offline.load(Ordering::SeqCst) {
            let _ = req.respond(reply(503, json!({"error": {"message": "offline"}})));
            return;
        }
        if self.fail.load(Ordering::SeqCst) > 0 {
            self.fail.fetch_sub(1, Ordering::SeqCst);
            let _ = req.respond(reply(503, json!({"error": {"message": "backend error"}})));
            return;
        }
        if !path.starts_with("/upload/session/") {
            let ok = headers.get("authorization").and_then(|a| a.strip_prefix("Bearer ")).is_some_and(|t| self.tokens.contains(t));
            if !ok {
                let _ = req.respond(reply(401, json!({"error": {"code": 401, "message": "Invalid Credentials"}})));
                return;
            }
        }
        if self.no_scope.load(Ordering::SeqCst) {
            let _ = req.respond(reply(403, json!({"error": {"code": 403, "message": "Request had insufficient authentication scopes.", "errors": [{"reason": "insufficientPermissions"}]}})));
            return;
        }

        // ---- resumable session chunks
        if let Some(sid) = path.strip_prefix("/upload/session/") {
            let cr = headers.get("content-range").cloned().unwrap_or_default();
            let mut sessions = self.sessions.lock().unwrap();
            let Some(s) = sessions.get_mut(sid) else {
                let _ = req.respond(reply(404, json!({})));
                return;
            };
            let incomplete = |len: usize| {
                let mut r = tiny_http::Response::from_string("").with_status_code(308);
                if len > 0 {
                    r.add_header(format!("Range: bytes=0-{}", len - 1).parse::<tiny_http::Header>().unwrap());
                }
                r
            };
            if cr.starts_with("bytes */") {
                if s.data.len() as u64 == s.total {
                    let (target, meta, data) = (s.target.clone(), s.meta.clone(), s.data.clone());
                    sessions.remove(sid);
                    drop(sessions);
                    let m = match target { Some(id) => self.update(&id, &meta, data).unwrap(), None => self.create(&meta, data) };
                    let _ = req.respond(reply(200, m));
                } else {
                    let _ = req.respond(incomplete(s.data.len()));
                }
                return;
            }
            let start: u64 = cr.trim_start_matches("bytes ").split('-').next().and_then(|v| v.parse().ok()).unwrap_or(0);
            if start != s.data.len() as u64 {
                let _ = req.respond(incomplete(s.data.len()));
                return;
            }
            s.data.extend_from_slice(&body);
            let n = self.chunks.fetch_add(1, Ordering::SeqCst) + 1;
            if self.drop_after_chunk.load(Ordering::SeqCst) == n {
                let _ = req.respond(reply(503, json!({})));
                return;
            }
            if s.data.len() as u64 == s.total {
                let (target, meta, data) = (s.target.clone(), s.meta.clone(), s.data.clone());
                sessions.remove(sid);
                drop(sessions);
                let m = match target { Some(id) => self.update(&id, &meta, data).unwrap(), None => self.create(&meta, data) };
                let _ = req.respond(reply(200, m));
            } else {
                let _ = req.respond(incomplete(s.data.len()));
            }
            return;
        }

        // ---- uploads
        if let Some(rest) = path.strip_prefix("/upload/drive/v3/files") {
            let target = rest.strip_prefix('/').map(String::from);
            match q.get("uploadType").map(String::as_str) {
                Some("multipart") => {
                    let ct = headers.get("content-type").cloned().unwrap_or_default();
                    let boundary = ct.split("boundary=").nth(1).unwrap_or("").to_string();
                    let (meta, data) = parse_multipart(&body, &boundary);
                    let m = match &target { Some(id) => self.update(id, &meta, data), None => Some(self.create(&meta, data)) };
                    let _ = req.respond(match m { Some(m) => reply(200, m), None => reply(404, json!({"error": {"message": "File not found"}})) });
                }
                Some("resumable") => {
                    let sid = self.new_id();
                    let total = headers.get("x-upload-content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
                    let meta: Value = serde_json::from_slice(&body).unwrap_or(json!({}));
                    self.sessions.lock().unwrap().insert(sid.clone(), Session { target, meta, total, data: vec![] });
                    let loc = format!("Location: {}/upload/session/{sid}", self.url);
                    let _ = req.respond(tiny_http::Response::from_string("").with_header(loc.parse::<tiny_http::Header>().unwrap()));
                }
                _ => {
                    let _ = req.respond(reply(400, json!({})));
                }
            }
            return;
        }

        if path == "/drive/v3/about" {
            let _ = req.respond(reply(200, json!({ "user": { "emailAddress": "player@example.com" } })));
            return;
        }

        // ---- metadata API
        let id = path.strip_prefix("/drive/v3/files/").map(String::from);
        match (method.as_str(), id) {
            ("GET", None) => {
                let query = q.get("q").cloned().unwrap_or_default();
                let page_size: usize = q.get("pageSize").and_then(|v| v.parse().ok()).unwrap_or(100).min(2); // tiny pages to exercise paging
                let offset: usize = q.get("pageToken").and_then(|v| v.parse().ok()).unwrap_or(0);
                let all: Vec<Value> = self.files.lock().unwrap().iter().rev().filter(|f| Self::matches(f, &query)).map(Self::meta).collect();
                let page: Vec<Value> = all.iter().skip(offset).take(page_size).cloned().collect();
                let next = (offset + page_size < all.len()).then(|| (offset + page_size).to_string());
                let _ = req.respond(reply(200, json!({ "files": page, "nextPageToken": next })));
            }
            ("GET", Some(id)) => {
                let f = self.files.lock().unwrap().iter().find(|f| f.id == id).cloned();
                let _ = req.respond(match f {
                    None => reply(404, json!({"error": {"message": "File not found"}})),
                    Some(f) if q.get("alt").map(String::as_str) == Some("media") => tiny_http::Response::from_data(f.data).with_status_code(200).boxed_data(),
                    Some(f) => reply(200, Self::meta(&f)),
                });
            }
            ("POST", None) => {
                let meta: Value = serde_json::from_slice(&body).unwrap_or(json!({}));
                let m = self.create(&meta, vec![]);
                let _ = req.respond(reply(200, m));
            }
            ("DELETE", Some(id)) => {
                let mut files = self.files.lock().unwrap();
                let before = files.len();
                files.retain(|f| f.id != id);
                let gone = before != files.len();
                drop(files);
                let _ = req.respond(if gone { tiny_http::Response::from_string("").with_status_code(204) } else { reply(404, json!({"error": {"message": "File not found"}})) });
            }
            _ => {
                let _ = req.respond(reply(400, json!({})));
            }
        }
    }
}

trait Boxed {
    fn boxed_data(self) -> tiny_http::Response<std::io::Cursor<Vec<u8>>>;
}
impl Boxed for tiny_http::Response<std::io::Cursor<Vec<u8>>> {
    fn boxed_data(self) -> tiny_http::Response<std::io::Cursor<Vec<u8>>> {
        self
    }
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    hay.get(from..)?.windows(needle.len()).position(|w| w == needle).map(|p| p + from)
}

/// multipart/related: [JSON metadata part, media part].
fn parse_multipart(body: &[u8], boundary: &str) -> (Value, Vec<u8>) {
    let delim = format!("--{boundary}");
    let mut parts = vec![];
    let mut pos = find(body, delim.as_bytes(), 0).unwrap_or(0) + delim.len();
    while let Some(next) = find(body, delim.as_bytes(), pos) {
        let part = &body[pos..next];
        let start = find(part, b"\r\n\r\n", 0).map(|i| i + 4).unwrap_or(0);
        let end = part.len().saturating_sub(2); // trailing \r\n
        parts.push(part[start..end.max(start)].to_vec());
        pos = next + delim.len();
    }
    let meta = parts.first().and_then(|p| serde_json::from_slice(p).ok()).unwrap_or(json!({}));
    (meta, parts.get(1).cloned().unwrap_or_default())
}
