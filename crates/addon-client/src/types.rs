//! Response types for addon resources.
//!
//! Field names follow the Stremio protocol (camelCase on the wire). Every
//! optional field defaults so a sloppy addon can't break parsing, and unknown
//! fields are ignored.

use serde::{Deserialize, Serialize};

/// `/catalog/...` response.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CatalogResponse {
    #[serde(default, deserialize_with = "lenient_list")]
    pub metas: Vec<MetaPreview>,
}

/// A catalog entry: just enough to draw a poster card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetaPreview {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default)]
    pub poster_shape: Option<String>,
    #[serde(default)]
    pub background: Option<String>,
    #[serde(default)]
    pub logo: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default, deserialize_with = "lenient_string")]
    pub release_info: Option<String>,
    #[serde(default, rename = "imdbRating", deserialize_with = "lenient_string")]
    pub imdb_rating: Option<String>,
    #[serde(default, deserialize_with = "lenient_strings")]
    pub genres: Vec<String>,
}

/// `/meta/...` response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetaResponse {
    pub meta: Meta,
}

/// Full details for a title.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default)]
    pub background: Option<String>,
    #[serde(default)]
    pub logo: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default, deserialize_with = "lenient_string")]
    pub release_info: Option<String>,
    #[serde(default)]
    pub released: Option<String>,
    #[serde(default)]
    pub runtime: Option<String>,
    #[serde(default, rename = "imdbRating", deserialize_with = "lenient_string")]
    pub imdb_rating: Option<String>,
    #[serde(default, deserialize_with = "lenient_strings")]
    pub genres: Vec<String>,
    #[serde(default, deserialize_with = "lenient_strings")]
    pub director: Vec<String>,
    #[serde(default, deserialize_with = "lenient_strings")]
    pub cast: Vec<String>,
    #[serde(default, deserialize_with = "lenient_strings")]
    pub writer: Vec<String>,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default, deserialize_with = "lenient_list")]
    pub trailers: Vec<Trailer>,
    /// Episodes for series. Empty for movies.
    #[serde(default, deserialize_with = "lenient_list")]
    pub videos: Vec<Video>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Trailer {
    pub source: String,
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
}

/// An episode (or a single video for channels).
///
/// Addons name these fields inconsistently, and Cinemeta sends both
/// spellings at once (`episode` and `number`, `overview` and
/// `description`), so parsing goes through [`RawVideo`] and takes
/// whichever is present.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawVideo")]
pub struct Video {
    pub id: String,
    pub title: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub released: Option<String>,
    pub thumbnail: Option<String>,
    pub overview: Option<String>,
    /// TVDB's episode id, which some addons (Cinemeta) include.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tvdb_id: Option<u64>,
}

#[derive(Deserialize)]
struct RawVideo {
    id: String,
    #[serde(default, deserialize_with = "lenient_string")]
    title: Option<String>,
    #[serde(default, deserialize_with = "lenient_string")]
    name: Option<String>,
    #[serde(default, deserialize_with = "lenient_u32")]
    season: Option<u32>,
    #[serde(default, deserialize_with = "lenient_u32")]
    episode: Option<u32>,
    #[serde(default, deserialize_with = "lenient_u32")]
    number: Option<u32>,
    #[serde(default, deserialize_with = "lenient_string")]
    released: Option<String>,
    #[serde(default, deserialize_with = "lenient_string")]
    thumbnail: Option<String>,
    #[serde(default, deserialize_with = "lenient_string")]
    overview: Option<String>,
    #[serde(default, deserialize_with = "lenient_string")]
    description: Option<String>,
    #[serde(default, deserialize_with = "lenient_u64")]
    tvdb_id: Option<u64>,
}

impl From<RawVideo> for Video {
    fn from(r: RawVideo) -> Self {
        Video {
            id: r.id,
            title: r.title.or(r.name),
            season: r.season,
            episode: r.episode.or(r.number),
            released: r.released,
            thumbnail: r.thumbnail,
            overview: r.overview.or(r.description),
            tvdb_id: r.tvdb_id,
        }
    }
}

