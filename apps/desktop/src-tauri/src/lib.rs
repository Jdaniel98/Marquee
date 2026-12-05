//! Marquee desktop shell: Tauri window, player commands, and a catalog call
//! for the spike UI.

mod video;

use std::sync::{Arc, OnceLock};

use addon_client::{AddonClient, ClientConfig, MetaPreview};
use mpv_host::{Player, PlayerState, PropValue};
use serde::Serialize;
use tauri::{Manager, State};

/// Shared state. The player is created once the webview exists, so it
/// starts empty and commands fail politely until it's ready.
pub struct AppState {
    player: OnceLock<Arc<Player>>,
    addons: AddonClient,
    mode: video::Mode,
}

type CmdResult<T> = Result<T, String>;

fn player(state: &AppState) -> CmdResult<&Arc<Player>> {
    state
        .player
        .get()
        .ok_or_else(|| "The player is still starting.".to_owned())
}

#[tauri::command]
fn player_load(state: State<'_, AppState>, source: String) -> CmdResult<()> {
    player(&state)?.load(&source).map_err(|e| e.to_string())
}

#[tauri::command]
fn player_command(state: State<'_, AppState>, name: String, args: Vec<String>) -> CmdResult<()> {
    player(&state)?.command(&name, &args).map_err(|e| e.to_string())
}

#[tauri::command]
fn player_set(state: State<'_, AppState>, name: String, value: PropValue) -> CmdResult<()> {
    player(&state)?
        .set_property(&name, value)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn player_state(state: State<'_, AppState>) -> CmdResult<PlayerState> {
    Ok(player(&state)?.state())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SpikeInfo {
    mode: &'static str,
    platform: &'static str,
    mpv_version: Option<String>,
    ready: bool,
}

#[tauri::command]
fn spike_info(state: State<'_, AppState>) -> SpikeInfo {
    let p = state.player.get();
    SpikeInfo {
        mode: state.mode.as_str(),
        platform: std::env::consts::OS,
        mpv_version: p.and_then(|p| p.get_string("mpv-version")),
        ready: p.is_some(),
    }
}

/// Top titles from Cinemeta, for the spike's poster row.
#[tauri::command]
async fn catalog_top(state: State<'_, AppState>, kind: String) -> CmdResult<Vec<MetaPreview>> {
    if kind != "movie" && kind != "series" {
        return Err("kind must be movie or series".into());
    }
    let addon = state
        .addons
        .parse_url(addon_client::CINEMETA_URL)
        .map_err(|e| e.to_string())?;
    let res = state
        .addons
        .catalog(&addon, &kind, "top", &[])
        .await
        .map_err(|e| e.to_string())?;
    Ok(res.metas.into_iter().take(20).collect())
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
    let addons = AddonClient::new(ClientConfig::default()).expect("HTTP client");

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            player: OnceLock::new(),
            addons,
            mode,
        })
        .setup(move |app| {
            video::setup(app.handle().clone(), mode)?;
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
            player_load,
            player_command,
            player_set,
            player_state,
            spike_info,
            catalog_top
        ])
        .run(tauri::generate_context!())
        .expect("error while running Marquee");
}
