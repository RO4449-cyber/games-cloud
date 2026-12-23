//! Google OAuth 2.0 for installed apps: loopback redirect + PKCE (S256) + `state`.
//!
//! 1. `begin` binds `127.0.0.1:<ephemeral>` and builds the consent URL.
//! 2. The system browser shows Google's consent screen and redirects to the
//!    loopback listener; `wait_for_code` accepts it only with the matching `state`.
//! 3. `exchange` trades the code + PKCE verifier for tokens.
//!
//! Tokens live in the OS keychain (`google_refresh_token`, `google_access_token`).
//! The client id comes from `GOOGLE_OAUTH_CLIENT_ID` (environment, the gitignored
//! `.env` in dev builds, or baked in at build time by build.rs). Google's token
//! endpoint still wants the Desktop client's secret alongside PKCE; Google treats
//! it as non-confidential for installed apps, and it's optional here.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{AppError, AppResult};
use crate::secrets;

pub const SCOPE_APPDATA: &str = "https://www.googleapis.com/auth/drive.appdata";
pub const SCOPE_FILE: &str = "https://www.googleapis.com/auth/drive.file";

#[derive(Debug, Clone)]
pub struct OAuthClient {
    pub client_id: String,
    pub client_secret: Option<String>,
    pub auth_url: String,
    pub token_url: String,
    pub revoke_url: String,
}

fn non_empty(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().trim_matches('"').to_string()).filter(|s| !s.is_empty())
}

/// Dev builds also read the project's gitignored `.env` at runtime, so editing it
/// doesn't need a rebuild.
fn dotenv_value(var: &str) -> Option<String> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.env");
    let text = std::fs::read_to_string(path).ok()?;
    non_empty(text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == var).then(|| v.to_string())
    }))
}

fn setting(var: &str, baked: Option<&'static str>) -> Option<String> {
    non_empty(std::env::var(var).ok()).or_else(|| dotenv_value(var)).or_else(|| non_empty(baked.map(String::from)))
}

impl OAuthClient {
    pub fn load() -> AppResult<Self> {
        let client_id = setting("GOOGLE_OAUTH_CLIENT_ID", option_env!("GOOGLE_OAUTH_CLIENT_ID")).ok_or_else(|| {
            AppError::Msg(
                "Google sign-in isn't configured: set GOOGLE_OAUTH_CLIENT_ID in games-cloud/.env (see .env.example), then restart the app".into(),
            )
        })?;
        if !client_id.ends_with(".apps.googleusercontent.com") {
            return Err(AppError::Msg("GOOGLE_OAUTH_CLIENT_ID doesn't look like a Google OAuth client id (…apps.googleusercontent.com)".into()));
        }
        Ok(Self {
            client_id,
            client_secret: setting("GOOGLE_OAUTH_CLIENT_SECRET", option_env!("GOOGLE_OAUTH_CLIENT_SECRET")),
            auth_url: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token_url: "https://oauth2.googleapis.com/token".into(),
            revoke_url: "https://oauth2.googleapis.com/revoke".into(),
        })
    }
}

// ------------------------------------------------------------------ PKCE + state

fn b64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

pub fn random_token(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::rng().fill_bytes(&mut buf);
    b64url(&buf)
}

#[derive(Debug, Clone)]
pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
}

/// RFC 7636 S256: challenge = BASE64URL(SHA256(ASCII(verifier))), unpadded.
pub fn challenge_for(verifier: &str) -> String {
    b64url(&Sha256::digest(verifier.as_bytes()))
}

pub fn pkce() -> Pkce {
    // 48 random bytes → 64 URL-safe chars (RFC 7636 allows 43–128).
    let verifier = random_token(48); // 64 chars
    Pkce { challenge: challenge_for(&verifier), verifier }
}

/// Constant-time comparison so `state` checks don't leak timing.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

// ------------------------------------------------------------------ loopback flow

