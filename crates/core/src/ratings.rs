//! Ratings from Letterboxd, Rotten Tomatoes, IMDb and Metacritic, through
//! MDBList (mdblist.com).
//!
//! Letterboxd has no public API and Rotten Tomatoes has no free one, so
//! Marquee asks MDBList, which gathers both and more in one request. It
//! needs a free API key (1,000 requests a day), which the user adds in
//! Settings. Results are kept in SQLite for a few days, so browsing the
//! same titles doesn't spend the quota; without a key, details pages show
//! the addon's IMDb rating as before.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::Core;
use crate::db::now;
use crate::error::{Error, Result};

pub const DEFAULT_API: &str = "https://api.mdblist.com";
const SETTING_KEY: &str = "mdblist_key";
/// Scores move slowly; this keeps a title to about one request a few days.
const FRESH_MS: i64 = 3 * 24 * 60 * 60 * 1000;
/// A title MDBList doesn't know is asked about again sooner.
const MISS_MS: i64 = 24 * 60 * 60 * 1000;
/// A well-known title, used to check a new key.
const PROBE_ID: &str = "tt0111161";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RatingSource {
    Letterboxd,
    /// Rotten Tomatoes critics (Tomatometer).
    Tomatoes,
    /// Rotten Tomatoes audience (Popcornmeter).
    Popcorn,
    Imdb,
    Metacritic,
}

/// One score, in the source's own scale.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rating {
    pub source: RatingSource,
    pub value: f64,
    /// Top of the scale: 5 for Letterboxd, 10 for IMDb, 100 for percentages.
    pub max: f64,
    pub votes: Option<u64>,
    /// The title's page on that site, when known.
    pub url: Option<String>,
    /// Certified Fresh (critics) or Verified Hot (audience).
    pub certified: bool,
}

/// Reads a number that may arrive as a JSON number or a string.
fn num(v: Option<&serde_json::Value>) -> Option<f64> {
    match v? {
        serde_json::Value::Number(n) => n.as_f64(),
        serde_json::Value::String(s) => s.trim().trim_end_matches('%').parse().ok(),
        _ => None,
    }
}

fn valid_imdb(id: &str) -> bool {
    id.len() <= 12 && id.starts_with("tt") && id.len() > 2 && id[2..].bytes().all(|b| b.is_ascii_digit())
}

fn key_from_env() -> Option<String> {
    std::env::var("MARQUEE_MDBLIST_KEY")
        .ok()
        .filter(|k| !k.trim().is_empty())
}

fn check_key_shape(key: &str) -> Result<String> {
    let key = key.trim();
    let ok = (16..=128).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_alphanumeric());
    if ok {
        Ok(key.to_owned())
    } else {
        Err(Error::Invalid(
            "That doesn't look like an MDBList API key.".into(),
        ))
    }
}

/// Keeps a link only if it's https on the site it claims to be from.
fn site_link(url: Option<&str>, host: &str) -> Option<String> {
    let u = url::Url::parse(url?).ok()?;
    let h = u.host_str()?;
    (u.scheme() == "https" && (h == host || h.ends_with(&format!(".{host}")))).then(|| u.to_string())
}

/// Turns MDBList's answer into the ratings Marquee shows, in display order.
/// Read field by field, so one odd or missing field (a `null` list, a number
/// sent as a string) costs that field, not the whole answer.
fn parse(imdb_id: &str, body: &serde_json::Value) -> Vec<Rating> {
    let empty = vec![];
    let list = |name: &str| body.get(name).and_then(|v| v.as_array()).unwrap_or(&empty);
    let keywords = list("keywords");
    let keyword = |name: &str| {
        keywords.iter().any(|k| {
            let s = k
                .get("name")
                .and_then(|v| v.as_str())
                .or_else(|| k.as_str())
                .unwrap_or_default();
            s.rsplit('.').next() == Some(name)
        })
    };
    let mut out: Vec<Rating> = vec![];
    for r in list("ratings") {
        let Some(name) = r.get("source").and_then(|v| v.as_str()) else {
            continue;
        };
        let link = r.get("url").and_then(|v| v.as_str());
        let (source, max, url) = match name.to_ascii_lowercase().as_str() {
            "letterboxd" => (
                RatingSource::Letterboxd,
                5.0,
                Some(format!("https://letterboxd.com/imdb/{imdb_id}/")),
            ),
            "tomatoes" => (
                RatingSource::Tomatoes,
                100.0,
                site_link(link, "rottentomatoes.com"),
            ),
            "popcorn" | "tomatoesaudience" | "audience" => (
                RatingSource::Popcorn,
                100.0,
                site_link(link, "rottentomatoes.com"),
            ),
            "imdb" => (
                RatingSource::Imdb,
                10.0,
                Some(format!("https://www.imdb.com/title/{imdb_id}/")),
            ),
            "metacritic" => (RatingSource::Metacritic, 100.0, site_link(link, "metacritic.com")),
            _ => continue,
        };
        // Letterboxd's `value` is out of 5 in single lookups but out of 10
        // in some responses; `score` is always out of 100.
        let value = match (source, num(r.get("value")), num(r.get("score"))) {
            (RatingSource::Letterboxd, _, Some(s)) if s > 0.0 => s / 20.0,
            (RatingSource::Letterboxd, Some(v), _) if v > 5.0 => v / 2.0,
            (_, Some(v), _) => v,
            _ => continue,
        };
        if !value.is_finite() || value <= 0.0 || value > max || out.iter().any(|o| o.source == source) {
            continue;
        }
        out.push(Rating {
            source,
            value: (value * 10.0).round() / 10.0,
            max,
            votes: num(r.get("votes"))
                .filter(|v| v.is_finite() && *v > 0.0)
                .map(|v| v as u64),
            url,
            certified: match source {
                RatingSource::Tomatoes => keyword("certified-fresh"),
                RatingSource::Popcorn => keyword("certified-hot") || keyword("verified-hot"),
                _ => false,
            },
        });
    }
    out.sort_by_key(|r| r.source as u8);
    out
}

