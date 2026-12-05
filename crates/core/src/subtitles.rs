//! Subtitles from addons, and how the person likes them shown.

use std::collections::HashSet;
use std::time::Duration;

use addon_client::{AddonError, Subtitle};
use serde::{Deserialize, Serialize};
use tokio::task::JoinSet;

use crate::Core;
use crate::error::Result;

/// Subtitle addons can be slow; the video doesn't wait for them, but the
/// list shouldn't hang either.
const DEADLINE: Duration = Duration::from_secs(8);
/// Some addons return hundreds of files for popular titles.
const MAX_RESULTS: usize = 300;

/// One subtitle file an addon offers for the title being played.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleSource {
    pub url: String,
    /// Language as the addon sent it, usually ISO 639-2 such as `eng`.
    pub lang: String,
    pub addon_name: String,
}

/// Subtitle choices, stored in settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SubtitlePrefs {
    /// Turn subtitles on when a video starts.
    pub auto_subtitles: bool,
    /// Preferred subtitle language (ISO 639-1, such as `en`).
    pub language: Option<String>,
    /// Preferred audio language. `None` keeps the file's default.
    pub audio_language: Option<String>,
    /// Text size multiplier, 0.5 to 2.
    pub scale: f64,
    /// Dark box behind the text instead of an outline.
    pub background: bool,
    /// Vertical position, 50 to 100 (bottom).
    pub position: i64,
}

impl Default for SubtitlePrefs {
    fn default() -> Self {
        Self {
            auto_subtitles: false,
            language: Some("en".into()),
            audio_language: None,
            scale: 1.0,
            background: false,
            position: 100,
        }
    }
}

impl Core {
    /// Subtitle files for `id` from the stream itself (`from_stream`, listed
    /// first) and from every enabled addon that serves subtitles. Only
    /// http(s) links are kept, each once. Addons that fail are left out.
    pub async fn subtitles(
        &self,
        kind: &str,
        id: &str,
        from_stream: Vec<(String, Subtitle)>,
    ) -> Result<Vec<SubtitleSource>> {
        let mut set = JoinSet::new();
        for addon in self.enabled_addons()? {
            if !addon.manifest.supports("subtitles", kind, id) {
                continue;
            }
            let Ok(url) = addon.addon_url() else { continue };
            let (client, kind, id) = (self.client().clone(), kind.to_owned(), id.to_owned());
            let name = addon.name().to_owned();
            let position = addon.position;
            set.spawn(async move {
                let res = tokio::time::timeout(DEADLINE, client.subtitles(&url, &kind, &id, &[])).await;
                (position, name, res)
            });
        }
        let mut from_addons = vec![];
        while let Some(joined) = set.join_next().await {
            let Ok((position, name, res)) = joined else {
                continue;
            };
            match res {
                Ok(Ok(r)) => from_addons.push((position, name, r.subtitles)),
                Ok(Err(AddonError::Status(404))) => {}
                Ok(Err(e)) => tracing::info!(addon = %name, error = %e, "subtitles failed"),
                Err(_) => tracing::info!(addon = %name, "subtitles timed out"),
            }
        }
        // Addon order, as the person arranged it, not arrival order.
        from_addons.sort_by_key(|(position, ..)| *position);

        let mut seen = HashSet::new();
        let mut out = vec![];
        let all = from_stream.into_iter().chain(
            from_addons
                .into_iter()
                .flat_map(|(_, name, subs)| subs.into_iter().map(move |s| (name.clone(), s))),
        );
        for (addon_name, s) in all {
            let ok = url::Url::parse(&s.url)
                .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some());
            if ok && seen.insert(s.url.clone()) {
                out.push(SubtitleSource {
                    url: s.url,
                    lang: s.lang.chars().take(16).collect(),
                    addon_name,
                });
            }
            if out.len() == MAX_RESULTS {
                break;
            }
        }
        Ok(out)
    }

    pub fn subtitle_prefs(&self) -> Result<SubtitlePrefs> {
        Ok(self
            .setting("subtitle_prefs")?
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default())
    }

    pub fn set_subtitle_prefs(&self, prefs: SubtitlePrefs) -> Result<()> {
        self.set_setting("subtitle_prefs", &serde_json::to_string(&prefs)?)
    }
}
