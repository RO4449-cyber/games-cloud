//! Multi-provider AI client for the Crash Doctor (bring your own key, or local Ollama).
//!
//! - Anthropic (Claude): the official `anthropic` SDK, structured output, server-side
//!   refusal fallback.
//! - OpenAI: Chat Completions with a strict JSON schema.
//! - Google Gemini: `generateContent` in JSON mode.
//! - Ollama: `/api/chat` with a JSON schema `format`, on this machine.
//!
//! API keys come from the OS keychain in the command layer and are passed in here;
//! they never reach SQLite or the frontend. The payload is redacted before it gets here.

use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::settings::AiProvider;

// ------------------------------------------------------------------ result types

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FixKind {
    /// Replace `find` with `replace` in the config file `file_id`.
    ConfigEdit,
    /// Replace the game's launch arguments with `launch_args`.
    LaunchArgs,
    /// Set environment variable `env_key` to `env_value` (empty value removes it).
    EnvVar,
    /// Switch the Wine graphics backend to `graphics_backend`.
    GraphicsBackend,
    /// Restore the newest save snapshot taken before the crash.
    RestoreSnapshot,
    /// Steps the user follows by hand (`steps`).
    Manual,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Cause {
    pub title: String,
    pub detail: String,
    /// A short quote from the logs that supports this cause.
    pub evidence: String,
}

/// One proposed fix. Every field is always present; fields that don't apply to
/// `kind` are empty strings, which keeps the schema valid for every provider.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Fix {
    pub kind: FixKind,
    pub title: String,
    pub rationale: String,
    pub risk: Risk,
    /// config_edit: the id of a config file from the report, e.g. `config-0`.
    pub file_id: String,
    /// config_edit: exact text copied from that file.
    pub find: String,
    /// config_edit: its replacement.
    pub replace: String,
    /// launch_args: the complete new argument string.
    pub launch_args: String,
    pub env_key: String,
    pub env_value: String,
    /// graphics_backend: d3dmetal, dxvk, dxmt or wined3d.
    pub graphics_backend: String,
    /// manual: steps in order.
    pub steps: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Diagnosis {
    pub summary: String,
    pub confidence: Confidence,
    pub causes: Vec<Cause>,
    pub fixes: Vec<Fix>,
}

// ------------------------------------------------------------------ config

#[derive(Debug, Clone)]
pub struct AiConfig {
    pub provider: AiProvider,
    pub model: String,
    pub api_key: Option<String>,
    pub ollama_url: String,
    /// Overrides the provider's API host (tests).
    pub base_url: Option<String>,
}

pub fn default_model(p: &AiProvider) -> &'static str {
    match p {
        AiProvider::Anthropic => "claude-opus-5-5",
        AiProvider::Openai => "gpt-5",
        AiProvider::Gemini => "gemini-2.5-flash",
        AiProvider::Ollama | AiProvider::None => "",
    }
}

pub fn is_local(p: &AiProvider) -> bool {
    matches!(p, AiProvider::Ollama)
}

pub fn key_name(p: &AiProvider) -> Option<&'static str> {
    match p {
        AiProvider::Openai => Some("openai_api_key"),
        AiProvider::Anthropic => Some("anthropic_api_key"),
        AiProvider::Gemini => Some("gemini_api_key"),
        _ => None,
    }
}

/// Ollama runs on this machine (or the user's LAN): only plain http(s) URLs.
pub fn validate_ollama_url(u: &str) -> AppResult<url::Url> {
    let url = url::Url::parse(u.trim()).map_err(|_| AppError::Msg("The Ollama URL isn't valid (e.g. http://localhost:11434)".into()))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(AppError::Msg("The Ollama URL must start with http:// or https://".into()));
    }
    Ok(url)
}

pub const SYSTEM_PROMPT: &str = "You are the Crash Doctor inside Games Cloud, a game launcher for macOS and Windows that also runs Windows games through Wine, CrossOver and Whisky (graphics via D3DMetal, DXVK, DXMT or WineD3D).

You receive a crash report: session facts, system details, and excerpts of logs and config files, each tagged with an id like [session-log], [log-0] or [config-1]. Placeholders such as <user>, <email> and <redacted> stand for information removed for privacy; treat them as ordinary values.

