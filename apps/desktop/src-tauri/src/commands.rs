//! Commands the UI can call. Every argument from the webview is treated as
//! untrusted: the player and core check what they're given.

use std::collections::BTreeMap;
use std::time::Instant;

use addon_client::{Meta, MetaPreview};
use marquee_core::{
    CatalogRow, DiaryEdit, DiaryEntry, DiaryInput, DiaryStats, EpisodeArt, InstalledAddon, Memberships,
    Playlist, Progress, Rating, SavedTitle, Segment, SkipPrefs, SkipQuery, StreamGroup, SubtitlePrefs,
    SubtitleSource, TitleRef, TorrentPrefs, UpNext,
};
use mpv_host::{LoadOptions, PlayerState, PropValue};
use serde::{Deserialize, Serialize};
use tauri::State;
use tauri::ipc::Channel;

use crate::{AppState, NowPlaying, PlayContext};

type CmdResult<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

// ---------- Player ----------

/// Play a bare URL or file (the spike's source bar). Not tracked.
#[tauri::command]
pub fn player_load(state: State<'_, AppState>, source: String) -> CmdResult<()> {
    *state.now_playing.lock().unwrap_or_else(|e| e.into_inner()) = None;
    state.player()?.load(&source).map_err(err)
}

/// A torrent to play, as the addon described it.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TorrentSource {
    info_hash: String,
    #[serde(default)]
    file_idx: Option<u32>,
    #[serde(default)]
    file_name: Option<String>,
    #[serde(default)]
    sources: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayRequest {
    /// A direct link. Ignored when `torrent` is set.
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    torrent: Option<TorrentSource>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    item: PlayContext,
    /// Start from the beginning even if there's saved progress.
    #[serde(default)]
    from_start: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayResult {
    /// Where playback resumed, if it did.
    resumed_at: Option<f64>,
}

/// Play a title's stream, resuming where it was left and saving progress.
/// A torrent is opened in the engine first (finding peers can take a while),
/// and played from the engine's local address.
#[tauri::command]
pub async fn player_play(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    req: PlayRequest,
) -> CmdResult<PlayResult> {
    let core = state.core()?;
    let is_torrent = req.torrent.is_some();
    // Whatever was being repackaged for the TV belongs to the last video.
    state.cast.set_source(None);
    let url = match req.torrent {
        Some(t) => {
            let prefs = core.torrent_prefs().map_err(err)?;
            let opened = state
                .torrents
                .open(
                    &prefs,
                    marquee_torrent::Request {
                        info_hash: t.info_hash,
                        file_idx: t.file_idx.map(|i| i as usize),
                        file_name: t.file_name,
                        sources: t.sources.into_iter().take(60).collect(),
                        season: req.item.season,
                        episode: req.item.episode,
                        peers: vec![],
                    },
                )
                .await?;
            // The TV can't reach 127.0.0.1, so AirPlay gets a home-network
            // link to the same stream (same one-time token).
            if cfg!(target_os = "macos") {
                let lan = state.torrents.share_on_lan(&opened).await;
                crate::airplay::set_source(&app, lan.map(crate::airplay::Item::direct));
            }
            opened.url
        }
        None => {
            state.torrents.close_active().await;
            req.url
                .ok_or_else(|| "This source has no link to play.".to_owned())?
        }
    };
    let resumed_at = if req.from_start {
        None
    } else {
        core.progress(&req.item.video_id)
            .map_err(err)?
            .filter(|p| !p.finished && p.position >= 30.0)
            .map(|p| (p.position - 5.0).max(0.0))
    };
    // The TV fetches the stream itself, so only links it could reach are
    // offered to AirPlay. Torrents were handled above.
    if !is_torrent {
        let shareable = crate::airplay::shareable(&url, !req.headers.is_empty());
        crate::airplay::set_source(&app, shareable.then(|| crate::airplay::Item::direct(url.clone())));
    }
    // If the TV can't play it as it is, Marquee can repackage it on request;
    // ffmpeg runs here, so the local torrent link is fine.
    state.cast.set_source(Some(crate::cast::Source {
        url: url.clone(),
        headers: req.headers.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
    }));
    let opts = LoadOptions {
        start: resumed_at,
        headers: req.headers.into_iter().collect(),
    };
    state.player()?.load_with(&url, &opts).map_err(err)?;
    *state.now_playing.lock().unwrap_or_else(|e| e.into_inner()) = Some(NowPlaying {
        ctx: req.item,
        last_saved: Instant::now(),
        last_position: resumed_at.unwrap_or(0.0),
    });
    Ok(PlayResult { resumed_at })
}

#[tauri::command]
pub async fn player_command(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    name: String,
    args: Vec<String>,
) -> CmdResult<()> {
    state.player()?.command(&name, &args).map_err(err)?;
    if name == "stop" {
        crate::airplay::control(&app, crate::airplay::Control::Stop);
        crate::airplay::set_source(&app, None);
        crate::airplay::place(&app, None);
        *state.now_playing.lock().unwrap_or_else(|e| e.into_inner()) = None;
        state.cast.set_source(None);
        state.torrents.close_active().await;
    }
    Ok(())
}

#[tauri::command]
pub fn player_set(state: State<'_, AppState>, name: String, value: PropValue) -> CmdResult<()> {
    state.player()?.set_property(&name, value).map_err(err)
}

#[tauri::command]
pub fn player_state(state: State<'_, AppState>) -> CmdResult<PlayerState> {
    Ok(state.player()?.state())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpikeInfo {
    mode: &'static str,
    platform: &'static str,
    mpv_version: Option<String>,
    ready: bool,
    retina: bool,
}

#[tauri::command]
pub fn spike_info(state: State<'_, AppState>) -> SpikeInfo {
    let p = state.player.get();
    SpikeInfo {
        mode: state.mode.as_str(),
        platform: std::env::consts::OS,
        mpv_version: p.and_then(|p| p.get_string("mpv-version")),
        ready: p.is_some() && state.core.get().is_some(),
        retina: crate::video::Tuning::from_env().hidpi,
    }
}

// ---------- Browse ----------

#[tauri::command]
pub fn home_rows(state: State<'_, AppState>) -> CmdResult<Vec<CatalogRow>> {
    state.core()?.home_rows().map_err(err)
}

#[tauri::command]
pub async fn catalog(
    state: State<'_, AppState>,
    addon_url: String,
    kind: String,
    id: String,
    skip: Option<u32>,
    genre: Option<String>,
) -> CmdResult<Vec<MetaPreview>> {
    let skip = skip.filter(|s| *s > 0).map(|s| s.to_string());
    let mut extra: Vec<(&str, &str)> = vec![];
    if let Some(g) = genre.as_deref() {
        extra.push(("genre", g));
    }
    if let Some(s) = skip.as_deref() {
        extra.push(("skip", s));
    }
    state
        .core()?
        .catalog(&addon_url, &kind, &id, &extra)
        .await
        .map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchRow {
    row: CatalogRow,
    items: Vec<MetaPreview>,
}

#[tauri::command]
pub async fn search(state: State<'_, AppState>, query: String) -> CmdResult<Vec<SearchRow>> {
    if query.len() > 200 {
        return Err("Search is too long.".into());
    }
    let rows = state.core()?.search(&query).await.map_err(err)?;
    Ok(rows
        .into_iter()
        .map(|(row, items)| SearchRow { row, items })
        .collect())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MetaDetails {
    meta: Meta,
    progress: Vec<Progress>,
}

#[tauri::command]
pub async fn meta(state: State<'_, AppState>, kind: String, id: String) -> CmdResult<MetaDetails> {
    let core = state.core()?;
    let meta = core.meta(&kind, &id).await.map_err(err)?;
    let progress = core.progress_for_meta(&meta.id).map_err(err)?;
    Ok(MetaDetails { meta, progress })
}

/// Streams arrive on `on_group`, one message per addon, fastest first.
/// Resolves with the number of addons asked once all have answered.
#[tauri::command]
pub async fn streams(
    state: State<'_, AppState>,
    kind: String,
    id: String,
    on_group: Channel<StreamGroup>,
) -> CmdResult<usize> {
    state
        .core()?
        .streams(&kind, &id, |g| {
            let _ = on_group.send(g);
        })
        .await
        .map_err(err)
}

/// The episode after `video_id`, with a source matching `binge_group` if
/// one exists. Called about a minute before the end of an episode.
#[tauri::command]
pub async fn up_next(
    state: State<'_, AppState>,
    kind: String,
    meta_id: String,
    video_id: String,
    binge_group: Option<String>,
    addon_url: Option<String>,
) -> CmdResult<Option<UpNext>> {
    state
        .core()?
        .up_next(
            &kind,
            &meta_id,
            &video_id,
            binge_group.as_deref(),
            addon_url.as_deref(),
        )
        .await
        .map_err(err)
}

#[tauri::command]
pub fn continue_watching(state: State<'_, AppState>) -> CmdResult<Vec<Progress>> {
    state.core()?.continue_watching(20).map_err(err)
}

#[tauri::command]
pub fn dismiss_continue(state: State<'_, AppState>, meta_id: String) -> CmdResult<()> {
    state.core()?.dismiss_continue(&meta_id).map_err(err)
}

// ---------- Library ----------

#[tauri::command]
pub fn library_list(state: State<'_, AppState>) -> CmdResult<Vec<SavedTitle>> {
    state.core()?.library().map_err(err)
}

#[tauri::command]
pub fn library_add(state: State<'_, AppState>, title: TitleRef) -> CmdResult<()> {
    state.core()?.library_add(&title).map_err(err)
}

#[tauri::command]
pub fn library_remove(state: State<'_, AppState>, meta_id: String) -> CmdResult<()> {
    state.core()?.library_remove(&meta_id).map_err(err)
}

#[tauri::command]
pub fn memberships(state: State<'_, AppState>, meta_id: String) -> CmdResult<Memberships> {
    state.core()?.memberships(&meta_id).map_err(err)
}

#[tauri::command]
pub fn playlists_list(state: State<'_, AppState>) -> CmdResult<Vec<Playlist>> {
    state.core()?.playlists().map_err(err)
}

#[derive(Serialize)]
pub struct PlaylistDetails {
    playlist: Playlist,
    items: Vec<SavedTitle>,
}

#[tauri::command]
pub fn playlist_get(state: State<'_, AppState>, id: i64) -> CmdResult<PlaylistDetails> {
    let core = state.core()?;
    Ok(PlaylistDetails {
        playlist: core.playlist(id).map_err(err)?,
        items: core.playlist_items(id).map_err(err)?,
    })
}

#[tauri::command]
pub fn playlist_create(
    state: State<'_, AppState>,
    name: String,
    description: Option<String>,
) -> CmdResult<Playlist> {
    state
        .core()?
        .playlist_create(&name, description.as_deref())
        .map_err(err)
}

#[tauri::command]
pub fn playlist_update(
    state: State<'_, AppState>,
    id: i64,
    name: String,
    description: Option<String>,
) -> CmdResult<()> {
    state
        .core()?
        .playlist_update(id, &name, description.as_deref())
        .map_err(err)
}

#[tauri::command]
pub fn playlist_delete(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    state.core()?.playlist_delete(id).map_err(err)
}

#[tauri::command]
pub fn playlist_add(state: State<'_, AppState>, id: i64, title: TitleRef) -> CmdResult<()> {
    state.core()?.playlist_add(id, &title).map_err(err)
}

#[tauri::command]
pub fn playlist_remove(state: State<'_, AppState>, id: i64, meta_id: String) -> CmdResult<()> {
    state.core()?.playlist_remove(id, &meta_id).map_err(err)
}

#[tauri::command]
pub fn playlist_reorder(state: State<'_, AppState>, id: i64, meta_ids: Vec<String>) -> CmdResult<()> {
    state.core()?.playlist_reorder(id, &meta_ids).map_err(err)
}

// ---------- Skip Engine ----------

/// Skip segments for what's playing: the file's chapters, plus the online
/// databases when `query` names a title. Call once the file has loaded.
#[tauri::command]
pub async fn skip_segments(state: State<'_, AppState>, query: Option<SkipQuery>) -> CmdResult<Vec<Segment>> {
    let chapters = state.player()?.chapters();
    Ok(state.core()?.skip_segments(query.as_ref(), &chapters).await)
}

#[tauri::command]
pub fn skip_prefs(state: State<'_, AppState>) -> CmdResult<SkipPrefs> {
    state.core()?.skip_prefs().map_err(err)
}

#[tauri::command]
pub fn set_skip_prefs(state: State<'_, AppState>, prefs: SkipPrefs) -> CmdResult<()> {
    state.core()?.set_skip_prefs(prefs).map_err(err)
}

// ---------- Subtitles ----------

/// Load an addon's subtitle file into the player, optionally selecting it.
#[tauri::command]
pub fn player_add_subtitle(
    state: State<'_, AppState>,
    url: String,
    label: String,
    lang: String,
    select: bool,
) -> CmdResult<()> {
    state
        .player()?
        .add_subtitle(&url, &label, &lang, select)
        .map_err(err)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamSubtitle {
    addon_name: String,
    #[serde(flatten)]
    subtitle: addon_client::Subtitle,
}

/// Subtitle files for a title: the chosen stream's own, then every
/// subtitle addon's.
#[tauri::command]
pub async fn subtitles(
    state: State<'_, AppState>,
    kind: String,
    id: String,
    from_stream: Vec<StreamSubtitle>,
) -> CmdResult<Vec<SubtitleSource>> {
    let from_stream = from_stream
        .into_iter()
        .take(50)
        .map(|s| (s.addon_name, s.subtitle))
        .collect();
    state
        .core()?
        .subtitles(&kind, &id, from_stream)
        .await
        .map_err(err)
}

#[tauri::command]
pub fn subtitle_prefs(state: State<'_, AppState>) -> CmdResult<SubtitlePrefs> {
    state.core()?.subtitle_prefs().map_err(err)
}

/// Save subtitle settings and apply them to the player straight away.
#[tauri::command]
pub fn set_subtitle_prefs(state: State<'_, AppState>, prefs: SubtitlePrefs) -> CmdResult<()> {
    state.core()?.set_subtitle_prefs(prefs.clone()).map_err(err)?;
    if let Ok(player) = state.player() {
        crate::apply_subtitle_prefs(player, &prefs);
    }
    Ok(())
}

// ---------- Artwork ----------

/// High-resolution stills for one season, when a TMDB key is set.
#[tauri::command]
pub async fn episode_art(
    state: State<'_, AppState>,
    meta_id: String,
    season: u32,
) -> CmdResult<Option<Vec<EpisodeArt>>> {
    state.core()?.episode_art(&meta_id, season).await.map_err(err)
}

#[tauri::command]
pub fn tmdb_status(state: State<'_, AppState>) -> CmdResult<bool> {
    state.core()?.tmdb_configured().map_err(err)
}

/// Checks the key with TMDB before saving it. The key never goes back to
/// the webview.
#[tauri::command]
pub async fn tmdb_set_key(state: State<'_, AppState>, key: String) -> CmdResult<()> {
    state.core()?.tmdb_set_key(&key).await.map_err(err)
}

#[tauri::command]
pub fn tmdb_clear_key(state: State<'_, AppState>) -> CmdResult<()> {
    state.core()?.tmdb_clear_key().map_err(err)
}

// ---------- Diary ----------

#[tauri::command]
pub fn diary(
    state: State<'_, AppState>,
    year: Option<i32>,
    before: Option<i64>,
) -> CmdResult<Vec<DiaryEntry>> {
    state.core()?.diary(year, before, 200).map_err(err)
}

#[tauri::command]
pub fn diary_stats(state: State<'_, AppState>, year: Option<i32>) -> CmdResult<DiaryStats> {
    state.core()?.diary_stats(year).map_err(err)
}

#[tauri::command]
pub fn diary_for_title(state: State<'_, AppState>, meta_id: String) -> CmdResult<Vec<DiaryEntry>> {
    state.core()?.diary_for_title(&meta_id).map_err(err)
}

#[tauri::command]
pub fn diary_add(state: State<'_, AppState>, input: DiaryInput) -> CmdResult<DiaryEntry> {
    state.core()?.diary_add(input).map_err(err)
}

#[tauri::command]
pub fn diary_update(state: State<'_, AppState>, id: i64, edit: DiaryEdit) -> CmdResult<DiaryEntry> {
    state.core()?.diary_update(id, edit).map_err(err)
}

#[tauri::command]
pub fn diary_delete(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    state.core()?.diary_delete(id).map_err(err)
}

// ---------- AirPlay ----------

/// Show Apple's AirPlay button over the player's slot, or hide it.
#[tauri::command]
pub fn airplay_place(app: tauri::AppHandle, rect: Option<crate::airplay::Rect>) {
    crate::airplay::place(&app, rect);
}

/// Repackage what's playing into something the TV can play (MKV, a link
/// that needs headers, or anything with subtitles on), from `at` or where
/// the person is. The AirPlay button then hands that to the TV; while
/// AirPlaying, the TV switches to it. Takes a few seconds; ffmpeg must be
/// installed. Returns a note when the subtitles can't go along.
async fn repackage(app: &tauri::AppHandle, state: &AppState, at: Option<f64>) -> CmdResult<Option<String>> {
    let ps = state.player()?.state();
    let at = at.or(ps.position).unwrap_or(0.0);
    let (session, note) = state.cast.start_at(&ps, at).await.map_err(cast_error)?;
    let subtitles = session.url.ends_with("master.m3u8");
    crate::airplay::set_source(
        app,
        Some(crate::airplay::Item {
            url: session.url,
            offset: session.offset,
            full_duration: ps.duration,
            prepared: true,
            subtitles,
        }),
    );
    Ok(note)
}

#[tauri::command]
pub async fn airplay_prepare(app: tauri::AppHandle, state: State<'_, AppState>) -> CmdResult<Option<String>> {
    repackage(&app, &state, None).await
}

/// The subtitles changed while the TV plays: remake the stream from where
/// the TV is, so it shows the new ones.
#[tauri::command]
pub async fn airplay_resubtitle(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    position: f64,
) -> CmdResult<Option<String>> {
    if !position.is_finite() || position < 0.0 {
        return Err("bad position".into());
    }
    repackage(&app, &state, Some(position)).await
}

/// ffmpeg's errors, in words a person can act on.
fn cast_error(e: String) -> String {
    if e.contains("ffmpeg isn't installed") {
        "AirPlay for this file needs ffmpeg. Install it with `sudo port install ffmpeg` (MacPorts) or `brew install ffmpeg`, then try again.".into()
    } else {
        e
    }
}

/// Play, pause, seek or stop while the TV is playing.
#[tauri::command]
pub async fn airplay_control(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    action: String,
    position: Option<f64>,
) -> CmdResult<()> {
    use crate::airplay::Control;
    let c = match (action.as_str(), position) {
        ("play", _) => Control::Play,
        ("pause", _) => Control::Pause,
        ("seek", Some(p)) if p.is_finite() && p >= 0.0 => Control::Seek(p),
        ("stop", _) => Control::Stop,
        _ => return Err(format!("unknown AirPlay action `{action}`")),
    };
    // A repackaged stream only has what ffmpeg has made so far. Seeking
    // outside that starts a new session there; the TV keeps going.
    if let (Control::Seek(target), Some(session)) = (&c, state.cast.session()) {
        let made = state.cast.produced().await;
        let outside = *target < session.offset || *target > session.offset + made - 4.0;
        if outside {
            repackage(&app, &state, Some(*target)).await?;
            return Ok(());
        }
    }
    crate::airplay::control(&app, c);
    Ok(())
}

// ---------- Torrents ----------

/// Peers, speeds and progress of the torrent in the player.
#[tauri::command]
pub async fn torrent_stats(state: State<'_, AppState>) -> CmdResult<Option<marquee_torrent::Stats>> {
    Ok(state.torrents.stats().await)
}

#[tauri::command]
pub fn torrent_prefs(state: State<'_, AppState>) -> CmdResult<TorrentPrefs> {
    state.core()?.torrent_prefs().map_err(err)
}

#[tauri::command]
pub async fn set_torrent_prefs(state: State<'_, AppState>, prefs: TorrentPrefs) -> CmdResult<()> {
    state.core()?.set_torrent_prefs(prefs.clone()).map_err(err)?;
    state.torrents.settings_changed(&prefs).await;
    Ok(())
}

#[tauri::command]
pub fn torrent_cache_size(state: State<'_, AppState>) -> CmdResult<u64> {
    state.torrents.cache_size()
}

#[tauri::command]
pub fn torrent_clear_cache(state: State<'_, AppState>) -> CmdResult<u64> {
    state.torrents.clear_cache()
}

// ---------- Ratings ----------

/// Letterboxd, Rotten Tomatoes, IMDb and Metacritic scores, when an
/// MDBList key is set. `None` without one, so the UI keeps the addon's.
#[tauri::command]
pub async fn ratings(state: State<'_, AppState>, kind: String, id: String) -> CmdResult<Option<Vec<Rating>>> {
    state.core()?.ratings(&kind, &id).await.map_err(err)
}

#[tauri::command]
pub fn mdblist_status(state: State<'_, AppState>) -> CmdResult<bool> {
    state.core()?.mdblist_configured().map_err(err)
}

/// Checks the key with MDBList before saving it. The key never goes back
/// to the webview.
#[tauri::command]
pub async fn mdblist_set_key(state: State<'_, AppState>, key: String) -> CmdResult<Vec<Rating>> {
    state.core()?.mdblist_set_key(&key).await.map_err(err)
}

/// Look up a well-known film with the saved key, to show it works.
#[tauri::command]
pub async fn mdblist_test(state: State<'_, AppState>) -> CmdResult<Vec<Rating>> {
    state.core()?.mdblist_test().await.map_err(err)
}

#[tauri::command]
pub fn mdblist_clear_key(state: State<'_, AppState>) -> CmdResult<()> {
    state.core()?.mdblist_clear_key().map_err(err)
}

// ---------- Addons ----------

#[tauri::command]
pub fn addons_list(state: State<'_, AppState>) -> CmdResult<Vec<InstalledAddon>> {
    state.core()?.addons().map_err(err)
}

#[tauri::command]
pub async fn addon_install(state: State<'_, AppState>, url: String) -> CmdResult<InstalledAddon> {
    state.core()?.install_addon(&url).await.map_err(err)
}

#[tauri::command]
pub fn addon_remove(state: State<'_, AppState>, url: String) -> CmdResult<()> {
    state.core()?.remove_addon(&url).map_err(err)
}

#[tauri::command]
pub fn addon_set_enabled(state: State<'_, AppState>, url: String, enabled: bool) -> CmdResult<()> {
    state.core()?.set_addon_enabled(&url, enabled).map_err(err)
}

#[tauri::command]
pub fn addons_reorder(state: State<'_, AppState>, urls: Vec<String>) -> CmdResult<()> {
    state.core()?.reorder_addons(&urls).map_err(err)
}