pub struct PendingAuth {
    listener: TcpListener,
    pub redirect_uri: String,
    pub state: String,
    pub pkce: Pkce,
    pub url: String,
}

/// Bind the loopback listener and build the consent URL.
pub fn begin(client: &OAuthClient, scopes: &[&str]) -> AppResult<PendingAuth> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    listener.set_nonblocking(true)?;
    let redirect_uri = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
    let state = random_token(24);
    let pkce = pkce();
    let mut url = url::Url::parse(&client.auth_url).map_err(|e| AppError::Msg(e.to_string()))?;
    url.query_pairs_mut()
        .append_pair("client_id", &client.client_id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", &scopes.join(" "))
        .append_pair("code_challenge", &pkce.challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", &state)
        // A refresh token, and keep earlier grants when adding drive.file later.
        .append_pair("access_type", "offline")
        .append_pair("include_granted_scopes", "true")
        .append_pair("prompt", "consent");
    Ok(PendingAuth { listener, redirect_uri, state, pkce, url: url.into() })
}

const DONE_PAGE: &str = "<!doctype html><meta charset=utf-8><title>Games Cloud</title>\
<body style=\"font:16px -apple-system,Segoe UI,sans-serif;background:#0b0d12;color:#e2e8f0;display:grid;place-items:center;height:100vh;margin:0\">\
<div style=\"text-align:center\"><h2 style=\"margin:0 0 8px\">{TITLE}</h2><p style=\"color:#8a93a8\">{BODY}</p></div>";

fn respond(stream: &mut TcpStream, status: &str, title: &str, body: &str) {
    let html = DONE_PAGE.replace("{TITLE}", title).replace("{BODY}", body);
    let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}", html.len());
}

/// Read one HTTP request head (bounded) and return the request target.
fn read_target(stream: &mut TcpStream) -> Option<String> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() < 16 * 1024 {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let head = String::from_utf8_lossy(&buf);
    let mut parts = head.lines().next()?.split_whitespace();
    (parts.next()? == "GET").then(|| parts.next().map(String::from))?
}

/// Wait for Google's redirect. Ignores stray requests (favicon, probes), rejects
/// a wrong `state`, and gives up on timeout or when `cancel` is set.
pub fn wait_for_code(p: &PendingAuth, timeout: Duration, cancel: &AtomicBool) -> AppResult<String> {
    let deadline = Instant::now() + timeout;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(AppError::Msg("Sign-in cancelled".into()));
        }
        if Instant::now() > deadline {
            return Err(AppError::Msg("Sign-in timed out — try again".into()));
        }
        let mut stream = match p.listener.accept() {
            Ok((s, _)) => s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        let Some(target) = read_target(&mut stream) else { continue };
        let Ok(url) = url::Url::parse(&format!("http://127.0.0.1{target}")) else { continue };
        if url.path() != "/" {
            respond(&mut stream, "404 Not Found", "Not found", "");
            continue;
        }
        let q: std::collections::HashMap<String, String> = url.query_pairs().into_owned().collect();
        if !q.contains_key("code") && !q.contains_key("error") {
            respond(&mut stream, "400 Bad Request", "Nothing to do here", "");
            continue;
        }
        if !q.get("state").is_some_and(|s| same(s, &p.state)) {
            respond(&mut stream, "400 Bad Request", "Sign-in rejected", "The response didn't match this sign-in attempt. Start again from Games Cloud.");
            return Err(AppError::Msg("Sign-in rejected: the response's state didn't match (possible forged redirect)".into()));
        }
        if let Some(err) = q.get("error") {
            respond(&mut stream, "200 OK", "Sign-in cancelled", "You can close this tab and return to Games Cloud.");
            return Err(AppError::Msg(if err == "access_denied" { "Google access was not granted".into() } else { format!("Google sign-in failed: {err}") }));
        }
        respond(&mut stream, "200 OK", "You're signed in", "You can close this tab and return to Games Cloud.");
        return Ok(q["code"].clone());
    }
}

