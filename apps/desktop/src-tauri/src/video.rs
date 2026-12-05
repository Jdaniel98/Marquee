//! Creates the player and, on macOS, the video surface under the webview.
//!
//! `MARQUEE_MPV_MODE` picks the spike variant:
//! - `embedded` (macOS default): render API into an NSView under the webview
//! - `wid`: mpv's own gpu-next output in that NSView (HDR experiment)
//! - `window` (default elsewhere): mpv in its own window

use std::sync::Arc;

use mpv_host::{Player, PlayerOptions, Quality, RenderMode};
use tauri::{AppHandle, Emitter, Manager};

use crate::AppState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Embedded,
    Wid,
    Window,
}

impl Mode {
    pub fn from_env() -> Self {
        match std::env::var("MARQUEE_MPV_MODE").as_deref() {
            Ok("wid") => Mode::Wid,
            Ok("window") => Mode::Window,
            Ok("embedded") => Mode::Embedded,
            _ if cfg!(target_os = "macos") => Mode::Embedded,
            _ => Mode::Window,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Embedded => "embedded",
            Mode::Wid => "wid",
            Mode::Window => "window",
        }
    }
}

/// Render settings. By default, quality is chosen by chip and steps down
/// on its own if frames drop. The environment can pin it for testing:
/// - `MARQUEE_MPV_PROFILE=default|fast|high-quality`: fixed quality, no
///   automatic changes
/// - `MARQUEE_RETINA=0`: render at 1x on Retina screens
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tuning {
    pub quality: Quality,
    pub adaptive: bool,
    pub hidpi: bool,
}

impl Tuning {
    pub fn from_env() -> Self {
        let pinned = match std::env::var("MARQUEE_MPV_PROFILE").as_deref() {
            Ok("fast") => Some(Quality::Fast),
            Ok("high-quality" | "high") => Some(Quality::High),
            Ok("default") => Some(Quality::Default),
            _ => None,
        };
        let hidpi = !matches!(std::env::var("MARQUEE_RETINA").as_deref(), Ok("0" | "off" | "no"));
        Self {
            quality: pinned.unwrap_or_else(default_quality),
            adaptive: pinned.is_none(),
            hidpi,
        }
    }
}

/// Intel Macs have integrated GPUs that can't keep up with mpv's default
/// renderer for 4K; Apple silicon can.
fn default_quality() -> Quality {
    if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Quality::Fast
    } else {
        Quality::Default
    }
}

fn create_player(app: &AppHandle, mode: RenderMode) -> Result<Arc<Player>, mpv_host::Error> {
    let emitter = app.clone();
    let tuning = Tuning::from_env();
    let player = Player::new(
        PlayerOptions {
            mode,
            quality: tuning.quality,
            adaptive: tuning.adaptive,
            ..Default::default()
        },
        move |state| {
            if let Some(entry) = emitter.state::<AppState>().on_player_state(state) {
                let _ = emitter.emit("diary://logged", entry);
            }
            let _ = emitter.emit("player://state", state);
        },
    )?;
    let player = Arc::new(player);
    let _ = app.state::<AppState>().player.set(player.clone());
    if let Ok(core) = app.state::<AppState>().core() {
        match core.subtitle_prefs() {
            Ok(prefs) => crate::apply_subtitle_prefs(&player, &prefs),
            Err(e) => tracing::warn!(error = %e, "couldn't read subtitle settings"),
        }
    }
    tracing::info!(?mode, ?tuning, "player ready");
    Ok(player)
}

#[cfg(target_os = "macos")]
mod platform {
    use std::cell::RefCell;

    use mpv_host::macos::VideoSurface;
    use objc2::MainThreadMarker;

    use super::*;

    thread_local! {
        // AppKit objects stay on the main thread; so does this.
        static SURFACE: RefCell<Option<VideoSurface>> = const { RefCell::new(None) };
    }

    pub fn setup(app: AppHandle, mode: Mode) -> tauri::Result<()> {
        if mode == Mode::Window {
            if let Err(e) = create_player(&app, RenderMode::Window) {
                tracing::error!(error = %e, "player failed to start");
            }
            return Ok(());
        }
        let window = app.get_webview_window("main").expect("main window");
        let handle = app.clone();
        window.with_webview(move |webview| {
            let Some(mtm) = MainThreadMarker::new() else {
                tracing::error!("with_webview did not run on the main thread");
                return;
            };
            let result = (|| -> Result<(), mpv_host::Error> {
                // SAFETY: Tauri hands us its live WKWebView on the main thread.
                let hidpi = Tuning::from_env().hidpi;
                let mut surface = unsafe { VideoSurface::create_below(webview.inner(), hidpi, mtm)? };
                let render_mode = match mode {
                    Mode::Wid => RenderMode::Wid(surface.wid()),
                    _ => RenderMode::Embedded,
                };
                let player = create_player(&handle, render_mode)?;
                if render_mode == RenderMode::Embedded {
                    surface.start_renderer(player.mpv(), player.render_fps_counter(), mtm)?;
                }
                SURFACE.with(|s| *s.borrow_mut() = Some(surface));
                // SAFETY: the same live WKWebView, on the main thread.
                if let Some(view) = unsafe { webview.inner().cast::<objc2_app_kit::NSView>().as_ref() } {
                    crate::airplay::install(view, mtm);
                }
                Ok(())
            })();
            if let Err(e) = result {
                tracing::error!(error = %e, "video surface failed; falling back to a separate window");
                let _ = create_player(&handle, RenderMode::Window);
            }
        })
    }

    pub fn resized(app: &AppHandle) {
        let _ = app.run_on_main_thread(|| {
            if let Some(mtm) = MainThreadMarker::new() {
                SURFACE.with(|s| {
                    if let Some(surface) = s.borrow().as_ref() {
                        surface.resized(mtm);
                    }
                });
            }
        });
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    use super::*;

    pub fn setup(app: AppHandle, mode: Mode) -> tauri::Result<()> {
        if mode != Mode::Window {
            tracing::warn!("embedded video is macOS-only in the spike; using a separate window");
        }
        if let Err(e) = create_player(&app, RenderMode::Window) {
            tracing::error!(error = %e, "player failed to start");
        }
        Ok(())
    }

    pub fn resized(_app: &AppHandle) {}
}

pub use platform::{resized, setup};
