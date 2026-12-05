//! Episode artwork from TMDB (The Movie Database).
//!
//! Addons often have no episode images for newer shows, and the ones they
//! have are small. TMDB has full-resolution stills (usually 1920×1080),
//! plus per-episode runtime and air date. It needs a free API key, which
//! the user adds in Marquee's settings; without one, Marquee falls back to
//! the addon's images and the show's own artwork.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::Core;
use crate::error::{Error, Result};

pub const DEFAULT_API: &str = "https://api.themoviedb.org/3";
const IMAGE_BASE: &str = "https://image.tmdb.org/t/p";
const SETTING_KEY: &str = "tmdb_key";
const TTL: Duration = Duration::from_secs(6 * 60 * 60);

/// Artwork and details for one episode.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeArt {
    pub episode: u32,
    /// Full-resolution still.
    pub still: Option<String>,
    /// A smaller still (780 px wide), for placeholders while the full one loads.
    pub still_small: Option<String>,
    pub runtime: Option<u32>,
    pub air_date: Option<String>,
}

#[derive(Deserialize)]
struct FindResponse {
    #[serde(default)]
    tv_results: Vec<IdOnly>,
}

#[derive(Deserialize)]
struct IdOnly {
    id: i64,
}

#[derive(Deserialize)]
struct SeasonResponse {
    #[serde(default)]
    episodes: Vec<RawEpisode>,
}

#[derive(Deserialize)]
struct RawEpisode {
    episode_number: u32,
    #[serde(default)]
    still_path: Option<String>,
    #[serde(default)]
    runtime: Option<u32>,
    #[serde(default)]
    air_date: Option<String>,
}

/// Image paths from TMDB look like `/abc123.jpg`; anything else is refused
/// so a bad response can't point images at another host.
fn image_url(size: &str, path: &str) -> Option<String> {
    let ok = path.starts_with('/')
        && path.len() < 100
        && path[1..]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_' || b == b'-');
    ok.then(|| format!("{IMAGE_BASE}/{size}{path}"))
}

type Cached<T> = (Instant, T);
/// (TMDB show id, season number) → that season's artwork.
type SeasonCache = HashMap<(i64, u32), Cached<Vec<EpisodeArt>>>;

#[derive(Default)]
pub(crate) struct TmdbCache {
    tv_ids: Mutex<HashMap<String, Cached<Option<i64>>>>,
    seasons: Mutex<SeasonCache>,
}

pub(crate) struct TmdbConfig {
    pub api: String,
}

impl Default for TmdbConfig {
    fn default() -> Self {
        Self {
            api: DEFAULT_API.to_owned(),
        }
    }
}

fn key_from_env() -> Option<String> {
    std::env::var("MARQUEE_TMDB_KEY")
        .ok()
        .filter(|k| !k.trim().is_empty())
}

fn check_key_shape(key: &str) -> Result<String> {
    let key = key.trim();
    let ok = (16..=512).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b));
    if ok {
        Ok(key.to_owned())
    } else {
        Err(Error::Invalid(
            "That doesn't look like a TMDB API key or read access token.".into(),
        ))
    }
}

impl Core {
    fn tmdb_key(&self) -> Result<Option<String>> {
        Ok(key_from_env().or(self.setting(SETTING_KEY)?))
    }

    pub fn tmdb_configured(&self) -> Result<bool> {
        Ok(self.tmdb_key()?.is_some())
    }

    /// Check the key against TMDB, then save it.
    pub async fn tmdb_set_key(&self, key: &str) -> Result<()> {
        let key = check_key_shape(key)?;
        self.tmdb_get::<serde_json::Value>(&key, "/configuration").await?;
        self.set_setting(SETTING_KEY, &key)?;
        self.inner
            .tmdb_cache
            .tv_ids
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        Ok(())
    }

    pub fn tmdb_clear_key(&self) -> Result<()> {
        self.db()
            .conn()
            .execute("DELETE FROM settings WHERE key = ?1", [SETTING_KEY])?;
        Ok(())
    }

