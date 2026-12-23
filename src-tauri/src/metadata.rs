//! Artwork lookup. With an API key, SteamGridDB (https://www.steamgriddb.com/api/v2): search,
//! resolve by Steam App ID, and fetch cover/hero/logo URLs. Without one, the public GOG and
//! Steam store pages' own data (`free_art`).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{AppError, AppResult};
use crate::games::Game;
use crate::secrets;

const BASE: &str = "https://www.steamgriddb.com/api/v2";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SgdbGame {
    pub id: i64,
    pub name: String,
    pub release_year: Option<i32>,
    pub verified: bool,
    /// Whose id this is: "sgdb" or "steam".
    pub source: String,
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

fn http() -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(concat!("GamesCloud/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| AppError::Msg(e.to_string()))
}

pub struct Client {
    http: reqwest::Client,
    key: String,
}

impl Client {
    pub fn from_keychain() -> AppResult<Self> {
        let key = secrets::get("steamgriddb_api_key")?
            .ok_or_else(|| AppError::Msg("Add a SteamGridDB API key in Settings → UI & Controller".into()))?;
        Ok(Self { http: http()?, key })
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
        source: "sgdb".into(),
    }
}

// ------------------------------------------------------------------ without a key

const STEAM_ASSETS: &str = "https://shared.cloudflare.steamstatic.com/store_item_assets/";

async fn get_json(url: &str, query: &[(&str, &str)]) -> AppResult<Option<Value>> {
    let res = http()?.get(url).query(query).send().await.map_err(|e| AppError::Msg(format!("Couldn't look up artwork: {e}")))?;
    if res.status().as_u16() == 404 {
        return Ok(None);
    }
    let res = res.error_for_status().map_err(|e| AppError::Msg(format!("Couldn't look up artwork: {e}")))?;
    res.json().await.map(Some).map_err(|e| AppError::Msg(format!("Unexpected artwork response: {e}")))
}

/// Search Steam's store by title.
pub async fn steam_search(term: &str) -> AppResult<Vec<SgdbGame>> {
    let term = term.trim();
    if term.is_empty() {
        return Ok(vec![]);
    }
    let v = get_json("https://store.steampowered.com/api/storesearch/", &[("term", term), ("l", "english"), ("cc", "US")]).await?;
    Ok(v.map(|v| parse_search(&v)).unwrap_or_default())
}

fn parse_search(v: &Value) -> Vec<SgdbGame> {
    let items = v["items"].as_array().map(Vec::as_slice).unwrap_or_default();
    items
        .iter()
        .filter(|i| i["type"] == "app")
        .filter_map(|i| Some(SgdbGame { id: i["id"].as_i64()?, name: i["name"].as_str()?.into(), release_year: None, verified: false, source: "steam".into() }))
        .collect()
}

pub async fn steam_art(app_id: i64) -> AppResult<Artwork> {
    let input = serde_json::json!({
        "ids": [{ "appid": app_id }],
        "context": { "language": "english", "country_code": "US" },
        "data_request": { "include_assets": true },
    });
    let v = get_json("https://api.steampowered.com/IStoreBrowseService/GetItems/v1/", &[("input_json", &input.to_string())]).await?;
    let mut art = v.map(|v| parse_assets(&v)).unwrap_or_default();
    // The logo isn't in that list. Most games have one at the usual place.
    let logo = format!("{STEAM_ASSETS}steam/apps/{app_id}/logo.png");
    if art.cover.is_some() && http()?.head(&logo).send().await.is_ok_and(|r| r.status().is_success()) {
        art.logo = Some(logo);
    }
    Ok(art)
}

/// Newer games keep each image under its own hash, so the names have to come from Steam.
fn parse_assets(v: &Value) -> Artwork {
    let a = &v["response"]["store_items"][0]["assets"];
    let url = |keys: &[&str]| {
        let file = keys.iter().find_map(|k| a[*k].as_str())?;
        Some(format!("{STEAM_ASSETS}{}", a["asset_url_format"].as_str()?.replace("${FILENAME}", file)))
    };
    Artwork { cover: url(&["library_capsule_2x", "library_capsule"]), hero: url(&["library_hero"]), logo: None }
}

async fn gog_art(id: &str) -> AppResult<Artwork> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(Artwork::default());
    }
    let v = get_json(&format!("https://api.gog.com/v2/games/{id}"), &[("locale", "en-US")]).await?;
    Ok(v.map(|v| parse_gog(&v)).unwrap_or_default())
}