// ------------------------------------------------------------------ tokens

#[derive(Debug, Clone, Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    expires_in: Option<i64>,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    scope: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AccessToken {
    pub token: String,
    pub expires_at: String, // UTC RFC 3339
    pub scope: String,
}

impl AccessToken {
    fn fresh(&self) -> bool {
        chrono::DateTime::parse_from_rfc3339(&self.expires_at).is_ok_and(|t| t > chrono::Utc::now() + chrono::Duration::seconds(60))
    }
    pub fn has_scope(&self, scope: &str) -> bool {
        self.scope.split_whitespace().any(|s| s == scope)
    }
}

fn token_error(resp: reqwest::blocking::Response) -> AppError {
    let status = resp.status();
    let body: serde_json::Value = resp.json().unwrap_or_default();
    let code = body["error"].as_str().unwrap_or("unknown_error");
    if code == "invalid_grant" {
        return AppError::Msg("Google access was revoked or expired — sign in again".into());
    }
    AppError::Msg(format!("Google token request failed ({status}): {code}"))
}

fn post_token(http: &reqwest::blocking::Client, client: &OAuthClient, form: &[(&str, &str)]) -> AppResult<TokenResponse> {
    let mut form: Vec<(&str, &str)> = form.to_vec();
    form.push(("client_id", &client.client_id));
    if let Some(s) = &client.client_secret {
        form.push(("client_secret", s));
    }
    let resp = http.post(&client.token_url).form(&form).send().map_err(net)?;
    if !resp.status().is_success() {
        return Err(token_error(resp));
    }
    resp.json().map_err(net)
}

pub fn net(e: reqwest::Error) -> AppError {
    AppError::Msg(format!("Network error: {e}"))
}

fn to_access(t: &TokenResponse, fallback_scope: &str) -> AccessToken {
    AccessToken {
        token: t.access_token.clone(),
        expires_at: (chrono::Utc::now() + chrono::Duration::seconds(t.expires_in.unwrap_or(3600))).to_rfc3339(),
        scope: t.scope.clone().unwrap_or_else(|| fallback_scope.to_string()),
    }
}

/// Code → tokens. Returns the access token and the refresh token.
pub fn exchange(http: &reqwest::blocking::Client, client: &OAuthClient, code: &str, p: &PendingAuth) -> AppResult<(AccessToken, String)> {
    let t = post_token(
        http,
        client,
        &[("grant_type", "authorization_code"), ("code", code), ("code_verifier", &p.pkce.verifier), ("redirect_uri", &p.redirect_uri)],
    )?;
    let refresh = t.refresh_token.clone().ok_or_else(|| AppError::Msg("Google didn't return a refresh token — remove Games Cloud's access at myaccount.google.com/permissions and sign in again".into()))?;
    Ok((to_access(&t, ""), refresh))
}

pub fn refresh(http: &reqwest::blocking::Client, client: &OAuthClient, refresh_token: &str, prev_scope: &str) -> AppResult<AccessToken> {
    let t = post_token(http, client, &[("grant_type", "refresh_token"), ("refresh_token", refresh_token)])?;
    Ok(to_access(&t, prev_scope))
}

pub fn revoke(http: &reqwest::blocking::Client, client: &OAuthClient, token: &str) {
    let _ = http.post(&client.revoke_url).form(&[("token", token)]).send();
}

// ------------------------------------------------------------------ token storage

pub trait TokenStore: Send + Sync {
    fn load(&self) -> AppResult<(Option<AccessToken>, Option<String>)>;
    fn save(&self, access: &AccessToken, refresh: Option<&str>) -> AppResult<()>;
    fn clear(&self) -> AppResult<()>;
}

/// The refresh token lives in the OS keychain. The access token lasts an hour, so it is
/// kept in memory only: one keychain item to unlock instead of two, and one less secret at rest.
pub struct KeyringStore;

static ACCESS: Mutex<Option<AccessToken>> = Mutex::new(None);