Diagnose the most likely causes of the crash, citing short evidence quoted from the logs, and propose at most five fixes, safest first. Each fix uses one kind:
- config_edit: change one config file. file_id must be the id of a config file included in the report; find must be text copied exactly from that file, including its line; replace is the new text. Keep edits minimal.
- launch_args: launch_args is the complete new argument string for the game.
- env_var: set env_key to env_value (an empty env_value removes the variable). Never use PATH, HOME, WINEPREFIX, or DYLD_ / LD_ variables.
- graphics_backend: graphics_backend is d3dmetal, dxvk, dxmt or wined3d. Only for games run through Wine/CrossOver/Whisky.
- restore_snapshot: restore the newest save backup taken before this session. Only when the evidence points to corrupted save data.
- manual: steps the player follows by hand, such as updating drivers or verifying game files.
Fill fields that don't apply to a fix's kind with empty strings (steps: an empty list). Rate each fix's risk. Never suggest bypassing DRM or anti-cheat. If the logs don't show a clear cause, say so in the summary, use low confidence, and prefer manual steps.";

// ------------------------------------------------------------------ schema & parsing

/// The JSON schema of [`Diagnosis`] for OpenAI / Ollama: strict-mode compatible
/// (every property required, no extra properties).
pub fn diagnosis_schema() -> serde_json::Value {
    let mut v = serde_json::to_value(schemars::schema_for!(Diagnosis)).unwrap_or_default();
    if let Some(o) = v.as_object_mut() {
        o.remove("$schema");
        o.remove("title");
    }
    fn walk(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(o) => {
                o.remove("format");
                if o.get("type").and_then(|t| t.as_str()) == Some("object") {
                    if let Some(props) = o.get("properties").and_then(|p| p.as_object()) {
                        let req: Vec<serde_json::Value> = props.keys().cloned().map(serde_json::Value::String).collect();
                        o.insert("required".into(), req.into());
                    }
                    o.insert("additionalProperties".into(), false.into());
                }
                for (_, c) in o.iter_mut() {
                    walk(c);
                }
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(walk),
            _ => {}
        }
    }
    walk(&mut v);
    v
}

/// Parse model text that should be JSON, tolerating code fences and prose around it.
pub fn parse_diagnosis(text: &str) -> AppResult<Diagnosis> {
    let t = text.trim();
    if let Ok(d) = serde_json::from_str::<Diagnosis>(t) {
        return Ok(d);
    }
    let (start, end) = (t.find('{'), t.rfind('}'));
    if let (Some(s), Some(e)) = (start, end) {
        if e > s {
            if let Ok(d) = serde_json::from_str::<Diagnosis>(&t[s..=e]) {
                return Ok(d);
            }
            // Lenient pass for local models: missing fields get defaults.
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&t[s..=e]) {
                if let Some(d) = lenient(&v) {
                    return Ok(d);
                }
            }
        }
    }
    Err(AppError::Msg("The AI's answer wasn't a valid diagnosis. Try again, or pick a larger model.".into()))
}