fn parse_gog(v: &Value) -> Artwork {
    let link = |k: &str| v["_links"][k]["href"].as_str().filter(|u| u.starts_with("https://")).map(str::to_string);
    Artwork { cover: link("boxArtImage"), hero: link("galaxyBackgroundImage").or_else(|| link("backgroundImage")), logo: None }
}

/// Only an exact title (ignoring case and punctuation) counts: no cover beats the wrong one.
fn exact<'a>(hits: &'a [SgdbGame], name: &str) -> Option<&'a SgdbGame> {
    let key = norm(name);
    hits.iter().find(|h| !key.is_empty() && norm(&h.name) == key)
}

fn norm(name: &str) -> String {
    crate::stores::norm(&name.replace(['™', '®', '©'], ""))
}

/// Find a game's artwork without any key: its own GOG page, its Steam page, or a Steam game with the same title.
pub async fn free_art(game: &Game) -> AppResult<Option<Artwork>> {
    if game.source == "gog" {
        let art = gog_art(game.store_id.as_deref().unwrap_or_default()).await?;
        if art.cover.is_some() {
            return Ok(Some(art));
        }
    }
    let steam_id = match game.steam_app_id.as_deref().and_then(|s| s.parse().ok()) {
        Some(id) => Some(id),
        None => exact(&steam_search(&game.name).await?, &game.name).map(|h| h.id),
    };
    let Some(id) = steam_id else { return Ok(None) };
    Ok(Some(steam_art(id).await?).filter(|a| a.cover.is_some()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn matches_only_the_same_title() {
        let hits = parse_search(&json!({ "items": [
            { "type": "app", "id": 1, "name": "Hades II" }, { "type": "sub", "id": 9, "name": "Hades" }, { "type": "app", "id": 2, "name": "HADES™" } ] }));
        assert_eq!(hits.len(), 2);
        assert_eq!(exact(&hits, "Hades").unwrap().id, 2);
        assert!(exact(&hits, "Hades 3").is_none());
        assert!(exact(&hits, "™").is_none());
        assert!(parse_search(&json!({})).is_empty());
    }

    #[test]
    fn builds_image_addresses() {
        let art = parse_assets(&json!({ "response": { "store_items": [{ "assets": {
            "asset_url_format": "steam/apps/5/${FILENAME}?t=1", "library_capsule": "ab12/library_600x900.jpg", "library_hero": "library_hero.jpg" } }] } }));
        assert_eq!(art.cover.unwrap(), format!("{STEAM_ASSETS}steam/apps/5/ab12/library_600x900.jpg?t=1"));
        assert!(art.hero.unwrap().ends_with("/library_hero.jpg?t=1"));
        assert!(parse_assets(&json!({ "response": {} })).cover.is_none());
        let gog = parse_gog(&json!({ "_links": { "boxArtImage": { "href": "https://i/c.jpg" }, "backgroundImage": { "href": "https://i/b.jpg" } } }));
        assert_eq!((gog.cover.as_deref(), gog.hero.as_deref()), (Some("https://i/c.jpg"), Some("https://i/b.jpg")));
    }

    /// Asks the real services: `cargo test live_lookup -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_lookup() {
        tauri::async_runtime::block_on(live());
    }

    async fn live() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::db::migrate(&mut conn).unwrap();
        for (source, name, store) in [("epic", "Hades", None), ("local", "Hollow Knight", None), ("gog", "The Witcher", Some("1207658924")), ("local", "Zzq No Such Game", None)] {
            let mut g = crate::games::add(&conn, serde_json::from_value(json!({ "name": name, "source": source })).unwrap()).unwrap();
            g.store_id = store.map(str::to_string);
            let art = free_art(&g).await.unwrap();
            println!("{name}: {art:?}");
            assert_eq!(art.is_some(), !name.starts_with("Zzq"));
            for u in art.into_iter().flat_map(|a| [a.cover, a.hero, a.logo]).flatten() {
                assert!(http().unwrap().get(&u).send().await.unwrap().status().is_success(), "{u}");
            }
        }
    }
}
