//! What plays after the current episode, and from which source.
//!
//! Addons can mark streams with a `bingeGroup`: streams that share one are
//! the same source across episodes (same addon, quality and release group).
//! Matching it lets autoplay continue with the source the viewer chose,
//! instead of whatever happens to be first in the next list.

use std::sync::{Arc, Mutex};

use addon_client::Video;
use serde::Serialize;

use crate::Core;
use crate::aggregate::{StreamGroup, StreamItem};
use crate::error::Result;

/// The next episode, with a matching source if one was found.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpNext {
    pub meta_id: String,
    pub meta_name: String,
    pub poster: Option<String>,
    pub background: Option<String>,
    pub video: Video,
    /// `None` when no source shares the current one's binge group, or the
    /// current one had none: the viewer picks a source themselves.
    pub stream: Option<UpNextStream>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpNextStream {
    pub addon_url: String,
    pub addon_name: String,
    pub item: StreamItem,
}

fn order_key(v: &Video) -> (bool, u32, u32) {
    let season = v.season.unwrap_or(0);
    // Specials (season 0) sort after the regular seasons.
    (season == 0, season, v.episode.unwrap_or(0))
}

/// The episode after `current_id`, in season and episode order. Never
/// moves from a regular season into specials.
pub fn next_video(videos: &[Video], current_id: &str) -> Option<Video> {
    let mut sorted: Vec<&Video> = videos.iter().collect();
    sorted.sort_by_key(|v| order_key(v));
    let i = sorted.iter().position(|v| v.id == current_id)?;
    let next = sorted.get(i + 1)?;
    let leaving_regular = sorted[i].season.unwrap_or(0) != 0 && next.season.unwrap_or(0) == 0;
    (!leaving_regular).then(|| (*next).clone())
}

/// Picks the source to continue with: same binge group, preferring the
/// addon the current source came from, then the user's addon order.
fn pick(groups: &[StreamGroup], binge_group: &str, prefer_addon: Option<&str>) -> Option<UpNextStream> {
    let mut ordered: Vec<&StreamGroup> = groups.iter().collect();
    ordered.sort_by_key(|g| (Some(g.addon_url.as_str()) != prefer_addon, g.position));
    ordered.into_iter().find_map(|g| {
        g.items
            .iter()
            .find(|i| i.playable && i.binge_group.as_deref() == Some(binge_group))
            .map(|item| UpNextStream {
                addon_url: g.addon_url.clone(),
                addon_name: g.addon_name.clone(),
                item: item.clone(),
            })
    })
}

impl Core {
    /// Find the episode after `video_id` and, if the current source has a
    /// binge group, a matching source for it. Asks every stream addon, so
    /// call it ahead of the end (Marquee does a minute before).
    pub async fn up_next(
        &self,
        kind: &str,
        meta_id: &str,
        video_id: &str,
        binge_group: Option<&str>,
        prefer_addon: Option<&str>,
    ) -> Result<Option<UpNext>> {
        let meta = self.meta(kind, meta_id).await?;
        let Some(video) = next_video(&meta.videos, video_id) else {
            return Ok(None);
        };
        let stream = match binge_group.filter(|g| !g.is_empty()) {
            Some(group) => {
                let groups = Arc::new(Mutex::new(Vec::new()));
                let sink = groups.clone();
                self.streams(kind, &video.id, move |g| sink.lock().unwrap().push(g))
                    .await?;
                let groups = groups.lock().unwrap();
                pick(&groups, group, prefer_addon)
            }
            None => None,
        };
        Ok(Some(UpNext {
            meta_id: meta.id,
            meta_name: meta.name,
            poster: meta.poster,
            background: meta.background,
            video,
            stream,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ep(id: &str, season: u32, episode: u32) -> Video {
        serde_json::from_value(serde_json::json!({"id": id, "season": season, "episode": episode})).unwrap()
    }

    #[test]
    fn orders_across_seasons_and_skips_specials() {
        let videos = vec![
            ep("s2e1", 2, 1),
            ep("special", 0, 1),
            ep("s1e2", 1, 2),
            ep("s1e1", 1, 1),
        ];
        assert_eq!(next_video(&videos, "s1e1").unwrap().id, "s1e2");
        assert_eq!(next_video(&videos, "s1e2").unwrap().id, "s2e1");
        assert!(next_video(&videos, "s2e1").is_none(), "don't roll into specials");
        assert!(next_video(&videos, "missing").is_none());
        assert!(next_video(&[], "s1e1").is_none());
    }

    #[test]
    fn specials_continue_to_specials() {
        let videos = vec![ep("sp1", 0, 1), ep("sp2", 0, 2), ep("s1e1", 1, 1)];
        assert_eq!(next_video(&videos, "sp1").unwrap().id, "sp2");
    }
}