fn lenient(v: &serde_json::Value) -> Option<Diagnosis> {
    let s = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string();
    let summary = s(v, "summary");
    if summary.is_empty() {
        return None;
    }
    let en = |v: &serde_json::Value, k: &str| -> String { s(v, k).to_lowercase() };
    let causes = v.get("causes")?.as_array().map(|a| a.iter().map(|c| Cause { title: s(c, "title"), detail: s(c, "detail"), evidence: s(c, "evidence") }).collect()).unwrap_or_default();
    let fixes = v
        .get("fixes")
        .and_then(|f| f.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|f| {
                    let kind = serde_json::from_value::<FixKind>(serde_json::Value::String(en(f, "kind"))).ok()?;
                    Some(Fix {
                        kind,
                        title: s(f, "title"),
                        rationale: s(f, "rationale"),
                        risk: serde_json::from_value(serde_json::Value::String(en(f, "risk"))).unwrap_or(Risk::Medium),
                        file_id: s(f, "fileId"),
                        find: s(f, "find"),
                        replace: s(f, "replace"),
                        launch_args: s(f, "launchArgs"),
                        env_key: s(f, "envKey"),
                        env_value: s(f, "envValue"),
                        graphics_backend: s(f, "graphicsBackend"),
                        steps: f.get("steps").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Diagnosis {
        summary,
        confidence: serde_json::from_value(serde_json::Value::String(en(v, "confidence"))).unwrap_or(Confidence::Low),
        causes,
        fixes,
    })
}

fn user_prompt(payload: &str) -> String {
    format!("Here is the crash report.\n\n{payload}\n\nAnswer with the diagnosis as JSON.")
}

// ------------------------------------------------------------------ dispatch

/// Diagnose a crash. Returns the diagnosis and the model that answered.
pub async fn diagnose(cfg: &AiConfig, payload: &str) -> AppResult<(Diagnosis, String)> {
    let model = if cfg.model.trim().is_empty() { default_model(&cfg.provider).to_string() } else { cfg.model.trim().to_string() };
    match cfg.provider {
        AiProvider::None => Err(AppError::Msg("Choose an AI provider in Settings → AI Crash Doctor first".into())),
        AiProvider::Anthropic => anthropic(cfg, &model, payload, None).await,
        AiProvider::Openai => openai(cfg, &model, payload).await,
        AiProvider::Gemini => gemini(cfg, &model, payload).await,
        AiProvider::Ollama => ollama(cfg, &model, payload).await,
    }
}

fn key<'a>(cfg: &'a AiConfig, provider: &str) -> AppResult<&'a str> {
    cfg.api_key
        .as_deref()
        .filter(|k| !k.trim().is_empty())
        .ok_or_else(|| AppError::Msg(format!("Add your {provider} API key in Settings → AI Crash Doctor")))
}

fn http() -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(180))
        .connect_timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| AppError::Msg(e.to_string()))
}

/// Map an HTTP failure to a message a player can act on.
fn status_error(provider: &str, status: reqwest::StatusCode, body: &str) -> AppError {
    let detail = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.pointer("/error/message").and_then(|m| m.as_str()).map(str::to_string))
        .unwrap_or_default();
    let msg = match status.as_u16() {
        400 if detail.to_lowercase().contains("model") => format!("{provider} doesn't recognise the model — check the model name in Settings. {detail}"),
        401 | 403 => format!("{provider} rejected the API key — update it in Settings → AI Crash Doctor"),
        404 => format!("{provider} couldn't find that model — check the model name in Settings"),
        429 => format!("{provider} is rate limiting requests (or the account is out of credit). Try again shortly."),
        500..=599 => format!("{provider} is having trouble right now ({status}). Try again shortly."),
        _ => format!("{provider} returned {status}. {detail}"),
    };
    AppError::Msg(msg.trim().to_string())
}

fn conn_error(provider: &str, e: reqwest::Error) -> AppError {
    if e.is_timeout() {
        AppError::Msg(format!("{provider} took too long to answer. Try again."))
    } else {
        AppError::Msg(format!("Network error: couldn't reach {provider}"))
    }
}

// ------------------------------------------------------------------ Anthropic (official SDK)

async fn anthropic(cfg: &AiConfig, model: &str, payload: &str, http_client: Option<anthropic::transport::SharedHttpClient>) -> AppResult<(Diagnosis, String)> {
    use anthropic::types::beta::messages::{BetaEffortLevel, BetaFallbacksParam, BetaJsonOutputFormat, BetaMessageParam, BetaOutputConfig, BetaStopReason, MessageCreateParams};

    let key = key(cfg, "Anthropic")?;
    let mut builder = anthropic::Client::builder().api_key(key).timeout(Duration::from_secs(300));
    if let Some(b) = &cfg.base_url {
        builder = builder.base_url(b.clone());
    }
    if let Some(h) = http_client {
        builder = builder.http_client(h);
    }
    let client = builder.build().map_err(|e| AppError::Msg(format!("Anthropic client: {e}")))?;

    let params = MessageCreateParams::new(model, [BetaMessageParam::user(user_prompt(payload))], 16000)
        .system(SYSTEM_PROMPT)
        .output_config(BetaOutputConfig::new().format(BetaJsonOutputFormat::for_type::<Diagnosis>()).effort(BetaEffortLevel::High))
        // If Claude declines, the API retries on its default fallback model.
        .add_beta("server-side-fallback-2026-07-01")
        .fallbacks(BetaFallbacksParam::Default);

    let message = client.beta().messages().create(params).await.map_err(anthropic_error)?;
    match message.stop_reason {
        Some(BetaStopReason::Refusal) => return Err(AppError::Msg("Claude declined to analyze this report.".into())),
        Some(BetaStopReason::MaxTokens) => return Err(AppError::Msg("Claude's answer was cut off. Try again.".into())),
        _ => {}
    }
    let used = message.model.to_string();
    let d = message.parse_output::<Diagnosis>().map_err(|e| AppError::Msg(format!("Claude's answer wasn't a valid diagnosis: {e}")))?;
    Ok((d, used))
}