/// The access token held in memory, if any. Never touches the keychain.
pub fn cached_access() -> Option<AccessToken> {
    ACCESS.lock().ok()?.clone()
}

impl TokenStore for KeyringStore {
    fn load(&self) -> AppResult<(Option<AccessToken>, Option<String>)> {
        Ok((cached_access(), secrets::get("google_refresh_token")?))
    }
    fn save(&self, access: &AccessToken, refresh: Option<&str>) -> AppResult<()> {
        *ACCESS.lock().map_err(|_| AppError::Msg("token cache poisoned".into()))? = Some(access.clone());
        if let Some(r) = refresh {
            secrets::set("google_refresh_token", r)?;
        }
        Ok(())
    }
    fn clear(&self) -> AppResult<()> {
        *ACCESS.lock().map_err(|_| AppError::Msg("token cache poisoned".into()))? = None;
        // Written by versions that kept it in the keychain.
        secrets::delete("google_access_token")?;
        secrets::delete("google_refresh_token")
    }
}

/// Something that can hand out a valid bearer token.
pub trait TokenSource: Send + Sync {
    /// `force` skips the cached token (after a 401).
    fn token(&self, force: bool) -> AppResult<String>;
    fn scope(&self) -> String;
}

/// Refreshes the access token from the stored refresh token when needed.
pub struct GoogleAuth {
    client: OAuthClient,
    store: Box<dyn TokenStore>,
    http: reqwest::blocking::Client,
    cache: Mutex<Option<AccessToken>>,
}

impl GoogleAuth {
    pub fn new(client: OAuthClient, store: Box<dyn TokenStore>) -> Self {
        Self { client, store, http: http_client(), cache: Mutex::new(None) }
    }
}