    async fn tmdb_get<T: serde::de::DeserializeOwned>(&self, key: &str, path: &str) -> Result<T> {
        let mut url = url::Url::parse(&format!("{}{}", self.inner.tmdb.api, path))
            .map_err(|e| Error::Invalid(format!("TMDB URL: {e}")))?;
        // v4 read access tokens are long JWTs sent as a bearer token; v3
        // API keys are 32 hex characters sent as a query parameter.
        let bearer = key.len() > 40;
        if !bearer {
            url.query_pairs_mut().append_pair("api_key", key);
        }
        let mut req = self.inner.http.get(url).timeout(Duration::from_secs(8));
        if bearer {
            req = req.bearer_auth(key);
        }
        let res = req
            .send()
            .await
            .map_err(|e| Error::Invalid(format!("TMDB: {e}")))?;
        match res.status().as_u16() {
            200 => {}
            401 => return Err(Error::Invalid("TMDB rejected the API key.".into())),
            404 => return Err(Error::NotFound(format!("TMDB {path}"))),
            s => return Err(Error::Invalid(format!("TMDB returned HTTP {s}"))),
        }
        res.json::<T>()
            .await
            .map_err(|e| Error::Invalid(format!("TMDB: {e}")))
    }

    async fn tmdb_tv_id(&self, key: &str, imdb_id: &str) -> Result<Option<i64>> {
        if !imdb_id.starts_with("tt") || !imdb_id[2..].bytes().all(|b| b.is_ascii_digit()) {
            return Ok(None);
        }
        {
            let ids = self
                .inner
                .tmdb_cache
                .tv_ids
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some((at, id)) = ids.get(imdb_id)
                && at.elapsed() < TTL
            {
                return Ok(*id);
            }
        }
        let found: FindResponse = self
            .tmdb_get(key, &format!("/find/{imdb_id}?external_source=imdb_id"))
            .await?;
        let id = found.tv_results.first().map(|r| r.id);
        self.inner
            .tmdb_cache
            .tv_ids
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(imdb_id.to_owned(), (Instant::now(), id));
        Ok(id)
    }

    /// Stills, runtimes and air dates for one season of a series, by IMDb
    /// id. `Ok(None)` when no TMDB key is set or TMDB doesn't know the show.
    pub async fn episode_art(&self, imdb_id: &str, season: u32) -> Result<Option<Vec<EpisodeArt>>> {
        let Some(key) = self.tmdb_key()? else {
            return Ok(None);
        };
        let Some(tv) = self.tmdb_tv_id(&key, imdb_id).await? else {
            tracing::info!(imdb_id, "TMDB has no series for this IMDb id");
            return Ok(None);
        };
        {
            let seasons = self
                .inner
                .tmdb_cache
                .seasons
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some((at, art)) = seasons.get(&(tv, season))
                && at.elapsed() < TTL
            {
                return Ok(Some(art.clone()));
            }
        }
        let res: SeasonResponse = match self.tmdb_get(&key, &format!("/tv/{tv}/season/{season}")).await {
            Ok(r) => r,
            Err(Error::NotFound(_)) => return Ok(Some(vec![])),
            Err(e) => return Err(e),
        };
        let art: Vec<EpisodeArt> = res
            .episodes
            .into_iter()
            .map(|e| {
                let path = e.still_path.as_deref();
                EpisodeArt {
                    episode: e.episode_number,
                    still: path.and_then(|p| image_url("original", p)),
                    still_small: path.and_then(|p| image_url("w780", p)),
                    runtime: e.runtime.filter(|r| *r > 0),
                    air_date: e.air_date.filter(|d| !d.is_empty()),
                }
            })
            .collect();
        self.inner
            .tmdb_cache
            .seasons
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert((tv, season), (Instant::now(), art.clone()));
        Ok(Some(art))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_urls_only_from_plain_paths() {
        assert_eq!(
            image_url("original", "/aB3_x-9.jpg").as_deref(),
            Some("https://image.tmdb.org/t/p/original/aB3_x-9.jpg")
        );
        assert!(image_url("original", "//evil.test/x.jpg").is_none());
        assert!(image_url("original", "/../x.jpg").is_none());
        assert!(image_url("original", "x.jpg").is_none());
        assert!(image_url("original", "/a b.jpg").is_none());
    }

    #[test]
    fn key_shape() {
        assert!(check_key_shape("0123456789abcdef0123456789abcdef").is_ok());
        assert!(check_key_shape("eyJhbGciOiJIUzI1NiJ9.eyJhdWQiOiJ4In0.sig-_x").is_ok());
        assert!(check_key_shape("short").is_err());
        assert!(check_key_shape("has spaces in it 1234567890").is_err());
    }
}