fn anthropic_error(e: anthropic::CallError) -> AppError {
    use anthropic::{ApiErrorKind, CallError};
    match e {
        CallError::Api(err) => match err.kind() {
            ApiErrorKind::Authentication | ApiErrorKind::PermissionDenied => AppError::Msg("Anthropic rejected the API key — update it in Settings → AI Crash Doctor".into()),
            ApiErrorKind::NotFound => AppError::Msg("Anthropic couldn't find that model — check the model name in Settings".into()),
            ApiErrorKind::RateLimit => AppError::Msg("Anthropic is rate limiting requests. Try again shortly.".into()),
            ApiErrorKind::BadRequest => AppError::Msg(format!("Anthropic refused the request: {err}")),
            _ => AppError::Msg(format!("Anthropic error: {err}")),
        },
        CallError::Timeout(_) => AppError::Msg("Anthropic took too long to answer. Try again.".into()),
        CallError::Connection(_) => AppError::Msg("Network error: couldn't reach Anthropic".into()),
        other => AppError::Msg(format!("Anthropic error: {other}")),
    }
}

// ------------------------------------------------------------------ OpenAI

async fn openai(cfg: &AiConfig, model: &str, payload: &str) -> AppResult<(Diagnosis, String)> {
    let key = key(cfg, "OpenAI")?;
    let base = cfg.base_url.clone().unwrap_or_else(|| "https://api.openai.com".into());
    let body = serde_json::json!({
        "model": model,
        "messages": [
            { "role": "system", "content": SYSTEM_PROMPT },
            { "role": "user", "content": user_prompt(payload) }
        ],
        "response_format": {
            "type": "json_schema",
            "json_schema": { "name": "crash_diagnosis", "strict": true, "schema": diagnosis_schema() }
        }
    });
    let resp = http()?.post(format!("{base}/v1/chat/completions")).bearer_auth(key).json(&body).send().await.map_err(|e| conn_error("OpenAI", e))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| conn_error("OpenAI", e))?;
    if !status.is_success() {
        return Err(status_error("OpenAI", status, &text));
    }
    let v: serde_json::Value = serde_json::from_str(&text)?;
    let msg = &v["choices"][0]["message"];
    if let Some(r) = msg["refusal"].as_str().filter(|r| !r.is_empty()) {
        return Err(AppError::Msg(format!("OpenAI declined: {r}")));
    }
    let content = msg["content"].as_str().ok_or_else(|| AppError::Msg("OpenAI returned an empty answer".into()))?;
    Ok((parse_diagnosis(content)?, v["model"].as_str().unwrap_or(model).to_string()))
}

// ------------------------------------------------------------------ Gemini