pub fn http_client() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .user_agent(concat!("GamesCloud/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(600))
        .build()
        .expect("http client")
}

impl TokenSource for GoogleAuth {
    fn token(&self, force: bool) -> AppResult<String> {
        let mut cache = self.cache.lock().map_err(|_| AppError::Msg("token cache poisoned".into()))?;
        if !force {
            if let Some(t) = cache.as_ref().filter(|t| t.fresh()) {
                return Ok(t.token.clone());
            }
        }
        let (stored, refresh_token) = self.store.load()?;
        if !force {
            if let Some(t) = stored.as_ref().filter(|t| t.fresh()) {
                *cache = Some(t.clone());
                return Ok(t.token.clone());
            }
        }
        let refresh_token = refresh_token.ok_or_else(|| AppError::Msg("Not signed in to Google".into()))?;
        let prev_scope = stored.map(|t| t.scope).unwrap_or_default();
        let t = refresh(&self.http, &self.client, &refresh_token, &prev_scope)?;
        self.store.save(&t, None)?;
        *cache = Some(t.clone());
        Ok(t.token)
    }
    fn scope(&self) -> String {
        self.cache.lock().ok().and_then(|c| c.as_ref().map(|t| t.scope.clone())).or_else(|| self.store.load().ok()?.0.map(|t| t.scope)).unwrap_or_default()
    }
}

/// Fixed token, for tests and the fake Drive server.
#[cfg(test)]
pub struct StaticToken(pub Mutex<Vec<String>>);

#[cfg(test)]
impl TokenSource for StaticToken {
    /// Pops a new token on `force`, to test the 401 → refresh path.
    fn token(&self, force: bool) -> AppResult<String> {
        let mut v = self.0.lock().unwrap();
        if force && v.len() > 1 {
            v.remove(0);
        }
        Ok(v[0].clone())
    }
    fn scope(&self) -> String {
        format!("{SCOPE_APPDATA} {SCOPE_FILE}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    pub struct MemStore(pub Mutex<(Option<AccessToken>, Option<String>)>);
    impl TokenStore for MemStore {
        fn load(&self) -> AppResult<(Option<AccessToken>, Option<String>)> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn save(&self, a: &AccessToken, r: Option<&str>) -> AppResult<()> {
            let mut g = self.0.lock().unwrap();
            g.0 = Some(a.clone());
            if let Some(r) = r {
                g.1 = Some(r.into());
            }
            Ok(())
        }
        fn clear(&self) -> AppResult<()> {
            *self.0.lock().unwrap() = (None, None);
            Ok(())
        }
    }

    fn client(token_url: &str) -> OAuthClient {
        OAuthClient {
            client_id: "123-abc.apps.googleusercontent.com".into(),
            client_secret: Some("not-really-secret".into()),
            auth_url: "https://accounts.example/auth".into(),
            token_url: token_url.into(),
            revoke_url: format!("{token_url}/revoke"),
        }
    }

    #[test]
    fn pkce_s256_matches_reference_and_is_random() {
        // Reference value computed independently with Python's hashlib + base64.urlsafe_b64encode.
        assert_eq!(challenge_for("dBjftJeZ4CVP-mJ92K9fe5wPYHZkSv8XLVCO-HdDBxM"), "oJHUmRVGYKxYECpwDQYiykFZoj26nafLzU1n9uguIfQ");
        let (a, b) = (pkce(), pkce());
        assert_ne!(a.verifier, b.verifier);
        assert!((43..=128).contains(&a.verifier.len()));
        assert!(a.verifier.chars().all(|c| c.is_ascii_alphanumeric() || "-._~".contains(c)), "RFC 7636 unreserved chars only");
        assert_eq!(a.challenge, challenge_for(&a.verifier));
        assert!(!a.challenge.contains('='));
    }

    #[test]
    fn consent_url_carries_pkce_state_and_loopback() {
        let p = begin(&client("http://unused"), &[SCOPE_APPDATA]).unwrap();
        let url = url::Url::parse(&p.url).unwrap();
        let q: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(q["code_challenge_method"], "S256");
        assert_eq!(q["code_challenge"], p.pkce.challenge);
        assert_eq!(q["state"], p.state);
        assert_eq!(q["scope"], SCOPE_APPDATA);
        assert!(q["redirect_uri"].starts_with("http://127.0.0.1:"));
        assert_eq!(q["access_type"], "offline");
        assert!(!q.contains_key("client_secret"), "the secret never goes in the browser URL");
    }

    fn hit(redirect: &str, query: &str) -> String {
        let port = redirect.rsplit(':').next().unwrap();
        let mut s = TcpStream::connect(("127.0.0.1", port.parse::<u16>().unwrap())).unwrap();
        write!(s, "GET {query} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        out
    }

    #[test]
    fn loopback_accepts_matching_state_and_ignores_noise() {
        let p = Arc::new(begin(&client("http://unused"), &[SCOPE_APPDATA]).unwrap());
        let (redirect, state) = (p.redirect_uri.clone(), p.state.clone());
        let browser = std::thread::spawn(move || {
            assert!(hit(&redirect, "/favicon.ico").starts_with("HTTP/1.1 404"));
            hit(&redirect, &format!("/?state={state}&code=4%2F0AbC&scope=x"))
        });
        let code = wait_for_code(&p, Duration::from_secs(5), &AtomicBool::new(false)).unwrap();
        assert_eq!(code, "4/0AbC");
        assert!(browser.join().unwrap().contains("You're signed in"));
    }

    #[test]
    fn loopback_rejects_wrong_state_denial_and_honours_cancel() {
        let p = Arc::new(begin(&client("http://unused"), &[SCOPE_APPDATA]).unwrap());
        let r = p.redirect_uri.clone();
        let t = std::thread::spawn(move || hit(&r, "/?state=forged&code=evil"));
        let err = wait_for_code(&p, Duration::from_secs(5), &AtomicBool::new(false)).unwrap_err().to_string();
        assert!(err.contains("state"), "{err}");
        assert!(t.join().unwrap().contains("Sign-in rejected"));

        let p = Arc::new(begin(&client("http://unused"), &[SCOPE_APPDATA]).unwrap());
        let (r, st) = (p.redirect_uri.clone(), p.state.clone());
        let t = std::thread::spawn(move || hit(&r, &format!("/?state={st}&error=access_denied")));
        assert!(wait_for_code(&p, Duration::from_secs(5), &AtomicBool::new(false)).unwrap_err().to_string().contains("not granted"));
        t.join().unwrap();

        let p = begin(&client("http://unused"), &[SCOPE_APPDATA]).unwrap();
        assert!(wait_for_code(&p, Duration::from_secs(5), &AtomicBool::new(true)).unwrap_err().to_string().contains("cancelled"));
    }

    /// Minimal token endpoint: checks the PKCE verifier against the challenge it was given.
    fn token_server(expected_challenge: String) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}/token", server.server_addr().to_ip().unwrap());
        let h = std::thread::spawn(move || {
            let mut grants = vec![];
            for _ in 0..3 {
                let mut req = server.recv().unwrap();
                let mut body = String::new();
                req.as_reader().read_to_string(&mut body).unwrap();
                let f: std::collections::HashMap<String, String> = url::form_urlencoded::parse(body.as_bytes()).into_owned().collect();
                grants.push(f["grant_type"].clone());
                let resp = match f["grant_type"].as_str() {
                    "authorization_code" if challenge_for(&f["code_verifier"]) == expected_challenge && f["code"] == "good" => {
                        r#"{"access_token":"at-1","expires_in":3599,"refresh_token":"rt-1","scope":"https://www.googleapis.com/auth/drive.appdata","token_type":"Bearer"}"#
                    }
                    "refresh_token" if f["refresh_token"] == "rt-1" => r#"{"access_token":"at-2","expires_in":3599,"token_type":"Bearer"}"#,
                    _ => {
                        req.respond(tiny_http::Response::from_string(r#"{"error":"invalid_grant"}"#).with_status_code(400)).unwrap();
                        continue;
                    }
                };
                req.respond(tiny_http::Response::from_string(resp)).unwrap();
            }
            grants
        });
        (url, h)
    }

    #[test]
    fn exchange_refresh_and_invalid_grant() {
        let c0 = client("http://placeholder");
        let p = begin(&c0, &[SCOPE_APPDATA]).unwrap();
        let (url, server) = token_server(p.pkce.challenge.clone());
        let c = client(&url);
        let http = http_client();

        let (access, refresh_token) = exchange(&http, &c, "good", &p).unwrap();
        assert_eq!((access.token.as_str(), refresh_token.as_str()), ("at-1", "rt-1"));
        assert!(access.has_scope(SCOPE_APPDATA) && !access.has_scope(SCOPE_FILE));

        // Expired access token → GoogleAuth refreshes and keeps the granted scope.
        let stale = AccessToken { token: "at-1".into(), expires_at: "2000-01-01T00:00:00+00:00".into(), scope: access.scope.clone() };
        let auth = GoogleAuth::new(c.clone(), Box::new(MemStore(Mutex::new((Some(stale), Some("rt-1".into()))))));
        assert_eq!(auth.token(false).unwrap(), "at-2");
        assert_eq!(auth.token(false).unwrap(), "at-2", "cached");
        assert!(auth.scope().contains("drive.appdata"));

        let err = exchange(&http, &c, "bad", &p).unwrap_err().to_string();
        assert!(err.contains("sign in again"), "{err}");
        assert_eq!(server.join().unwrap(), ["authorization_code", "refresh_token", "authorization_code"]);
    }

    #[test]
    fn client_config_loads_from_env_or_dotenv() {
        // In this repo the gitignored .env (or the build environment) provides it;
        // without either, the error must say exactly what to set.
        match OAuthClient::load() {
            Ok(c) => assert!(c.client_id.ends_with(".apps.googleusercontent.com")),
            Err(e) => assert!(e.to_string().contains("GOOGLE_OAUTH_CLIENT_ID"), "{e}"),
        }
    }
}
