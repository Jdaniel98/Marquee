//! Repackaging for AirPlay, as the app runs it: the source of what's
//! playing, and at most one ffmpeg session at a time, started when the
//! person asks to AirPlay something the TV can't play directly.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use marquee_cast::{Audio, Caster, Plan, Session, Subtitle, SubtitleInput, is_text_subtitle};
use mpv_host::{PlayerState, TrackKind};

/// The stream in the player, as ffmpeg will need to open it.
#[derive(Debug, Clone)]
pub struct Source {
    pub url: String,
    pub headers: Vec<(String, String)>,
}

#[derive(Default)]
pub struct Cast {
    dir: OnceLock<PathBuf>,
    caster: tokio::sync::Mutex<Option<Arc<Caster>>>,
    source: Mutex<Option<Source>>,
    session: Mutex<Option<Session>>,
}

impl Cast {
    pub fn set_dir(&self, dir: PathBuf) {
        let _ = self.dir.set(dir);
    }

    /// A new video started (or none): forget the old source and session.
    pub fn set_source(self: &Arc<Self>, source: Option<Source>) {
        *self.source.lock().unwrap_or_else(|e| e.into_inner()) = source;
        self.stop_in_background();
    }

    pub fn session(&self) -> Option<Session> {
        self.session.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    async fn caster(&self) -> Result<Arc<Caster>, String> {
        let mut slot = self.caster.lock().await;
        if let Some(c) = slot.as_ref() {
            return Ok(c.clone());
        }
        let dir = self
            .dir
            .get()
            .cloned()
            .ok_or_else(|| "Marquee is still starting.".to_owned())?;
        let c = Arc::new(Caster::start(dir, None).await.map_err(|e| e.to_string())?);
        *slot = Some(c.clone());
        Ok(c)
    }

    /// Start repackaging what's playing from `at` seconds, replacing any
    /// session already running. Also returns a note for the person when
    /// their subtitles can't go along.
    pub async fn start_at(&self, state: &PlayerState, at: f64) -> Result<(Session, Option<String>), String> {
        let source = self
            .source
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or_else(|| "Nothing is playing.".to_owned())?;
        let video_codec = state
            .video_format
            .clone()
            .ok_or_else(|| "The video hasn't loaded yet.".to_owned())?;
        // The audio track being listened to now, so the TV gets the same one.
        let audio = state
            .tracks
            .iter()
            .find(|t| t.kind == Some(TrackKind::Audio) && t.selected)
            .map(|t| Audio {
                index: t.ff_index.and_then(|i| usize::try_from(i).ok()),
                codec: t.codec.clone(),
                channels: t.channels.and_then(|c| u32::try_from(c).ok()),
            })
            .unwrap_or_default();
        let (subtitle, note) = subtitle(state);
        let plan = Plan {
            input: source.url,
            headers: source.headers,
            start: at.max(0.0),
            video_codec,
            audio,
            subtitle,
        };
        let caster = self.caster().await?;
        let old = self.session.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(old) = old {
            caster.stop(&old.token).await;
        }
        let session = caster.start_session(&plan).await.map_err(|e| e.to_string())?;
        *self.session.lock().unwrap_or_else(|e| e.into_inner()) = Some(session.clone());
        Ok((session, note))
    }

    /// Seconds of the current session made so far.
    pub async fn produced(&self) -> f64 {
        let Some(s) = self.session() else { return 0.0 };
        match self.caster.lock().await.as_ref() {
            Some(c) => c.produced(&s.token),
            None => 0.0,
        }
    }

    pub async fn stop(&self) {
        let old = self.session.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let (Some(old), Some(c)) = (old, self.caster.lock().await.clone()) {
            c.stop(&old.token).await;
        }
    }

    /// Stop from code that can't wait (the AirPlay poll, a new video).
    pub fn stop_in_background(self: &Arc<Self>) {
        if self.session().is_none() {
            return;
        }
        let me = self.clone();
        tauri::async_runtime::spawn(async move { me.stop().await });
    }
}

/// The subtitles shown in mpv, as the TV will get them.
fn subtitle(state: &PlayerState) -> (Option<Subtitle>, Option<String>) {
    let Some(t) = state
        .tracks
        .iter()
        .find(|t| t.kind == Some(TrackKind::Sub) && t.selected)
    else {
        return (None, None);
    };
    let codec = t.codec.as_deref().unwrap_or("");
    // Addon subtitles have no codec until loaded; they're text formats.
    if !(is_text_subtitle(codec) || (codec.is_empty() && t.external)) {
        return (
            None,
            Some("These subtitles are images (like PGS), which can't be shown on the TV. Choose a text subtitle to see them there.".into()),
        );
    }
    let input = match (t.external, &t.source, t.ff_index) {
        (true, Some(src), _) => SubtitleInput::External(src.clone()),
        (false, _, Some(i)) if i >= 0 => SubtitleInput::Embedded(i as usize),
        _ => return (None, None),
    };
    let name = t
        .title
        .clone()
        .or_else(|| t.lang.clone())
        .unwrap_or_else(|| "Subtitles".into());
    (
        Some(Subtitle {
            input,
            language: t.lang.clone(),
            name,
            delay: state.sub_delay.unwrap_or(0.0),
        }),
        None,
    )
}
