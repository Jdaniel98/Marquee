//! The torrent engine as the app runs it: started on first use (so nothing
//! listens on the network until a torrent is played), closed with the
//! video, and restarted when its settings change.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use marquee_core::TorrentPrefs;
use marquee_torrent::{Engine, EngineOptions, Opened, Request, Stats};
use tokio::sync::Mutex;

#[derive(Default)]
pub struct Torrents {
    dir: std::sync::OnceLock<PathBuf>,
    engine: Mutex<Option<Arc<Engine>>>,
    /// Info hash of the torrent in the player, if any.
    active: std::sync::Mutex<Option<String>>,
}

impl Torrents {
    pub fn set_dir(&self, dir: PathBuf) {
        let _ = self.dir.set(dir);
    }

    fn dir(&self) -> Result<PathBuf, String> {
        self.dir
            .get()
            .cloned()
            .ok_or_else(|| "Marquee is still starting.".to_owned())
    }

    async fn engine(&self, prefs: &TorrentPrefs) -> Result<Arc<Engine>, String> {
        let mut slot = self.engine.lock().await;
        if let Some(e) = slot.as_ref() {
            let o = e.options();
            if o.upload == prefs.upload && o.cache_limit == prefs.cache_bytes() {
                return Ok(e.clone());
            }
        }
        // Settings changed since it started: start again with the new ones.
        if let Some(old) = slot.take() {
            old.shutdown().await;
        }
        let engine = Engine::start(EngineOptions {
            cache_dir: self.dir()?,
            upload: prefs.upload,
            cache_limit: prefs.cache_bytes(),
        })
        .await
        .map_err(|e| e.to_string())?;
        *slot = Some(engine.clone());
        Ok(engine)
    }

    /// Open a torrent for the player, closing the previous one.
    pub async fn open(&self, prefs: &TorrentPrefs, req: Request) -> Result<Opened, String> {
        if !prefs.enabled {
            return Err("Torrent streaming is off. Turn it on in Settings › Torrent streaming.".into());
        }
        let engine = self.engine(prefs).await?;
        let opened = engine.open(&req).await.map_err(|e| e.to_string())?;
        let previous = self
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replace(opened.info_hash.clone());
        if let Some(prev) = previous.filter(|p| *p != opened.info_hash) {
            engine.close(&prev).await;
        }
        Ok(opened)
    }

    /// A home-network link to an opened stream, for AirPlay. `None` if the
    /// machine has no network address to share on.
    pub async fn share_on_lan(&self, opened: &Opened) -> Option<String> {
        let engine = self.engine.lock().await.clone()?;
        match engine.share_on_lan(opened).await {
            Ok(url) => Some(url),
            Err(e) => {
                tracing::info!(error = %e, "torrent not shared for AirPlay");
                None
            }
        }
    }

    /// The player moved on from torrents (stopped, or plays a direct link).
    pub async fn close_active(&self) {
        let active = self.active.lock().unwrap_or_else(|e| e.into_inner()).take();
        let Some(hash) = active else { return };
        if let Some(engine) = self.engine.lock().await.clone() {
            engine.close(&hash).await;
        }
    }

    pub async fn stats(&self) -> Option<Stats> {
        let hash = self.active.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
        self.engine.lock().await.as_ref()?.stats(&hash)
    }

    pub fn cache_size(&self) -> Result<u64, String> {
        Ok(marquee_torrent::cache_size(&self.dir()?))
    }

    /// Clear the cache, keeping the torrent that's playing.
    pub fn clear_cache(&self) -> Result<u64, String> {
        let keep: HashSet<String> = self
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect();
        Ok(marquee_torrent::clear_cache(&self.dir()?, &keep))
    }

    /// Settings changed: stop an idle engine so the next torrent starts it
    /// with the new ones. One that's playing picks them up next time.
    pub async fn settings_changed(&self, prefs: &TorrentPrefs) {
        let playing = self.active.lock().unwrap_or_else(|e| e.into_inner()).is_some();
        if playing && prefs.enabled {
            return;
        }
        if !prefs.enabled {
            self.active.lock().unwrap_or_else(|e| e.into_inner()).take();
        }
        if let Some(engine) = self.engine.lock().await.take() {
            engine.shutdown().await;
        }
    }
}
