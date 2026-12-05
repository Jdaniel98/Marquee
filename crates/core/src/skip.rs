//! The Skip Engine: where the intro, recap, credits and preview are.
//!
//! Sources, most precise first:
//! 1. Chapter markers in the file itself ("Intro", "Opening", "Credits"…),
//!    exact for that release.
//! 2. TheIntroDB (theintrodb.org), a community database with intro, recap,
//!    credits and preview segments. Public reads, no key.
//! 3. IntroDB (introdb.app), a second community database, used to fill in
//!    segment types the first two don't have.
//!
//! For each segment type the first source that has it wins. Database times
//! that don't fit the file's duration are dropped, since they likely belong
//! to a different release.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::Core;
use crate::error::Result;

pub const THEINTRODB_API: &str = "https://api.theintrodb.org/v4";
pub const INTRODB_API: &str = "https://api.introdb.app";
const TTL: Duration = Duration::from_secs(12 * 60 * 60);
const TIMEOUT: Duration = Duration::from_secs(6);
/// Slack when checking a segment against the file's duration, in seconds.
const DURATION_SLACK: f64 = 5.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SegmentKind {
    Recap,
    Intro,
    Credits,
    Preview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SegmentSource {
    Chapters,
    TheIntroDb,
    IntroDb,
}

/// A stretch of the video. Times are in seconds; `end: None` means it runs
/// to the end of the file.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Segment {
    pub kind: SegmentKind,
    pub start: f64,
    pub end: Option<f64>,
    pub source: SegmentSource,
}

impl Segment {
    fn valid(&self, duration: Option<f64>) -> bool {
        let start_ok = self.start.is_finite() && self.start >= 0.0;
        let end_ok = self.end.is_none_or(|e| e.is_finite() && e > self.start + 1.0);
        let fits =
            duration.is_none_or(|d| self.start < d - 1.0 && self.end.is_none_or(|e| e <= d + DURATION_SLACK));
        start_ok && end_ok && fits
    }
}

/// Classifies a chapter title, or returns `None` for story chapters.
fn chapter_kind(title: &str) -> Option<SegmentKind> {
    let t = title.trim().to_lowercase();
    let words: Vec<&str> = t
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |w: &[&str]| words.iter().any(|x| w.contains(x));
    let phrase = |p: &str| t.contains(p);
    if has(&["recap", "previously"]) {
        Some(SegmentKind::Recap)
    } else if has(&["intro", "opening", "op"]) || phrase("title sequence") || phrase("main title") {
        Some(SegmentKind::Intro)
    } else if has(&["credits", "ending", "ed", "outro", "endcredits"]) {
        Some(SegmentKind::Credits)
    } else if has(&["preview", "teaser"]) || phrase("next episode") || phrase("next time") {
        Some(SegmentKind::Preview)
    } else {
        None
    }
}

/// Turns the file's chapter list (title, start time) into segments. A
/// chapter runs until the next one starts, the last until the end.
pub fn segments_from_chapters(chapters: &[(String, f64)], duration: Option<f64>) -> Vec<Segment> {
    let mut sorted: Vec<&(String, f64)> = chapters.iter().filter(|(_, t)| t.is_finite()).collect();
    sorted.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut out: Vec<Segment> = vec![];
    for (i, (title, start)) in sorted.iter().enumerate() {
        let Some(kind) = chapter_kind(title) else { continue };
        let end = sorted.get(i + 1).map(|(_, t)| *t);
        // Adjacent chapters of the same kind ("Credits", "Credits (cont.)") merge.
        if let Some(last) = out.last_mut()
            && last.kind == kind
            && last.end == Some(*start)
        {
            last.end = end;
            continue;
        }
        out.push(Segment {
            kind,
            start: *start,
            end,
            source: SegmentSource::Chapters,
        });
    }
    out.retain(|s| s.valid(duration));
    out
}

// ---------- TheIntroDB ----------

#[derive(Deserialize)]
struct TidbResponse {
    #[serde(default)]
    intro: Vec<TidbSegment>,
    #[serde(default)]
    recap: Vec<TidbSegment>,
    #[serde(default)]
    credits: Vec<TidbSegment>,
    #[serde(default)]
    preview: Vec<TidbSegment>,
}

