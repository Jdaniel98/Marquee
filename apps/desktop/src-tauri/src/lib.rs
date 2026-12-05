//! Marquee desktop shell: Tauri window, commands for the UI, and the glue
//! between the player and the app core.

mod airplay;
mod cast;
mod commands;
mod torrents;
mod video;

use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use addon_client::ClientConfig;
use marquee_core::{Core, DiaryEntry, ProgressUpdate};
use mpv_host::{Player, PlayerState};
use serde::Deserialize;
use tauri::Manager;

/// Shared state. The player and core start during setup, so commands that
/// run before they're ready get a polite error instead of a panic.
pub struct AppState {
    player: OnceLock<Arc<Player>>,
    core: OnceLock<Core>,
    now_playing: Mutex<Option<NowPlaying>>,
    mode: video::Mode,
    torrents: torrents::Torrents,
    cast: Arc<cast::Cast>,
}

/// What's in the player, so progress can be saved against the right title.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayContext {
    pub video_id: String,
    pub meta_id: String,
    pub kind: String,
    pub name: String,
    pub poster: Option<String>,
    pub background: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    #[serde(default)]
    pub episode_title: Option<String>,
}

struct NowPlaying {
    ctx: PlayContext,
    last_saved: Instant,
    last_position: f64,
}

/// How often progress is written while playing.
const SAVE_EVERY: Duration = Duration::from_secs(10);

impl AppState {
    fn player(&self) -> Result<&Arc<Player>, String> {
        self.player
            .get()
            .ok_or_else(|| "The player is still starting.".to_owned())
    }

    fn core(&self) -> Result<&Core, String> {
        self.core
            .get()
            .ok_or_else(|| "Marquee is still starting.".to_owned())
    }

    /// Called from the player's event thread on every state report. Returns
    /// a Diary entry when this report finished a video for the first time.
    fn on_player_state(&self, state: &PlayerState) -> Option<DiaryEntry> {
        let core = self.core.get()?;
        let mut guard = self.now_playing.lock().unwrap_or_else(|e| e.into_inner());
        let np = guard.as_mut()?;
        let (Some(position), Some(duration)) = (state.position, state.duration) else {
            return None;
        };
        if !state.loaded || duration <= 0.0 {
            return None;
        }
        let moved = (position - np.last_position).abs();
        let due = np.last_saved.elapsed() >= SAVE_EVERY || state.paused || state.ended || moved > 30.0;
        if !due || moved < 0.5 {
            return None;
        }
        let position = if state.ended { duration } else { position };
        Self::save(core, np, position, duration)
    }

    /// Write progress for what's playing; a Diary entry comes back when this
    /// finished the video for the first time.
    fn save(core: &Core, np: &mut NowPlaying, position: f64, duration: f64) -> Option<DiaryEntry> {
        let c = &np.ctx;
        let update = ProgressUpdate {
            video_id: c.video_id.clone(),
            meta_id: c.meta_id.clone(),
            kind: c.kind.clone(),
            name: c.name.clone(),
            poster: c.poster.clone(),
            background: c.background.clone(),
            season: c.season,
            episode: c.episode,
            position,
            duration,
            episode_title: c.episode_title.clone(),
        };
        match core.save_progress(&update) {
            Ok(logged) => {
                np.last_saved = Instant::now();
                np.last_position = update.position;
                logged
            }
            Err(e) => {
                tracing::warn!(error = %e, "couldn't save progress");
                None
            }
        }
    }
}

/// What AirPlay needs from the rest of the app.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
impl AppState {
    /// Where mpv is, to continue on the TV from there.
    fn player_position(&self) -> Option<f64> {
        self.player.get()?.state().position
    }

    fn pause_local(&self, paused: bool) {
        if let Some(p) = self.player.get() {
            let _ = p.set_property("pause", mpv_host::PropValue::Flag(paused));
        }
    }

    fn seek_local(&self, position: f64) {
        if let Some(p) = self.player.get() {
            let _ = p.command("seek", &[format!("{position:.3}"), "absolute".into()]);
        }
    }

    /// Stop repackaging (AirPlay ended, or nobody picked a TV).
    fn stop_cast(&self) {
        self.cast.stop_in_background();
    }

