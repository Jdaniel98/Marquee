//! AirPlay: hand the current video to an Apple TV or AirPlay 2 TV.
//!
//! mpv can't AirPlay, so Marquee keeps a hidden `AVPlayer` loaded with the
//! same stream and puts Apple's AirPlay button (`AVRoutePickerView`) over
//! the web player's button slot. When the person picks a TV, AVPlayer goes
//! external: it seeks to where mpv was and plays, and mpv pauses. Picking
//! the Mac again (or Stop AirPlay) hands back the other way.
//!
//! The TV fetches the stream itself, so only plain http(s) links on the
//! network work: no request headers, no 127.0.0.1. The UI decides from the
//! container and codecs whether to offer the button at all.

// Only macOS has AirPlay; elsewhere these types exist for the commands.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use serde::{Deserialize, Serialize};

/// Where the web player's AirPlay slot is, in CSS pixels from the top left
/// of the window.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Sent to the UI as `airplay://state` while AirPlay is in use.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AirplayState {
    pub active: bool,
    pub position: Option<f64>,
    pub duration: Option<f64>,
    pub paused: bool,
}

/// A stream the TV could fetch by itself: http(s), not on this machine,
/// and needing no extra request headers.
pub fn shareable(url: &str, has_headers: bool) -> bool {
    if has_headers {
        return false;
    }
    let Ok(u) = url::Url::parse(url) else { return false };
    let local = match u.host() {
        Some(url::Host::Domain(d)) => d.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => true,
    };
    matches!(u.scheme(), "http" | "https") && !local
}