#[derive(Deserialize)]
struct TidbSegment {
    start_ms: Option<f64>,
    end_ms: Option<f64>,
}

fn from_tidb(r: TidbResponse) -> Vec<Segment> {
    let mut out = vec![];
    for (kind, list) in [
        (SegmentKind::Recap, r.recap),
        (SegmentKind::Intro, r.intro),
        (SegmentKind::Credits, r.credits),
        (SegmentKind::Preview, r.preview),
    ] {
        for s in list {
            out.push(Segment {
                kind,
                // A missing start means "from the beginning".
                start: s.start_ms.unwrap_or(0.0) / 1000.0,
                end: s.end_ms.map(|e| e / 1000.0),
                source: SegmentSource::TheIntroDb,
            });
        }
    }
    out
}

// ---------- IntroDB ----------

#[derive(Deserialize)]
struct IntroDbResponse {
    intro: Option<IntroDbSegment>,
    recap: Option<IntroDbSegment>,
    outro: Option<IntroDbSegment>,
}

#[derive(Deserialize)]
struct IntroDbSegment {
    start_ms: Option<f64>,
    end_ms: Option<f64>,
}

fn from_introdb(r: IntroDbResponse) -> Vec<Segment> {
    [
        (SegmentKind::Recap, r.recap),
        (SegmentKind::Intro, r.intro),
        (SegmentKind::Credits, r.outro),
    ]
    .into_iter()
    .filter_map(|(kind, s)| {
        let s = s?;
        Some(Segment {
            kind,
            start: s.start_ms? / 1000.0,
            end: s.end_ms.map(|e| e / 1000.0),
            source: SegmentSource::IntroDb,
        })
    })
    .collect()
}

/// Per segment type, keep the first source's segments.
fn merge(sources: Vec<Vec<Segment>>, duration: Option<f64>) -> Vec<Segment> {
    let mut chosen: HashMap<SegmentKind, Vec<Segment>> = HashMap::new();
    for segments in sources {
        let mut by_kind: HashMap<SegmentKind, Vec<Segment>> = HashMap::new();
        for s in segments.into_iter().filter(|s| s.valid(duration)) {
            by_kind.entry(s.kind).or_default().push(s);
        }
        for (kind, list) in by_kind {
            chosen.entry(kind).or_insert(list);
        }
    }
    let mut out: Vec<Segment> = chosen.into_values().flatten().collect();
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    out
}

/// What to look up online. Episode details (TVDB id, title) come from the
/// cached details when available.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkipQuery {
    pub kind: String,
    pub meta_id: String,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub duration: Option<f64>,
}

/// Whether to skip each segment type without asking.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkipPrefs {
    pub intro: bool,
    pub recap: bool,
}

type Cached = (Instant, Vec<Segment>);

#[derive(Default)]
pub(crate) struct SkipCache {
    online: Mutex<HashMap<String, Cached>>,
}

fn is_imdb(id: &str) -> bool {
    id.len() >= 9 && id.starts_with("tt") && id[2..].bytes().all(|b| b.is_ascii_digit())
}

impl Core {
    async fn get_json<T: serde::de::DeserializeOwned>(&self, url: url::Url) -> Option<T> {
        let res = self
            .inner
            .http
            .get(url.clone())
            .timeout(TIMEOUT)
            .send()
            .await
            .ok()?;
        if !res.status().is_success() {
            tracing::debug!(%url, status = %res.status(), "skip lookup returned no data");
            return None;
        }
        // These responses are small; cap them anyway.
        let bytes = res.bytes().await.ok()?;
        if bytes.len() > 256 * 1024 {
            return None;
        }
        serde_json::from_slice(&bytes)
            .map_err(|e| tracing::debug!(%url, error = %e, "skip lookup unreadable"))
            .ok()
    }

