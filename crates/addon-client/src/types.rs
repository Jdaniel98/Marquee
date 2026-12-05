//! Response types for addon resources.
//!
//! Field names follow the Stremio protocol (camelCase on the wire). Every
//! optional field defaults so a sloppy addon can't break parsing, and unknown
//! fields are ignored.

use serde::{Deserialize, Serialize};

/// `/catalog/...` response.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CatalogResponse {
    #[serde(default)]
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
    #[serde(default)]
    pub release_info: Option<String>,
    #[serde(default, rename = "imdbRating")]
    pub imdb_rating: Option<String>,
    #[serde(default)]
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
    #[serde(default)]
    pub release_info: Option<String>,
    #[serde(default)]
    pub released: Option<String>,
    #[serde(default)]
    pub runtime: Option<String>,
    #[serde(default, rename = "imdbRating")]
    pub imdb_rating: Option<String>,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub director: Vec<String>,
    #[serde(default)]
    pub cast: Vec<String>,
    #[serde(default)]
    pub writer: Vec<String>,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub trailers: Vec<Trailer>,
    /// Episodes for series. Empty for movies.
    #[serde(default)]
    pub videos: Vec<Video>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Trailer {
    pub source: String,
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
}

/// An episode (or a single video for channels).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Video {
    pub id: String,
    #[serde(default, alias = "name")]
    pub title: Option<String>,
    #[serde(default)]
    pub season: Option<u32>,
    #[serde(default, alias = "number")]
    pub episode: Option<u32>,
    #[serde(default)]
    pub released: Option<String>,
    #[serde(default)]
    pub thumbnail: Option<String>,
    #[serde(default, alias = "description")]
    pub overview: Option<String>,
}

/// `/stream/...` response.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StreamsResponse {
    #[serde(default)]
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
    #[serde(default)]
    pub file_idx: Option<u32>,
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
    /// A torrent. Marquee has no torrent engine, so these are hidden.
    Torrent,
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
        if let Some(u) = self.url.as_deref() {
            if u.starts_with("magnet:") {
                return StreamKind::Torrent;
            }
            return http(u).map_or(StreamKind::Unsupported, |url| StreamKind::Playable { url });
        }
        if let Some(id) = self.yt_id.as_deref().filter(|id| is_yt_id(id)) {
            return StreamKind::YouTube { id: id.to_owned() };
        }
        if self.info_hash.is_some() {
            return StreamKind::Torrent;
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
        assert_eq!(s(r#"{"infoHash":"abc","fileIdx":1}"#).kind(), StreamKind::Torrent);
        assert_eq!(
            s(r#"{"url":"magnet:?xt=urn:btih:abc"}"#).kind(),
            StreamKind::Torrent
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