/// A string field that some addons send as a number, or as `null`.
fn lenient_string<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) if !s.is_empty() => Some(s),
        serde_json::Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}

/// A count that may arrive as a number, a numeric string or `null`.
fn lenient_u32<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::Number(n) => n.as_u64().and_then(|n| u32::try_from(n).ok()),
        serde_json::Value::String(s) => s.trim().parse().ok(),
        _ => None,
    })
}

/// An id that may arrive as a number or a numeric string.
fn lenient_u64<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::Number(n) => n.as_u64(),
        serde_json::Value::String(s) => s.trim().parse().ok(),
        _ => None,
    })
}

/// A list that may be missing, `null`, or contain stray non-strings.
fn lenient_strings<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::Array(items) => items
            .into_iter()
            .filter_map(|v| match v {
                serde_json::Value::String(s) if !s.is_empty() => Some(s),
                _ => None,
            })
            .collect(),
        serde_json::Value::String(s) if !s.is_empty() => vec![s],
        _ => vec![],
    })
}

/// A list of objects where entries that don't parse are dropped instead
/// of failing the whole response.
fn lenient_list<'de, D, T>(d: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::Array(items) => items
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect(),
        _ => vec![],
    })
}

/// `/stream/...` response.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StreamsResponse {
    #[serde(default, deserialize_with = "lenient_list")]
    pub streams: Vec<Stream>,
}

/// A stream source. Exactly one of `url`, `yt_id`, `info_hash` or
/// `external_url` is expected; [`Stream::kind`] decides which one wins.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stream {
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub yt_id: Option<String>,
    #[serde(default)]
    pub info_hash: Option<String>,
    #[serde(default, deserialize_with = "lenient_u32")]
    pub file_idx: Option<u32>,
    /// Where to find peers for a torrent: `tracker:<url>` or `dht:<hash>`.
    #[serde(default, deserialize_with = "lenient_strings")]
    pub sources: Vec<String>,
    #[serde(default)]
    pub external_url: Option<String>,
    /// Usually the addon name plus a quality tag, such as "Addon\n4K".
    #[serde(default)]
    pub name: Option<String>,
    /// Older field that many addons still use for the long description.
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub subtitles: Vec<Subtitle>,
    #[serde(default)]
    pub behavior_hints: StreamBehaviorHints,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamBehaviorHints {
    /// Streams with the same group are the same source across episodes,
    /// which lets autoplay pick the matching source for the next episode.
    #[serde(default)]
    pub binge_group: Option<String>,
    #[serde(default)]
    pub not_web_ready: bool,
    #[serde(default)]
    pub country_whitelist: Option<Vec<String>>,
    #[serde(default)]
    pub proxy_headers: Option<ProxyHeaders>,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub video_size: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProxyHeaders {
    #[serde(default)]
    pub request: std::collections::BTreeMap<String, String>,
}

/// How Marquee can handle a stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum StreamKind {
    /// An http(s) URL the player can open directly.
    Playable { url: String },
    /// A YouTube video, opened in the player through its ytdl hook.
    YouTube { id: String },
    /// A link to open in the browser (a site, not a media file).
    External { url: String },
    /// A torrent, by its info hash (40 hex characters, lowercase). Played
    /// through the torrent engine when it's turned on.
    #[serde(rename_all = "camelCase")]
    Torrent {
        info_hash: String,
        file_idx: Option<u32>,
    },
    /// Nothing usable, or a scheme Marquee won't open.
    Unsupported,
}

