//! SteamGridDB artwork: search, resolve by Steam App ID, and fetch cover/hero/logo URLs.
//! API docs: https://www.steamgriddb.com/api/v2

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::secrets;

const BASE: &str = "https://www.steamgriddb.com/api/v2";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SgdbGame {
    pub id: i64,
    pub name: String,
    pub release_year: Option<i32>,
    pub verified: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Artwork {
    pub cover: Option<String>,
    pub hero: Option<String>,
    pub logo: Option<String>,
}

#[derive(Deserialize)]
struct Resp<T> {
    success: bool,
    data: Option<T>,
    #[serde(default)]
    errors: Vec<String>,
}

#[derive(Deserialize)]
struct RawGame {
    id: i64,
    name: String,
    release_date: Option<i64>,
    #[serde(default)]
    verified: bool,
}

#[derive(Deserialize)]
struct RawImage {
    url: String,
}

pub struct Client {
    http: reqwest::Client,
    key: String,
}

impl Client {
    pub fn from_keychain() -> AppResult<Self> {
        let key = secrets::get("steamgriddb_api_key")?
            .ok_or_else(|| AppError::Msg("Add a SteamGridDB API key in Settings → UI & Controller".into()))?;
        let http = reqwest::Client::builder()
            .user_agent(concat!("GamesCloud/", env!("CARGO_PKG_VERSION")))
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .map_err(|e| AppError::Msg(e.to_string()))?;
        Ok(Self { http, key })
    }

    async fn get<T: for<'de> Deserialize<'de>>(&self, path_segments: &[&str], query: &[(&str, &str)]) -> AppResult<Option<T>> {
        let mut url = reqwest::Url::parse(BASE).expect("static url");
        url.path_segments_mut().expect("base url").extend(path_segments);
        let res = self
            .http
            .get(url)
            .bearer_auth(&self.key)
            .query(query)
            .send()
            .await
            .map_err(|e| AppError::Msg(format!("SteamGridDB unreachable: {e}")))?;
        match res.status().as_u16() {
            401 | 403 => return Err(AppError::Msg("SteamGridDB rejected the API key".into())),
            404 => return Ok(None),
            _ => {}
        }
        let body: Resp<T> = res.json().await.map_err(|e| AppError::Msg(format!("Unexpected SteamGridDB response: {e}")))?;
        if !body.success {
            return Err(AppError::Msg(format!("SteamGridDB: {}", body.errors.join(", "))));
        }
        Ok(body.data)
    }

    pub async fn search(&self, term: &str) -> AppResult<Vec<SgdbGame>> {
        let term = term.trim();
        if term.is_empty() {
            return Ok(vec![]);
        }
        let raw: Vec<RawGame> = self.get(&["search", "autocomplete", term], &[]).await?.unwrap_or_default();
        Ok(raw.into_iter().map(convert).collect())
    }

    pub async fn by_steam_id(&self, app_id: &str) -> AppResult<Option<SgdbGame>> {
        Ok(self.get::<RawGame>(&["games", "steam", app_id], &[]).await?.map(convert))
    }

    async fn first(&self, kind: &str, id: i64, query: &[(&str, &str)]) -> AppResult<Option<String>> {
        let list: Vec<RawImage> = self.get(&[kind, "game", &id.to_string()], query).await?.unwrap_or_default();
        Ok(list.into_iter().next().map(|i| i.url))
    }

    pub async fn artwork(&self, id: i64) -> AppResult<Artwork> {
        let static_only = ("types", "static");
        let nsfw = ("nsfw", "false");
        let cover = self.first("grids", id, &[("dimensions", "600x900"), static_only, nsfw]).await?;
        let hero = self.first("heroes", id, &[static_only, nsfw]).await?;
        let logo = self.first("logos", id, &[static_only, nsfw]).await?;
        Ok(Artwork { cover, hero, logo })
    }
}

fn convert(r: RawGame) -> SgdbGame {
    use chrono::Datelike;
    SgdbGame {
        id: r.id,
        name: r.name,
        release_year: r.release_date.and_then(|t| chrono::DateTime::from_timestamp(t, 0)).map(|d| d.year()),
        verified: r.verified,
    }
}