    async fn online_segments(&self, q: &SkipQuery) -> Vec<Segment> {
        if !is_imdb(&q.meta_id) {
            return vec![];
        }
        let is_series = q.season.is_some() && q.episode.is_some();
        let key = format!(
            "{}/{:?}/{:?}/{:?}",
            q.meta_id,
            q.season,
            q.episode,
            q.duration.map(|d| d.round() as i64)
        );
        {
            let cache = self
                .inner
                .skip_cache
                .online
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some((at, segs)) = cache.get(&key)
                && at.elapsed() < TTL
            {
                return segs.clone();
            }
        }

        // Episode TVDB id and title from the cached details, to pin the
        // exact episode in TheIntroDB.
        let episode_info = if is_series {
            self.meta(&q.kind, &q.meta_id).await.ok().and_then(|m| {
                m.videos
                    .into_iter()
                    .find(|v| v.season == q.season && v.episode == q.episode)
                    .map(|v| (v.tvdb_id, v.title))
            })
        } else {
            None
        };

        let mut tidb = url::Url::parse(&format!("{}/media", self.inner.services.theintrodb_api)).ok();
        if let Some(u) = tidb.as_mut() {
            let mut qp = u.query_pairs_mut();
            qp.append_pair("imdb_id", &q.meta_id);
            if let (Some(s), Some(e)) = (q.season, q.episode) {
                qp.append_pair("season", &s.to_string())
                    .append_pair("episode", &e.to_string());
                if let Some((tvdb, title)) = &episode_info {
                    if let Some(id) = tvdb {
                        qp.append_pair("tvdb_episode_id", &id.to_string());
                    }
                    if let Some(t) = title {
                        qp.append_pair("episode_name", t);
                    }
                }
            }
            if let Some(d) = q.duration.filter(|d| d.is_finite() && *d > 0.0) {
                qp.append_pair("duration_ms", &((d * 1000.0).round() as i64).to_string());
            }
        }
        let mut introdb = url::Url::parse(&format!("{}/segments", self.inner.services.introdb_api)).ok();
        if let Some(u) = introdb.as_mut() {
            let mut qp = u.query_pairs_mut();
            qp.append_pair("imdb_id", &q.meta_id);
            match (q.season, q.episode) {
                (Some(s), Some(e)) => {
                    qp.append_pair("season", &s.to_string())
                        .append_pair("episode", &e.to_string());
                }
                _ => {
                    qp.append_pair("is_movie", "true");
                }
            }
        }

        let (a, b) = tokio::join!(
            async {
                match tidb {
                    Some(u) => self
                        .get_json::<TidbResponse>(u)
                        .await
                        .map(from_tidb)
                        .unwrap_or_default(),
                    None => vec![],
                }
            },
            async {
                match introdb {
                    Some(u) => self
                        .get_json::<IntroDbResponse>(u)
                        .await
                        .map(from_introdb)
                        .unwrap_or_default(),
                    None => vec![],
                }
            }
        );
        let merged = merge(vec![a, b], q.duration);
        self.inner
            .skip_cache
            .online
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, (Instant::now(), merged.clone()));
        merged
    }

    /// Segments for what's playing: the file's chapters first, then the
    /// online databases for any segment type the chapters don't mark.
    /// `query` is `None` for files that aren't a known title (the Lab).
    pub async fn skip_segments(&self, query: Option<&SkipQuery>, chapters: &[(String, f64)]) -> Vec<Segment> {
        let duration = query.and_then(|q| q.duration);
        let from_chapters = segments_from_chapters(chapters, duration);
        let online = match query {
            Some(q) => self.online_segments(q).await,
            None => vec![],
        };
        merge(vec![from_chapters, online], duration)
    }

    pub fn skip_prefs(&self) -> Result<SkipPrefs> {
        Ok(self
            .setting("skip_prefs")?
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default())
    }

    pub fn set_skip_prefs(&self, prefs: SkipPrefs) -> Result<()> {
        self.set_setting("skip_prefs", &serde_json::to_string(&prefs)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(list: &[(&str, f64)]) -> Vec<(String, f64)> {
        list.iter().map(|(t, s)| (t.to_string(), *s)).collect()
    }

    #[test]
    fn classifies_chapter_titles() {
        for (title, kind) in [
            ("Intro", Some(SegmentKind::Intro)),
            ("Opening Credits", Some(SegmentKind::Intro)),
            ("OP", Some(SegmentKind::Intro)),
            ("Main Title", Some(SegmentKind::Intro)),
            ("Previously On", Some(SegmentKind::Recap)),
            ("End Credits", Some(SegmentKind::Credits)),
            ("ED", Some(SegmentKind::Credits)),
            ("Next Episode Preview", Some(SegmentKind::Preview)),
            ("Chapter 3", None),
            ("The Operation", None),
            ("Edward", None),
        ] {
            assert_eq!(chapter_kind(title), kind, "{title}");
        }
    }

    #[test]
    fn chapters_become_segments() {
        let chapters = ch(&[
            ("Prologue", 0.0),
            ("Opening", 90.0),
            ("Part A", 180.0),
            ("Credits", 2700.0),
            ("Credits (cont.)", 2760.0),
            ("Preview", 2820.0),
        ]);
        let segs = segments_from_chapters(&chapters, Some(2850.0));
        assert_eq!(segs.len(), 3);
        assert_eq!(
            (segs[0].kind, segs[0].start, segs[0].end),
            (SegmentKind::Intro, 90.0, Some(180.0))
        );
        assert_eq!(
            (segs[1].kind, segs[1].start, segs[1].end),
            (SegmentKind::Credits, 2700.0, Some(2820.0))
        );
        assert_eq!((segs[2].kind, segs[2].end), (SegmentKind::Preview, None));
    }

    #[test]
    fn merge_prefers_earlier_sources_per_kind_and_drops_misfits() {
        let chapters = vec![Segment {
            kind: SegmentKind::Intro,
            start: 60.0,
            end: Some(90.0),
            source: SegmentSource::Chapters,
        }];
        let tidb = vec![
            Segment {
                kind: SegmentKind::Intro,
                start: 300.0,
                end: Some(330.0),
                source: SegmentSource::TheIntroDb,
            },
            Segment {
                kind: SegmentKind::Credits,
                start: 2800.0,
                end: None,
                source: SegmentSource::TheIntroDb,
            },
            Segment {
                kind: SegmentKind::Recap,
                start: 0.0,
                end: Some(9000.0),
                source: SegmentSource::TheIntroDb,
            },
        ];
        let introdb = vec![Segment {
            kind: SegmentKind::Recap,
            start: 0.0,
            end: Some(40.0),
            source: SegmentSource::IntroDb,
        }];
        let out = merge(vec![chapters, tidb, introdb], Some(2900.0));
        let kinds: Vec<_> = out.iter().map(|s| (s.kind, s.source)).collect();
        assert_eq!(
            kinds,
            vec![
                (SegmentKind::Recap, SegmentSource::IntroDb), // TheIntroDB's recap overran the file
                (SegmentKind::Intro, SegmentSource::Chapters),
                (SegmentKind::Credits, SegmentSource::TheIntroDb),
            ]
        );
    }

    #[test]
    fn parses_live_response_shapes() {
        // Captured from both APIs for Breaking Bad S1E2 (Dec 2026).
        let tidb: TidbResponse = serde_json::from_str(
            r#"{"tvdb_id":81189,"type":"tv","season":1,"episode":2,
                "intro":[{"start_ms":314499,"end_ms":331115}],"credits":[{"start_ms":2848491,"end_ms":null}]}"#,
        )
        .unwrap();
        let segs = from_tidb(tidb);
        assert_eq!(segs.len(), 2);
        assert!((segs[0].start - 314.499).abs() < 1e-6);
        assert_eq!(segs[1].end, None);

        let idb: IntroDbResponse = serde_json::from_str(
            r#"{"imdb_id":"tt0903747","media_type":"tv","is_movie":false,"season":1,"episode":2,
                "intro":{"start_sec":314.5,"end_sec":331,"start_ms":314500,"end_ms":331000,"confidence":1,"submission_count":5},
                "recap":null,"outro":{"start_ms":2843000,"end_ms":2901000},"post_credits":null,
                "no_intro":false,"no_recap":false,"no_outro":false}"#,
        )
        .unwrap();
        let segs = from_introdb(idb);
        assert_eq!(
            segs.iter().map(|s| s.kind).collect::<Vec<_>>(),
            vec![SegmentKind::Intro, SegmentKind::Credits]
        );
    }
}