impl Stream {
    /// Classify the stream. URLs must be http(s); anything else, such as
    /// `file:` or `javascript:`, is refused.
    pub fn kind(&self) -> StreamKind {
        fn http(s: &str) -> Option<String> {
            let u = url::Url::parse(s).ok()?;
            matches!(u.scheme(), "http" | "https").then(|| u.to_string())
        }
        fn hex_hash(h: &str) -> Option<String> {
            let h = h.trim();
            (h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| h.to_ascii_lowercase())
        }
        if let Some(u) = self.url.as_deref() {
            if let Some(q) = u.strip_prefix("magnet:?") {
                let hash = url::form_urlencoded::parse(q.as_bytes())
                    .find(|(k, _)| k == "xt")
                    .and_then(|(_, v)| v.strip_prefix("urn:btih:").and_then(hex_hash));
                return hash.map_or(StreamKind::Unsupported, |info_hash| StreamKind::Torrent {
                    info_hash,
                    file_idx: self.file_idx,
                });
            }
            return http(u).map_or(StreamKind::Unsupported, |url| StreamKind::Playable { url });
        }
        if let Some(id) = self.yt_id.as_deref().filter(|id| is_yt_id(id)) {
            return StreamKind::YouTube { id: id.to_owned() };
        }
        if let Some(h) = self.info_hash.as_deref() {
            return hex_hash(h).map_or(StreamKind::Unsupported, |info_hash| StreamKind::Torrent {
                info_hash,
                file_idx: self.file_idx,
            });
        }
        if let Some(u) = self.external_url.as_deref() {
            return http(u).map_or(StreamKind::Unsupported, |url| StreamKind::External { url });
        }
        StreamKind::Unsupported
    }

    pub fn is_playable(&self) -> bool {
        matches!(
            self.kind(),
            StreamKind::Playable { .. } | StreamKind::YouTube { .. }
        )
    }

    /// Trackers for a torrent: the `tracker:` entries of `sources`, plus any
    /// `tr` parameters of a magnet link, as `tracker:<url>` entries.
    pub fn torrent_sources(&self) -> Vec<String> {
        let mut out = self.sources.clone();
        if let Some(q) = self.url.as_deref().and_then(|u| u.strip_prefix("magnet:?")) {
            out.extend(
                url::form_urlencoded::parse(q.as_bytes())
                    .filter(|(k, _)| k == "tr")
                    .map(|(_, v)| format!("tracker:{v}")),
            );
        }
        out
    }

    /// The text to show under the source name. Prefers `description`,
    /// falls back to the older `title`.
    pub fn details(&self) -> Option<&str> {
        self.description.as_deref().or(self.title.as_deref())
    }
}

