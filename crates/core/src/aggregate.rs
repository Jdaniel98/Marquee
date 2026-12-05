//! Asks every suitable addon and combines the answers.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use addon_client::{AddonError, Meta, MetaPreview, Stream, StreamKind};
use serde::Serialize;
use tokio::task::JoinSet;

use crate::Core;
use crate::error::{Error, Result};
use crate::quality::Quality;
use crate::store::InstalledAddon;

/// Hard ceiling per addon, above the client's own timeout, so one stuck
/// addon can't hold the whole result open.
const ADDON_DEADLINE: Duration = Duration::from_secs(10);

/// How long fetched details stay fresh, and how many are kept.
const META_TTL: Duration = Duration::from_secs(30 * 60);
const META_CACHE_SIZE: usize = 200;

/// A row on Home: one catalog from one addon.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogRow {
    pub addon_url: String,
    pub addon_name: String,
    pub kind: String,
    pub id: String,
    /// "Popular Movies", "Featured Series" and so on.
    pub title: String,
}

/// One addon's answer to "what can I play?".
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamGroup {
    pub addon_url: String,
    pub addon_name: String,
    /// The addon's place in the user's order, for stable display while
    /// answers arrive in any order.
    pub position: i64,
    pub items: Vec<StreamItem>,
    /// Torrent results left out because torrent streaming is off, counted
    /// so the UI can say so.
    pub hidden_torrents: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamItem {
    /// First line of the stream's name, usually the addon or quality tag.
    pub label: String,
    /// The longer description: release name, size, source.
    pub details: Option<String>,
    pub kind: StreamKind,
    pub quality: Quality,
    pub binge_group: Option<String>,
    pub playable: bool,
    /// Original stream, kept for the player (headers, subtitles).
    pub stream: Stream,
}

fn kind_label(kind: &str) -> String {
    match kind {
        "movie" => "Movies".into(),
        "series" => "Series".into(),
        "tv" => "TV".into(),
        "channel" => "Channels".into(),
        other => {
            let mut c = other.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect())
                .unwrap_or_default()
        }
    }
}

fn to_item(stream: Stream) -> StreamItem {
    let kind = stream.kind();
    // YouTube needs mpv's ytdl hook, which is off for now. Torrents are
    // only listed when the engine is on, so they're playable when present.
    let playable = matches!(kind, StreamKind::Playable { .. } | StreamKind::Torrent { .. });
    let name = stream.name.clone().unwrap_or_default();
    let mut lines = name.lines().map(str::trim).filter(|l| !l.is_empty());
    let label = lines.next().unwrap_or("Stream").to_owned();
    let rest: Vec<&str> = lines.collect();
    let details = stream
        .details()
        .map(str::to_owned)
        .or_else(|| (!rest.is_empty()).then(|| rest.join(" · ")));
    let text = format!(
        "{name} {} {}",
        stream.details().unwrap_or_default(),
        stream.behavior_hints.filename.as_deref().unwrap_or_default()
    );
    StreamItem {
        label,
        details,
        quality: Quality::parse(&text, stream.behavior_hints.video_size),
        binge_group: stream.behavior_hints.binge_group.clone(),
        playable,
        kind,
        stream,
    }
}

/// Keep playable sources, in the addon's own order, with duplicates
/// removed, and torrents only when `torrents` is on. External links go last.
fn build_group(addon: &InstalledAddon, streams: Vec<Stream>, torrents: bool) -> StreamGroup {
    let mut seen = HashSet::new();
    let mut hidden_torrents = 0;
    let mut items: Vec<StreamItem> = streams
        .into_iter()
        .map(to_item)
        .filter(|i| match &i.kind {
            StreamKind::Torrent { info_hash, file_idx } => {
                if !torrents {
                    hidden_torrents += 1;
                    return false;
                }
                seen.insert(format!("{info_hash}/{}", file_idx.map_or(-1, i64::from)))
            }
            StreamKind::Unsupported => false,
            StreamKind::Playable { url } | StreamKind::External { url } => seen.insert(url.clone()),
            StreamKind::YouTube { id } => seen.insert(id.clone()),
        })
        .collect();
    items.sort_by_key(|i| !i.playable);
    StreamGroup {
        addon_url: addon.url.clone(),
        addon_name: addon.name().to_owned(),
        position: addon.position,
        items,
        hidden_torrents,
        error: None,
    }
}