impl Core {
    fn mdblist_key(&self) -> Result<Option<String>> {
        Ok(key_from_env().or(self.setting(SETTING_KEY)?))
    }

    pub fn mdblist_configured(&self) -> Result<bool> {
        Ok(self.mdblist_key()?.is_some())
    }

    /// Check the key with one lookup, then save it. The lookup must come
    /// back with scores, so a key that "works" but returns nothing usable
    /// is caught here rather than as empty details pages.
    pub async fn mdblist_set_key(&self, key: &str) -> Result<Vec<Rating>> {
        let key = check_key_shape(key)?;
        let ratings = self.mdblist_probe(&key).await?;
        self.set_setting(SETTING_KEY, &key)?;
        self.clear_ratings_cache()?;
        Ok(ratings)
    }

    /// Look up a well-known film with the saved key, for the Test button.
    pub async fn mdblist_test(&self) -> Result<Vec<Rating>> {
        let key = self
            .mdblist_key()?
            .ok_or_else(|| Error::Invalid("No MDBList key is set.".into()))?;
        self.mdblist_probe(&key).await
    }

    async fn mdblist_probe(&self, key: &str) -> Result<Vec<Rating>> {
        let body = self.mdblist_get(key, "movie", PROBE_ID).await?.ok_or_else(|| {
            Error::Invalid(
                "MDBList didn't find a test film (The Shawshank Redemption). Check the key.".into(),
            )
        })?;
        let ratings = parse(PROBE_ID, &body);
        if ratings.is_empty() {
            let keys: Vec<&str> = body
                .as_object()
                .map(|o| o.keys().map(String::as_str).take(12).collect())
                .unwrap_or_default();
            tracing::warn!(?keys, "MDBList answered without readable ratings");
            return Err(Error::Invalid(format!(
                "MDBList answered, but without ratings Marquee can read (fields: {}).",
                keys.join(", ")
            )));
        }
        Ok(ratings)
    }

    fn clear_ratings_cache(&self) -> Result<()> {
        self.db().conn().execute("DELETE FROM ratings_cache", [])?;
        Ok(())
    }

    pub fn mdblist_clear_key(&self) -> Result<()> {
        self.db()
            .conn()
            .execute("DELETE FROM settings WHERE key = ?1", [SETTING_KEY])?;
        self.clear_ratings_cache()
    }

    async fn mdblist_get(
        &self,
        key: &str,
        media_type: &str,
        imdb_id: &str,
    ) -> Result<Option<serde_json::Value>> {
        let mut url = url::Url::parse(&format!(
            "{}/imdb/{media_type}/{imdb_id}",
            self.inner.services.mdblist_api
        ))
        .map_err(|e| Error::Invalid(format!("MDBList URL: {e}")))?;
        url.query_pairs_mut().append_pair("apikey", key);
        let res = self
            .inner
            .http
            .get(url)
            .timeout(Duration::from_secs(8))
            .send()
            .await
            .map_err(|_| Error::Invalid("Couldn't reach MDBList.".into()))?;
        match res.status().as_u16() {
            200 => {}
            404 => return Ok(None),
            401 | 403 => return Err(Error::Invalid("MDBList rejected the API key.".into())),
            429 => {
                return Err(Error::Invalid(
                    "MDBList's daily limit is used up. Ratings will come back after midnight UTC.".into(),
                ));
            }
            s => return Err(Error::Invalid(format!("MDBList returned HTTP {s}"))),
        }
        // Errors can also come back as 200 with `"response": false`.
        let body: serde_json::Value = res
            .json()
            .await
            .map_err(|_| Error::Invalid("MDBList sent an unreadable answer.".into()))?;
        if body.get("response") == Some(&serde_json::Value::Bool(false)) {
            let msg = body
                .get("error")
                .and_then(|e| e.as_str())
                .unwrap_or("unknown error");
            if msg.to_ascii_lowercase().contains("api key") {
                return Err(Error::Invalid("MDBList rejected the API key.".into()));
            }
            return Ok(None);
        }
        Ok(Some(body))
    }