fn is_yt_id(id: &str) -> bool {
    (6..=20).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// `/subtitles/...` response.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SubtitlesResponse {
    #[serde(default)]
    pub subtitles: Vec<Subtitle>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Subtitle {
    #[serde(default)]
    pub id: Option<String>,
    pub url: String,
    /// ISO 639-2 code as sent by the addon, such as `eng`.
    pub lang: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(json: &str) -> Stream {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn classifies_streams() {
        assert_eq!(
            s(r#"{"url":"https://cdn.example.com/a.mkv"}"#).kind(),
            StreamKind::Playable {
                url: "https://cdn.example.com/a.mkv".into()
            }
        );
        assert_eq!(
            s(r#"{"ytId":"dQw4w9WgXcQ"}"#).kind(),
            StreamKind::YouTube {
                id: "dQw4w9WgXcQ".into()
            }
        );
        let hash = "08ada5a7a6183aae1e09d831df6748d566095a10";
        assert_eq!(
            s(&format!(
                r#"{{"infoHash":"{}","fileIdx":"1"}}"#,
                hash.to_uppercase()
            ))
            .kind(),
            StreamKind::Torrent {
                info_hash: hash.into(),
                file_idx: Some(1)
            }
        );
        assert_eq!(s(r#"{"infoHash":"abc"}"#).kind(), StreamKind::Unsupported);
        let magnet = s(&format!(
            r#"{{"url":"magnet:?xt=urn:btih:{hash}&tr=udp%3A%2F%2Ft.test%3A1%2Fa","sources":["dht:{hash}"]}}"#
        ));
        assert_eq!(
            magnet.kind(),
            StreamKind::Torrent {
                info_hash: hash.into(),
                file_idx: None
            }
        );
        assert_eq!(
            magnet.torrent_sources(),
            vec![format!("dht:{hash}"), "tracker:udp://t.test:1/a".to_owned()]
        );
        assert_eq!(
            s(r#"{"externalUrl":"https://example.com/watch"}"#).kind(),
            StreamKind::External {
                url: "https://example.com/watch".into()
            }
        );
    }

    #[test]
    fn refuses_unsafe_schemes() {
        assert_eq!(
            s(r#"{"url":"file:///etc/passwd"}"#).kind(),
            StreamKind::Unsupported
        );
        assert_eq!(
            s(r#"{"externalUrl":"javascript:alert(1)"}"#).kind(),
            StreamKind::Unsupported
        );
        assert_eq!(s(r#"{"ytId":"../../x"}"#).kind(), StreamKind::Unsupported);
        assert_eq!(s(r#"{}"#).kind(), StreamKind::Unsupported);
    }

    #[test]
    fn reads_behavior_hints_and_details() {
        let st = s(r#"{"url":"https://x.test/a.mp4","title":"1080p WEB",
                      "behaviorHints":{"bingeGroup":"addon-1080p","notWebReady":true,
                      "proxyHeaders":{"request":{"User-Agent":"Marquee"}}}}"#);
        assert_eq!(st.details(), Some("1080p WEB"));
        assert_eq!(st.behavior_hints.binge_group.as_deref(), Some("addon-1080p"));
        assert!(st.behavior_hints.not_web_ready);
        assert_eq!(
            st.behavior_hints.proxy_headers.unwrap().request["User-Agent"],
            "Marquee"
        );
    }

    #[test]
    fn parses_cinemeta_episodes_with_both_spellings() {
        // Shape taken from Cinemeta's live response for tt0903747.
        let json = r#"{"meta":{"id":"tt0903747","type":"series","name":"Breaking Bad",
            "director":null,"genres":null,"imdbRating":9.5,"releaseInfo":2008,
            "trailers":[{"source":"abc","type":"Trailer"},{"bad":true}],
            "videos":[
              {"name":"Pilot","season":1,"number":1,"firstAired":"2008-01-21T05:00:00.000Z",
               "tvdb_id":349232,"rating":"7.7","overview":"A teacher...","thumbnail":"https://x/1.jpg",
               "id":"tt0903747:1:1","released":"2008-01-21T05:00:00.000Z","episode":1,
               "description":"A teacher..."},
              {"name":"Cat's in the Bag...","season":"1","number":2,"id":"tt0903747:1:2","episode":2},
              {"name":"broken, no id"}
            ]}}"#;
        let m: MetaResponse = serde_json::from_str(json).unwrap();
        assert_eq!(
            m.meta.videos.len(),
            2,
            "an unparseable episode is dropped, not fatal"
        );
        let v = &m.meta.videos[0];
        assert_eq!(
            (v.title.as_deref(), v.season, v.episode),
            (Some("Pilot"), Some(1), Some(1))
        );
        assert_eq!(v.overview.as_deref(), Some("A teacher..."));
        assert_eq!(m.meta.videos[1].season, Some(1), "numeric strings are accepted");
        assert!(
            m.meta.director.is_empty() && m.meta.genres.is_empty(),
            "null lists become empty"
        );
        assert_eq!(m.meta.imdb_rating.as_deref(), Some("9.5"));
        assert_eq!(m.meta.release_info.as_deref(), Some("2008"));
        assert_eq!(m.meta.trailers.len(), 1);
    }

    #[test]
    fn parses_series_meta_with_episode_aliases() {
        let json = r#"{"meta":{"id":"tt0903747","type":"series","name":"Breaking Bad",
            "videos":[{"id":"tt0903747:1:1","name":"Pilot","season":1,"number":1},
                      {"id":"tt0903747:1:2","title":"Cat's in the Bag...","season":1,"episode":2}]}}"#;
        let m: MetaResponse = serde_json::from_str(json).unwrap();
        assert_eq!(m.meta.videos.len(), 2);
        assert_eq!(m.meta.videos[0].title.as_deref(), Some("Pilot"));
        assert_eq!(m.meta.videos[0].episode, Some(1));
        assert_eq!(m.meta.videos[1].episode, Some(2));
    }
}