impl Core {
    fn installed(&self, url: &str) -> Result<InstalledAddon> {
        self.enabled_addons()?
            .into_iter()
            .find(|a| a.url == url)
            .ok_or_else(|| Error::NotFound(format!("addon {url}")))
    }

    /// Rows for Home: every browsable catalog of every enabled addon, in
    /// addon order.
    pub fn home_rows(&self) -> Result<Vec<CatalogRow>> {
        Ok(self
            .enabled_addons()?
            .iter()
            .flat_map(|a| {
                a.manifest.browsable_catalogs().map(|c| CatalogRow {
                    addon_url: a.url.clone(),
                    addon_name: a.name().to_owned(),
                    kind: c.kind.clone(),
                    id: c.id.clone(),
                    title: format!("{} {}", c.name.as_deref().unwrap_or(&c.id), kind_label(&c.kind)),
                })
            })
            .collect())
    }

    /// One catalog page. Only installed, enabled addons can be asked, so
    /// the UI can't be used to make requests to arbitrary hosts.
    pub async fn catalog(
        &self,
        addon_url: &str,
        kind: &str,
        id: &str,
        extra: &[(&str, &str)],
    ) -> Result<Vec<MetaPreview>> {
        let addon = self.installed(addon_url)?;
        if !addon.manifest.supports("catalog", kind, id) {
            return Err(Error::NotFound(format!("catalog {kind}/{id}")));
        }
        let res = self
            .client()
            .catalog(&addon.addon_url()?, kind, id, extra)
            .await?;
        Ok(res.metas)
    }