async fn gemini(cfg: &AiConfig, model: &str, payload: &str) -> AppResult<(Diagnosis, String)> {
    let key = key(cfg, "Gemini")?;
    let base = cfg.base_url.clone().unwrap_or_else(|| "https://generativelanguage.googleapis.com".into());
    if !model.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_')) {
        return Err(AppError::Msg("That Gemini model name isn't valid".into()));
    }
    let schema = serde_json::to_string(&diagnosis_schema())?;
    let body = serde_json::json!({
        "systemInstruction": { "parts": [{ "text": format!("{SYSTEM_PROMPT}\n\nReply with JSON only, matching this JSON schema:\n{schema}") }] },
        "contents": [{ "role": "user", "parts": [{ "text": user_prompt(payload) }] }],
        "generationConfig": { "responseMimeType": "application/json" }
    });
    let resp = http()?
        .post(format!("{base}/v1beta/models/{model}:generateContent"))
        .header("x-goog-api-key", key)
        .json(&body)
        .send()
        .await
        .map_err(|e| conn_error("Gemini", e))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| conn_error("Gemini", e))?;
    if !status.is_success() {
        return Err(status_error("Gemini", status, &text));
    }
    let v: serde_json::Value = serde_json::from_str(&text)?;
    if let Some(r) = v.pointer("/promptFeedback/blockReason").and_then(|r| r.as_str()) {
        return Err(AppError::Msg(format!("Gemini blocked the request ({r})")));
    }
    let out: String = v
        .pointer("/candidates/0/content/parts")
        .and_then(|p| p.as_array())
        .map(|parts| parts.iter().filter_map(|p| p["text"].as_str()).collect())
        .unwrap_or_default();
    if out.is_empty() {
        return Err(AppError::Msg("Gemini returned an empty answer".into()));
    }
    Ok((parse_diagnosis(&out)?, model.to_string()))
}

// ------------------------------------------------------------------ Ollama

pub async fn ollama_models(url: &str) -> AppResult<Vec<String>> {
    let base = validate_ollama_url(url)?;
    let resp = http()?
        .get(base.join("api/tags").map_err(|e| AppError::Msg(e.to_string()))?)
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .map_err(|_| AppError::Msg(format!("Ollama isn't running at {} — start it, or check the URL in Settings", base.as_str().trim_end_matches('/'))))?;
    let v: serde_json::Value = resp.json().await.map_err(|e| AppError::Msg(e.to_string()))?;
    Ok(v["models"].as_array().map(|a| a.iter().filter_map(|m| m["name"].as_str().map(str::to_string)).collect()).unwrap_or_default())
}

async fn ollama(cfg: &AiConfig, model: &str, payload: &str) -> AppResult<(Diagnosis, String)> {
    let base = validate_ollama_url(&cfg.ollama_url)?;
    let model = if model.is_empty() {
        ollama_models(base.as_str()).await?.into_iter().next().ok_or_else(|| AppError::Msg("No Ollama models are installed — run `ollama pull llama3.1` first".into()))?
    } else {
        model.to_string()
    };
    let body = serde_json::json!({
        "model": model,
        "stream": false,
        "format": diagnosis_schema(),
        "options": { "temperature": 0.2, "num_ctx": 32768 },
        "messages": [
            { "role": "system", "content": SYSTEM_PROMPT },
            { "role": "user", "content": user_prompt(payload) }
        ]
    });
    let resp = http()?
        .post(base.join("api/chat").map_err(|e| AppError::Msg(e.to_string()))?)
        .timeout(Duration::from_secs(600))
        .json(&body)
        .send()
        .await
        .map_err(|e| if e.is_timeout() { AppError::Msg("Ollama took too long to answer".into()) } else { AppError::Msg(format!("Ollama isn't running at {} — start it, or check the URL in Settings", base.as_str().trim_end_matches('/'))) })?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| conn_error("Ollama", e))?;
    if !status.is_success() {
        let detail = serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|v| v["error"].as_str().map(str::to_string)).unwrap_or(text);
        return Err(AppError::Msg(format!("Ollama: {detail}")));
    }
    let v: serde_json::Value = serde_json::from_str(&text)?;
    let content = v["message"]["content"].as_str().ok_or_else(|| AppError::Msg("Ollama returned an empty answer".into()))?;
    Ok((parse_diagnosis(content)?, model))
}