#[cfg(target_os = "macos")]
mod platform {
    use std::cell::RefCell;
    use std::time::{Duration, Instant};

    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSColor, NSView, NSWindowOrderingMode};
    use objc2_av_foundation::{AVPlayer, AVPlayerItem};
    use objc2_av_kit::{AVRoutePickerView, AVRoutePickerViewButtonState};
    use objc2_core_media::CMTime;
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, NSURL};
    use tauri::{AppHandle, Emitter, Manager};

    use super::{AirplayState, Rect};
    use crate::AppState;

    struct Bridge {
        picker: Retained<AVRoutePickerView>,
        player: Retained<AVPlayer>,
        /// The webview's superview, for converting coordinates.
        parent: Retained<NSView>,
        active: bool,
        last_saved: Instant,
    }

    thread_local! {
        // AppKit and AVFoundation objects stay on the main thread.
        static BRIDGE: RefCell<Option<Bridge>> = const { RefCell::new(None) };
    }

    fn secs(t: CMTime) -> Option<f64> {
        // SAFETY: CMTimeGetSeconds is a pure function on a value type.
        let s = unsafe { t.seconds() };
        (s.is_finite() && s >= 0.0).then_some(s)
    }

    fn time(s: f64) -> CMTime {
        // SAFETY: as above.
        unsafe { CMTime::with_seconds(s.max(0.0), 600) }
    }

    /// Put the AirPlay button above the webview. Called once, on the main
    /// thread, with the live WKWebView.
    pub fn install(webview: &NSView, mtm: MainThreadMarker) {
        let Some(parent) = (unsafe { webview.superview() }) else {
            tracing::warn!("webview has no superview; AirPlay unavailable");
            return;
        };
        // SAFETY: plain AVFoundation/AVKit calls on the main thread.
        unsafe {
            let player = AVPlayer::new(mtm);
            player.setAllowsExternalPlayback(true);
            player.setMuted(true);
            let picker = AVRoutePickerView::initWithFrame(
                AVRoutePickerView::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(36.0, 36.0)),
            );
            picker.setRoutePickerButtonBordered(false);
            picker.setPrioritizesVideoDevices(true);
            picker.setRoutePickerButtonColor_forState(
                Some(&NSColor::whiteColor()),
                AVRoutePickerViewButtonState::Normal,
            );
            picker.setActiveTintColor(Some(&NSColor::whiteColor()));
            picker.setPlayer(Some(&player));
            picker.setHidden(true);
            parent.addSubview_positioned_relativeTo(&picker, NSWindowOrderingMode::Above, Some(webview));
            BRIDGE.with(|b| {
                *b.borrow_mut() = Some(Bridge {
                    picker,
                    player,
                    parent,
                    active: false,
                    last_saved: Instant::now(),
                })
            });
        }
    }

    /// Load (or clear) the stream the TV would play. Nothing is fetched
    /// until AirPlay starts beyond the item's metadata.
    pub fn set_source(app: &AppHandle, url: Option<String>) {
        let _ = app.run_on_main_thread(move || {
            BRIDGE.with(|b| {
                let b = b.borrow();
                let Some(b) = b.as_ref() else { return };
                let Some(mtm) = MainThreadMarker::new() else {
                    return;
                };
                // SAFETY: main thread; objects owned by the bridge.
                unsafe {
                    let item = url
                        .as_deref()
                        .and_then(|u| NSURL::URLWithString(&NSString::from_str(u)))
                        .map(|u| AVPlayerItem::playerItemWithURL(&u, mtm));
                    b.player.pause();
                    b.player.replaceCurrentItemWithPlayerItem(item.as_deref());
                }
            })
        });
    }

    /// Show the button over the web slot, or hide it (`None`).
    pub fn place(app: &AppHandle, rect: Option<Rect>) {
        let _ = app.run_on_main_thread(move || {
            BRIDGE.with(|b| {
                let b = b.borrow();
                let Some(b) = b.as_ref() else { return };
                // SAFETY: main thread; AppKit geometry calls.
                unsafe {
                    match rect {
                        Some(r) if r.w > 0.0 && r.h > 0.0 => {
                            // Web coordinates start at the top; AppKit's at
                            // the bottom, unless the parent is flipped.
                            let height = b.parent.bounds().size.height;
                            let y = if b.parent.isFlipped() {
                                r.y
                            } else {
                                height - r.y - r.h
                            };
                            b.picker
                                .setFrame(NSRect::new(NSPoint::new(r.x, y), NSSize::new(r.w, r.h)));
                            b.picker.setHidden(false);
                        }
                        _ => b.picker.setHidden(true),
                    }
                }
            })
        });
    }

    pub enum Control {
        Play,
        Pause,
        Seek(f64),
        /// Bring playback back to the Mac.
        Stop,
    }

    pub fn control(app: &AppHandle, c: Control) {
        let _ = app.run_on_main_thread(move || {
            BRIDGE.with(|b| {
                let b = b.borrow();
                let Some(b) = b.as_ref() else { return };
                // SAFETY: main thread; objects owned by the bridge.
                unsafe {
                    match c {
                        Control::Play => b.player.play(),
                        Control::Pause => b.player.pause(),
                        Control::Seek(s) => b.player.seekToTime(time(s)),
                        Control::Stop => {
                            // Turning external playback off routes it back
                            // here; the poll sees that and hands over to mpv.
                            b.player.setAllowsExternalPlayback(false);
                            b.player.setAllowsExternalPlayback(true);
                        }
                    }
                }
            })
        });
    }

    /// Watch for AirPlay starting and stopping, twice a second.
    pub fn start_polling(app: AppHandle) {
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(500)).await;
                let handle = app.clone();
                let _ = app.run_on_main_thread(move || tick(&handle));
            }
        });
    }

    fn tick(app: &AppHandle) {
        let state = app.state::<AppState>();
        BRIDGE.with(|cell| {
            let mut guard = cell.borrow_mut();
            let Some(b) = guard.as_mut() else { return };
            // SAFETY: main thread; objects owned by the bridge.
            let (external, position, duration, rate) = unsafe {
                let item = b.player.currentItem();
                (
                    b.player.isExternalPlaybackActive() && item.is_some(),
                    secs(b.player.currentTime()),
                    item.and_then(|i| secs(i.duration())),
                    b.player.rate(),
                )
            };
            match (b.active, external) {
                (false, true) => {
                    // A TV was picked: continue there from mpv's position.
                    let from = state.player_position();
                    // SAFETY: main thread.
                    unsafe {
                        if let Some(p) = from {
                            b.player.seekToTime(time(p));
                        }
                        b.player.setMuted(false);
                        b.player.play();
                    }
                    state.pause_local(true);
                    b.active = true;
                    b.last_saved = Instant::now();
                    tracing::info!(from = ?from, "AirPlay started");
                }
                (true, false) => {
                    // Back to the Mac: mpv continues from where the TV was.
                    // SAFETY: main thread.
                    unsafe {
                        b.player.pause();
                        b.player.setMuted(true);
                    }
                    if let Some(p) = position {
                        state.seek_local(p);
                    }
                    state.pause_local(false);
                    b.active = false;
                    tracing::info!(at = ?position, "AirPlay stopped");
                    let _ = app.emit("airplay://state", AirplayState::default());
                    return;
                }
                _ => {}
            }
            if !b.active {
                return;
            }
            if let (Some(p), Some(d)) = (position, duration)
                && b.last_saved.elapsed() >= Duration::from_secs(10)
            {
                b.last_saved = Instant::now();
                if let Some(entry) = state.save_external_progress(p, d) {
                    let _ = app.emit("diary://logged", entry);
                }
            }
            let _ = app.emit(
                "airplay://state",
                AirplayState {
                    active: true,
                    position,
                    duration,
                    paused: rate == 0.0,
                },
            );
        });
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    use tauri::AppHandle;

    use super::Rect;

    pub enum Control {
        Play,
        Pause,
        Seek(f64),
        Stop,
    }

    pub fn set_source(_app: &AppHandle, _url: Option<String>) {}
    pub fn place(_app: &AppHandle, _rect: Option<Rect>) {}
    pub fn control(_app: &AppHandle, _c: Control) {}
    pub fn start_polling(_app: AppHandle) {}
}

#[cfg(target_os = "macos")]
pub use platform::install;
pub use platform::{Control, control, place, set_source, start_polling};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_network_links_are_shareable() {
        assert!(shareable("https://cdn.test/film.mp4", false));
        assert!(!shareable("https://cdn.test/film.mp4", true), "needs headers");
        assert!(!shareable("http://127.0.0.1:5000/s/tok/film.mp4", false));
        assert!(!shareable("http://localhost/x.mp4", false));
        assert!(!shareable("http://[::1]/x.mp4", false));
        assert!(!shareable("/Users/me/film.mp4", false));
    }
}