    /// Progress while the TV plays, so resume, Up Next and the Diary work.
    fn save_external_progress(&self, position: f64, duration: f64) -> Option<DiaryEntry> {
        let core = self.core.get()?;
        let mut guard = self.now_playing.lock().unwrap_or_else(|e| e.into_inner());
        let np = guard.as_mut()?;
        if duration <= 0.0 {
            return None;
        }
        let logged = Self::save(core, np, position, duration);
        np.last_position = position;
        logged
    }
}

/// Hands the stored subtitle settings to the player.
pub(crate) fn apply_subtitle_prefs(player: &Player, prefs: &marquee_core::SubtitlePrefs) {
    player.set_subtitle_style(&mpv_host::SubtitleStyle {
        scale: prefs.scale,
        background: prefs.background,
        position: prefs.position,
    });
    player.set_track_prefs(&mpv_host::TrackPrefs {
        auto_subtitles: prefs.auto_subtitles,
        subtitle_lang: prefs.language.clone(),
        audio_lang: prefs.audio_language.clone(),
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,marquee_lib=debug".into()),
        )
        .init();

    let mode = video::Mode::from_env();

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            player: OnceLock::new(),
            core: OnceLock::new(),
            now_playing: Mutex::new(None),
            mode,
            torrents: torrents::Torrents::default(),
            cast: Arc::default(),
        })
        .setup(move |app| {
            let db_path = app.path().app_data_dir()?.join("marquee.db");
            let core = Core::open(&db_path, ClientConfig::default())
                .map_err(|e| format!("couldn't open {}: {e}", db_path.display()))?;
            let refresh = core.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = refresh.refresh_manifests().await {
                    tracing::warn!(error = %e, "manifest refresh failed");
                }
            });
            let _ = app.state::<AppState>().core.set(core);
            app.state::<AppState>()
                .torrents
                .set_dir(app.path().app_cache_dir()?.join("torrents"));
            app.state::<AppState>()
                .cast
                .set_dir(app.path().app_cache_dir()?.join("airplay"));
            video::setup(app.handle().clone(), mode)?;
            airplay::start_polling(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            if matches!(
                event,
                tauri::WindowEvent::Resized(_) | tauri::WindowEvent::ScaleFactorChanged { .. }
            ) {
                video::resized(window.app_handle());
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::player_load,
            commands::player_play,
            commands::player_command,
            commands::player_set,
            commands::player_state,
            commands::spike_info,
            commands::home_rows,
            commands::catalog,
            commands::search,
            commands::meta,
            commands::streams,
            commands::up_next,
            commands::continue_watching,
            commands::dismiss_continue,
            commands::library_list,
            commands::library_add,
            commands::library_remove,
            commands::memberships,
            commands::playlists_list,
            commands::playlist_get,
            commands::playlist_create,
            commands::playlist_update,
            commands::playlist_delete,
            commands::playlist_add,
            commands::playlist_remove,
            commands::playlist_reorder,
            commands::skip_segments,
            commands::skip_prefs,
            commands::set_skip_prefs,
            commands::player_add_subtitle,
            commands::subtitles,
            commands::subtitle_prefs,
            commands::set_subtitle_prefs,
            commands::episode_art,
            commands::diary,
            commands::diary_stats,
            commands::diary_for_title,
            commands::diary_add,
            commands::diary_update,
            commands::diary_delete,
            commands::airplay_place,
            commands::airplay_prepare,
            commands::airplay_resubtitle,
            commands::airplay_control,
            commands::torrent_stats,
            commands::torrent_prefs,
            commands::set_torrent_prefs,
            commands::torrent_cache_size,
            commands::torrent_clear_cache,
            commands::ratings,
            commands::mdblist_status,
            commands::mdblist_set_key,
            commands::mdblist_test,
            commands::mdblist_clear_key,
            commands::tmdb_status,
            commands::tmdb_set_key,
            commands::tmdb_clear_key,
            commands::addons_list,
            commands::addon_install,
            commands::addon_remove,
            commands::addon_set_enabled,
            commands::addons_reorder,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Marquee");
}