    /// Ratings for a movie or series by IMDb id. `Ok(None)` when no key is
    /// set or the id isn't an IMDb one; an empty list when MDBList has none.
    pub async fn ratings(&self, kind: &str, imdb_id: &str) -> Result<Option<Vec<Rating>>> {
        let media_type = match kind {
            "movie" => "movie",
            "series" => "show",
            _ => return Ok(None),
        };
        // Episode ids (`tt123:1:2`) rate the show.
        let imdb_id = imdb_id.split(':').next().unwrap_or_default();
        if !valid_imdb(imdb_id) {
            return Ok(None);
        }
        let Some(key) = self.mdblist_key()? else {
            return Ok(None);
        };
        let cache_key = format!("{media_type}/{imdb_id}");
        if let Some(hit) = self.cached_ratings(&cache_key)? {
            return Ok(Some(hit));
        }
        let ratings = match self.mdblist_get(&key, media_type, imdb_id).await? {
            Some(body) => {
                let r = parse(imdb_id, &body);
                if r.is_empty() && body.get("ratings").is_none() {
                    // Not "no ratings" but an answer we didn't understand:
                    // say so, and don't cache it.
                    tracing::warn!(%imdb_id, "MDBList answer had no ratings field");
                    return Err(Error::Invalid("MDBList sent an answer without ratings.".into()));
                }
                r
            }
            None => vec![],
        };
        self.db().conn().execute(
            "INSERT INTO ratings_cache (key, body, fetched_at) VALUES (?1, ?2, ?3)
             ON CONFLICT (key) DO UPDATE SET body = excluded.body, fetched_at = excluded.fetched_at",
            rusqlite::params![cache_key, serde_json::to_string(&ratings)?, now()],
        )?;
        Ok(Some(ratings))
    }

    fn cached_ratings(&self, key: &str) -> Result<Option<Vec<Rating>>> {
        let row: Option<(String, i64)> = self
            .db()
            .conn()
            .query_row(
                "SELECT body, fetched_at FROM ratings_cache WHERE key = ?1",
                [key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok();
        let Some((body, at)) = row else { return Ok(None) };
        let ratings: Vec<Rating> = serde_json::from_str(&body).unwrap_or_default();
        let ttl = if ratings.is_empty() { MISS_MS } else { FRESH_MS };
        Ok((now() - at < ttl).then_some(ratings))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_scales_links_and_badges() {
        let body = serde_json::json!({
            "ratings": [
                {"source": "imdb", "value": 8.7, "votes": 2_900_000},
                {"source": "letterboxd", "value": 4.5, "score": 92},
                {"source": "tomatoes", "value": 89, "url": "https://www.rottentomatoes.com/m/the_shawshank_redemption"},
                {"source": "popcorn", "value": 98, "url": "https://evil.test/x"},
                {"source": "metacritic", "value": null},
                {"source": "trakt", "value": 90},
                {"source": "tomatoes", "value": 10}
            ],
            "keywords": [{"name": "certified-fresh"}, "rt.verified-hot"]
        });
        let r = parse("tt0111161", &body);
        let sources: Vec<_> = r.iter().map(|r| r.source).collect();
        assert_eq!(
            sources,
            vec![
                RatingSource::Letterboxd,
                RatingSource::Tomatoes,
                RatingSource::Popcorn,
                RatingSource::Imdb
            ],
            "display order, unknown and empty sources dropped, first of duplicates kept"
        );
        assert_eq!(r[0].value, 4.6, "Letterboxd from its 0–100 score");
        assert_eq!(
            r[0].url.as_deref(),
            Some("https://letterboxd.com/imdb/tt0111161/")
        );
        assert!(r[1].certified && r[1].url.is_some());
        assert!(r[2].certified);
        assert_eq!(r[2].url, None, "links to other hosts are dropped");
        assert_eq!(r[3].votes, Some(2_900_000));
    }

    #[test]
    fn odd_fields_cost_only_themselves() {
        let body = serde_json::json!({
            "keywords": null,
            "ratings": [
                {"source": "IMDb", "value": "8.1", "votes": "12000"},
                {"source": "tomatoes", "value": "91%", "url": 7},
                {"source": null, "value": 3},
                "garbage"
            ]
        });
        let r = parse("tt1", &body);
        assert_eq!(r.len(), 2);
        assert_eq!((r[0].source, r[0].value), (RatingSource::Tomatoes, 91.0));
        assert_eq!(
            (r[1].source, r[1].value, r[1].votes),
            (RatingSource::Imdb, 8.1, Some(12000))
        );
        assert!(parse("tt1", &serde_json::json!({"ratings": null})).is_empty());
    }

    #[test]
    fn imdb_ids_and_keys_are_checked() {
        assert!(valid_imdb("tt0111161"));
        assert!(!valid_imdb("tt"));
        assert!(!valid_imdb("mqblender"));
        assert!(!valid_imdb("tt12/../x"));
        assert!(check_key_shape("  abcdefghijklmnopqrstuvwxy ").is_ok());
        assert!(check_key_shape("short").is_err());
        assert!(check_key_shape("abcdefghijklmnop&q=1").is_err());
    }
}