    /// Search every catalog that supports it, concurrently. Rows with no
    /// results or errors are left out.
    pub async fn search(&self, query: &str) -> Result<Vec<(CatalogRow, Vec<MetaPreview>)>> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(vec![]);
        }
        let mut set = JoinSet::new();
        for (order, addon) in self.enabled_addons()?.into_iter().enumerate() {
            let Ok(url) = addon.addon_url() else { continue };
            for c in addon.manifest.search_catalogs() {
                let row = CatalogRow {
                    addon_url: addon.url.clone(),
                    addon_name: addon.name().to_owned(),
                    kind: c.kind.clone(),
                    id: c.id.clone(),
                    title: format!("{} · {}", kind_label(&c.kind), addon.name()),
                };
                let (client, url, q) = (self.client().clone(), url.clone(), query.to_owned());
                set.spawn(async move {
                    let res = tokio::time::timeout(
                        ADDON_DEADLINE,
                        client.catalog(&url, &row.kind, &row.id, &[("search", &q)]),
                    )
                    .await;
                    (order, row, res)
                });
            }
        }
        let mut out = vec![];
        while let Some(joined) = set.join_next().await {
            let Ok((order, row, res)) = joined else { continue };
            match res {
                Ok(Ok(r)) if !r.metas.is_empty() => out.push((order, row, r.metas)),
                Ok(Err(e)) => tracing::info!(addon = %row.addon_url, error = %e, "search failed"),
                _ => {}
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.kind.cmp(&b.1.kind)));
        Ok(out.into_iter().map(|(_, row, metas)| (row, metas)).collect())
    }

    /// Details from the first addon, in the user's order, that has them.
    pub async fn meta(&self, kind: &str, id: &str) -> Result<Meta> {
        let key = format!("{kind}/{id}");
        {
            let cache = self.inner.meta_cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((at, meta)) = cache.get(&key)
                && at.elapsed() < META_TTL
            {
                return Ok(meta.clone());
            }
        }
        let meta = self.fetch_meta(kind, id).await?;
        let mut cache = self.inner.meta_cache.lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() >= META_CACHE_SIZE {
            cache.retain(|_, (at, _)| at.elapsed() < META_TTL);
            if cache.len() >= META_CACHE_SIZE {
                cache.clear();
            }
        }
        cache.insert(key, (Instant::now(), meta.clone()));
        Ok(meta)
    }

    async fn fetch_meta(&self, kind: &str, id: &str) -> Result<Meta> {
        let mut last_err = None;
        for addon in self.enabled_addons()? {
            if !addon.manifest.supports("meta", kind, id) {
                continue;
            }
            match self.client().meta(&addon.addon_url()?, kind, id).await {
                Ok(r) => return Ok(r.meta),
                Err(e) => last_err = Some(e),
            }
        }
        Err(last_err
            .map(Error::from)
            .unwrap_or_else(|| Error::NotFound(format!("details for {id}"))))
    }

    /// Ask every addon that serves streams for `id`, all at once. Each
    /// addon's answer is passed to `on_group` as soon as it arrives, so the
    /// fastest sources show first. Returns how many addons were asked.
    pub async fn streams(&self, kind: &str, id: &str, on_group: impl Fn(StreamGroup)) -> Result<usize> {
        let torrents = self.torrent_prefs()?.enabled;
        let mut set = JoinSet::new();
        for addon in self.enabled_addons()? {
            if !addon.manifest.supports("stream", kind, id) {
                continue;
            }
            let Ok(url) = addon.addon_url() else { continue };
            let (client, kind, id) = (self.client().clone(), kind.to_owned(), id.to_owned());
            set.spawn(async move {
                let res = tokio::time::timeout(ADDON_DEADLINE, client.streams(&url, &kind, &id)).await;
                (addon, res)
            });
        }
        let asked = set.len();
        while let Some(joined) = set.join_next().await {
            let Ok((addon, res)) = joined else { continue };
            let group = match res {
                Ok(Ok(r)) => build_group(&addon, r.streams, torrents),
                // Static addons (plain JSON files) answer 404 for titles they
                // don't carry. That means "no sources here", not a failure.
                Ok(Err(AddonError::Status(404))) => build_group(&addon, vec![], torrents),
                Ok(Err(e)) => StreamGroup {
                    error: Some(e.to_string()),
                    ..build_group(&addon, vec![], torrents)
                },
                Err(_) => StreamGroup {
                    error: Some("Timed out".into()),
                    ..build_group(&addon, vec![], torrents)
                },
            };
            on_group(group);
        }
        Ok(asked)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(json: &str) -> Stream {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn groups_dedupe_hide_torrents_and_order_playable_first() {
        let addon = InstalledAddon {
            url: "https://a.test".into(),
            manifest: serde_json::from_str(r#"{"id":"a","version":"1","name":"A"}"#).unwrap(),
            enabled: true,
            position: 2,
        };
        let g = build_group(
            &addon,
            vec![
                stream(r#"{"externalUrl":"https://site.test/watch","name":"Web"}"#),
                stream(
                    r#"{"url":"https://cdn.test/a.mkv","name":"A\n4K HDR","title":"Movie.2160p.HEVC 12 GB"}"#,
                ),
                stream(r#"{"url":"https://cdn.test/a.mkv","name":"Dup"}"#),
                stream(r#"{"infoHash":"0123456789abcdef0123456789abcdef01234567"}"#),
                stream(r#"{"url":"file:///x"}"#),
            ],
            false,
        );
        assert_eq!(g.hidden_torrents, 1);
        assert_eq!(g.items.len(), 2);
        assert!(g.items[0].playable);
        assert_eq!(g.items[0].label, "A");
        assert_eq!(g.items[0].details.as_deref(), Some("Movie.2160p.HEVC 12 GB"));
        assert_eq!(g.items[0].quality.resolution, Some(2160));
        assert!(!g.items[1].playable);
    }

    #[test]
    fn torrents_listed_when_enabled_and_deduped() {
        let addon = InstalledAddon {
            url: "https://a.test".into(),
            manifest: serde_json::from_str(r#"{"id":"a","version":"1","name":"A"}"#).unwrap(),
            enabled: true,
            position: 0,
        };
        let h = "0123456789abcdef0123456789abcdef01234567";
        let g = build_group(
            &addon,
            vec![
                stream(&format!(r#"{{"infoHash":"{h}","fileIdx":1,"name":"T\n1080p"}}"#)),
                stream(&format!(r#"{{"infoHash":"{h}","fileIdx":1}}"#)),
                stream(&format!(r#"{{"infoHash":"{h}","fileIdx":2}}"#)),
            ],
            true,
        );
        assert_eq!(g.hidden_torrents, 0);
        assert_eq!(
            g.items.len(),
            2,
            "same file listed once; another file of the pack kept"
        );
        assert!(g.items.iter().all(|i| i.playable));
        assert_eq!(g.items[0].quality.resolution, Some(1080));
    }

    #[test]
    fn labels() {
        assert_eq!(kind_label("movie"), "Movies");
        assert_eq!(kind_label("anime"), "Anime");
        assert_eq!(kind_label(""), "");
    }
}