// ------------------------------------------------------------------ tests

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    pub fn sample_json() -> serde_json::Value {
        serde_json::json!({
            "summary": "DXVK failed to create a D3D11 device.",
            "confidence": "high",
            "causes": [{ "title": "Missing Vulkan", "detail": "MoltenVK not found", "evidence": "err: vkCreateInstance failed" }],
            "fixes": [{
                "kind": "graphics_backend", "title": "Use D3DMetal", "rationale": "DXVK can't start", "risk": "low",
                "fileId": "", "find": "", "replace": "", "launchArgs": "", "envKey": "", "envValue": "",
                "graphicsBackend": "d3dmetal", "steps": []
            }]
        })
    }

    /// A one-shot HTTP server that records the request body and replies with `reply`.
    /// (url, auth header, body) per request.
    type Seen = Arc<Mutex<Vec<(String, String, String)>>>;

    fn serve(status: u16, reply: String) -> (String, Seen) {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let addr = format!("http://{}", server.server_addr().to_ip().unwrap());
        let seen = Arc::new(Mutex::new(vec![]));
        let s2 = seen.clone();
        std::thread::spawn(move || {
            if let Ok(mut req) = server.recv() {
                let mut body = String::new();
                req.as_reader().read_to_string(&mut body).unwrap();
                let auth = req.headers().iter().find(|h| h.field.equiv("authorization") || h.field.equiv("x-goog-api-key")).map(|h| h.value.to_string()).unwrap_or_default();
                s2.lock().unwrap().push((req.url().to_string(), auth, body));
                let resp = tiny_http::Response::from_string(reply).with_status_code(status).with_header("Content-Type: application/json".parse::<tiny_http::Header>().unwrap());
                let _ = req.respond(resp);
            }
        });
        (addr, seen)
    }

    fn cfg(provider: AiProvider, base: Option<String>) -> AiConfig {
        AiConfig { provider, model: String::new(), api_key: Some("test-key-123".into()), ollama_url: base.clone().unwrap_or_default(), base_url: base }
    }

    fn run<F: std::future::Future>(f: F) -> F::Output {
        tauri::async_runtime::block_on(f)
    }

    #[test]
    fn schema_is_strict() {
        let s = diagnosis_schema();
        let text = s.to_string();
        assert!(!text.contains("$schema"));
        let fix = &s["$defs"]["Fix"];
        assert_eq!(fix["additionalProperties"], false);
        assert_eq!(fix["required"].as_array().unwrap().len(), fix["properties"].as_object().unwrap().len());
        assert!(fix["properties"]["fileId"].is_object());
    }

    #[test]
    fn parses_fenced_and_lenient_json() {
        let j = sample_json().to_string();
        assert_eq!(parse_diagnosis(&format!("```json\n{j}\n```")).unwrap().fixes[0].kind, FixKind::GraphicsBackend);
        let d = parse_diagnosis(r#"{"summary":"x","confidence":"HIGH","causes":[],"fixes":[{"kind":"manual","title":"t","steps":["a"]},{"kind":"teleport"}]}"#).unwrap();
        assert_eq!(d.confidence, Confidence::High);
        assert_eq!(d.fixes.len(), 1, "unknown fix kinds are dropped");
        assert!(parse_diagnosis("I think it crashed").is_err());
    }

    #[test]
    fn openai_strict_schema_and_auth() {
        let reply = serde_json::json!({ "model": "gpt-5", "choices": [{ "message": { "content": sample_json().to_string() } }] });
        let (base, seen) = serve(200, reply.to_string());
        let (d, model) = run(diagnose(&cfg(AiProvider::Openai, Some(base)), "PAYLOAD")).unwrap();
        assert_eq!(model, "gpt-5");
        assert_eq!(d.fixes[0].graphics_backend, "d3dmetal");
        let (url, auth, body) = seen.lock().unwrap()[0].clone();
        assert_eq!(url, "/v1/chat/completions");
        assert_eq!(auth, "Bearer test-key-123");
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["response_format"]["json_schema"]["strict"], true);
        assert!(v["messages"][1]["content"].as_str().unwrap().contains("PAYLOAD"));
    }

    #[test]
    fn openai_errors_are_friendly() {
        let (base, _) = serve(401, r#"{"error":{"message":"bad key"}}"#.into());
        let e = run(diagnose(&cfg(AiProvider::Openai, Some(base)), "p")).unwrap_err().to_string();
        assert!(e.contains("rejected the API key"), "{e}");
        let mut c = cfg(AiProvider::Openai, None);
        c.api_key = None;
        assert!(run(diagnose(&c, "p")).unwrap_err().to_string().contains("Add your OpenAI API key"));
    }

    #[test]
    fn gemini_uses_header_key() {
        let reply = serde_json::json!({ "candidates": [{ "content": { "parts": [{ "text": sample_json().to_string() }] } }] });
        let (base, seen) = serve(200, reply.to_string());
        let (d, _) = run(diagnose(&cfg(AiProvider::Gemini, Some(base)), "PAYLOAD")).unwrap();
        assert_eq!(d.confidence, Confidence::High);
        let (url, auth, _) = seen.lock().unwrap()[0].clone();
        assert_eq!(url, "/v1beta/models/gemini-2.5-flash:generateContent");
        assert_eq!(auth, "test-key-123", "key goes in a header, never the URL");
        assert!(!url.contains("key="));
    }

    #[test]
    fn ollama_local_with_explicit_model() {
        let reply = serde_json::json!({ "message": { "content": sample_json().to_string() } });
        let (base, seen) = serve(200, reply.to_string());
        let mut c = cfg(AiProvider::Ollama, Some(base));
        c.model = "llama3.1".into();
        c.api_key = None;
        let (_, model) = run(diagnose(&c, "p")).unwrap();
        assert_eq!(model, "llama3.1");
        let v: serde_json::Value = serde_json::from_str(&seen.lock().unwrap()[0].2).unwrap();
        assert_eq!(v["stream"], false);
        assert!(v["format"]["properties"]["fixes"].is_object());
        assert!(validate_ollama_url("file:///etc/passwd").is_err());
    }

    #[test]
    fn ollama_down_is_explained() {
        let mut c = cfg(AiProvider::Ollama, None);
        c.ollama_url = "http://127.0.0.1:9".into();
        c.model = "llama3.1".into();
        let e = run(diagnose(&c, "p")).unwrap_err().to_string();
        assert!(e.contains("Ollama isn't running"), "{e}");
    }

    #[test]
    fn anthropic_via_sdk_with_fallback() {
        use anthropic::transport::mock::MockHttpClient;
        let mock = MockHttpClient::new();
        mock.push_json(
            200,
            serde_json::json!({
                "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-opus-5-5",
                "content": [{ "type": "text", "text": sample_json().to_string() }],
                "stop_reason": "end_turn", "stop_sequence": null,
                "usage": { "input_tokens": 10, "output_tokens": 20 }
            }),
        );
        let c = cfg(AiProvider::Anthropic, None);
        let (d, model) = run(anthropic(&c, "claude-opus-5-5", "PAYLOAD", Some(anthropic::transport::SharedHttpClient::new(mock.clone())))).unwrap();
        assert_eq!(model, "claude-opus-5-5");
        assert_eq!(d.fixes.len(), 1);
        let req = &mock.requests()[0];
        let body: serde_json::Value = serde_json::from_slice(&req.body).unwrap();
        assert_eq!(body["model"], "claude-opus-5-5");
        assert_eq!(body["fallbacks"], "default");
        assert_eq!(body["output_config"]["format"]["type"], "json_schema");
        assert!(req.headers.get("anthropic-beta").unwrap().to_str().unwrap().contains("server-side-fallback-2026-07-01"));
        let auth = req.header("x-api-key").or(req.header("authorization")).unwrap_or_default();
        assert!(auth.contains("test-key-123"), "key sent as a header");
    }

    #[test]
    fn anthropic_refusal_is_reported() {
        use anthropic::transport::mock::MockHttpClient;
        let mock = MockHttpClient::new();
        mock.push_json(
            200,
            serde_json::json!({
                "id": "msg_2", "type": "message", "role": "assistant", "model": "claude-opus-5-5",
                "content": [], "stop_reason": "refusal", "stop_sequence": null,
                "usage": { "input_tokens": 10, "output_tokens": 0 }
            }),
        );
        let e = run(anthropic(&cfg(AiProvider::Anthropic, None), "claude-opus-5-5", "p", Some(anthropic::transport::SharedHttpClient::new(mock)))).unwrap_err();
        assert!(e.to_string().contains("declined"));
    }
}
