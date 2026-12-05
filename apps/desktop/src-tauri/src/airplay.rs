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

/// What to load for the TV.
#[derive(Debug, Clone)]
pub struct Item {
    pub url: String,
    /// Where the item starts in the video: 0 for a direct link, the
    /// session's start for a repackaged one.
    pub offset: f64,
    /// The whole video's length, when the item's own is unknown (a
    /// repackaged playlist grows while it's made).
    pub full_duration: Option<f64>,
    /// Repackaged on request: dropped if no TV is picked soon.
    pub prepared: bool,
    /// Carries subtitles to turn on (Apple's player leaves them off).
    pub subtitles: bool,
}

impl Item {
    pub fn direct(url: String) -> Self {
        Self {
            url,
            offset: 0.0,
            full_duration: None,
            prepared: false,
            subtitles: false,
        }
    }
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
    use objc2_av_foundation::{AVMediaCharacteristicLegible, AVPlayer, AVPlayerItem, AVPlayerItemStatus};
    use objc2_av_kit::{AVRoutePickerView, AVRoutePickerViewButtonState};
    use objc2_core_media::CMTime;
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, NSURL};
    use tauri::{AppHandle, Emitter, Manager};

    use super::{AirplayState, Item, Rect};
    use crate::AppState;

    struct Bridge {
        picker: Retained<AVRoutePickerView>,
        player: Retained<AVPlayer>,
        /// The webview's superview, for converting coordinates.
        parent: Retained<NSView>,
        active: bool,
        last_saved: Instant,
        offset: f64,
        full_duration: Option<f64>,
        /// The loaded item is a repackaging session, not the source itself.
        repackaged: bool,
        /// Turn on the item's subtitles once it has loaded.
        select_subs: bool,
        /// Replacing the item mid-AirPlay (a seek past what's been made)
        /// briefly reads as AirPlay ending; ignore that until then.
        switching_until: Option<Instant>,
        /// When a repackaged item was loaded, while no TV is picked.
        prepared_at: Option<Instant>,
    }

    impl Bridge {
        /// Drop the loaded item.
        fn clear(&mut self) {
            // SAFETY: main thread (the bridge only lives there).
            unsafe { self.player.replaceCurrentItemWithPlayerItem(None) };
            self.offset = 0.0;
            self.full_duration = None;
            self.repackaged = false;
            self.select_subs = false;
            self.prepared_at = None;
        }

        /// Turn on the subtitle rendition once the item knows it has one.
        /// The choice goes to the TV with the rest of the playback state.
        fn select_subtitles(&mut self) {
            if !self.select_subs {
                return;
            }
            // SAFETY: main thread; objects owned by the bridge.
            unsafe {
                let Some(item) = self.player.currentItem() else {
                    return;
                };
                if item.status() != AVPlayerItemStatus::ReadyToPlay {
                    return;
                }
                self.select_subs = false;
                // Ready items have their media selection loaded, so the
                // synchronous lookup doesn't block.
                #[allow(deprecated)]
                let group = AVMediaCharacteristicLegible
                    .and_then(|c| item.asset().mediaSelectionGroupForMediaCharacteristic(c));
                match group {
                    Some(g) => match g.options().firstObject() {
                        Some(o) => item.selectMediaOption_inMediaSelectionGroup(Some(&*o), &g),
                        None => tracing::warn!("AirPlay stream has no subtitle option"),
                    },
                    None => tracing::warn!("AirPlay stream has no subtitle group"),
                }
            }
        }
    }

    /// A prepared item nobody AirPlays is dropped after this, stopping ffmpeg.
    const PREPARED_FOR: Duration = Duration::from_secs(120);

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
                    offset: 0.0,
                    full_duration: None,
                    repackaged: false,
                    select_subs: false,
                    switching_until: None,
                    prepared_at: None,
                })
            });
        }
    }

    /// Load (or clear) the stream the TV would play. Nothing is fetched
    /// until AirPlay starts beyond the item's metadata. While AirPlaying,
    /// a new item keeps playing on the TV (a seek that needed a new
    /// repackaging session).
    pub fn set_source(app: &AppHandle, item: Option<Item>) {
        let _ = app.run_on_main_thread(move || {
            BRIDGE.with(|cell| {
                let mut guard = cell.borrow_mut();
                let Some(b) = guard.as_mut() else { return };
                let Some(mtm) = MainThreadMarker::new() else {
                    return;
                };
                b.offset = item.as_ref().map_or(0.0, |i| i.offset);
                b.full_duration = item.as_ref().and_then(|i| i.full_duration);
                b.repackaged = item.as_ref().is_some_and(|i| i.prepared);
                b.select_subs = item.as_ref().is_some_and(|i| i.subtitles);
                b.prepared_at = item
                    .as_ref()
                    .filter(|i| i.prepared && !b.active)
                    .map(|_| Instant::now());
                // SAFETY: main thread; objects owned by the bridge.
                unsafe {
                    let av = item
                        .as_ref()
                        .and_then(|i| NSURL::URLWithString(&NSString::from_str(&i.url)))
                        .map(|u| AVPlayerItem::playerItemWithURL(&u, mtm));
                    if b.active && av.is_some() {
                        b.switching_until = Some(Instant::now() + Duration::from_secs(10));
                        b.player.replaceCurrentItemWithPlayerItem(av.as_deref());
                        b.player.play();
                    } else {
                        b.player.pause();
                        b.player.replaceCurrentItemWithPlayerItem(av.as_deref());
                    }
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
                        Control::Seek(s) => b.player.seekToTime(time(s - b.offset)),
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
            b.select_subtitles();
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
            let switching = b.switching_until.is_some_and(|t| Instant::now() < t);
            if external {
                b.switching_until = None;
            }
            // Positions in the whole video, not the item.
            let position = position.map(|p| p + b.offset);
            let duration = b.full_duration.or(duration.map(|d| d + b.offset));
            match (b.active, external || (b.active && switching)) {
                (false, true) => {
                    // A TV was picked: continue there from mpv's position.
                    let from = state.player_position();
                    // SAFETY: main thread.
                    unsafe {
                        if let Some(p) = from {
                            b.player.seekToTime(time(p - b.offset));
                        }
                        b.player.setMuted(false);
                        b.player.play();
                    }
                    state.pause_local(true);
                    b.active = true;
                    b.prepared_at = None;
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
                    // A repackaged item isn't reused: the next AirPlay makes
                    // a fresh one from wherever the person is then.
                    if b.repackaged {
                        b.clear();
                        state.stop_cast();
                        let _ = app.emit("airplay://unprepared", ());
                    }
                    tracing::info!(at = ?position, "AirPlay stopped");
                    let _ = app.emit("airplay://state", AirplayState::default());
                    return;
                }
                _ => {}
            }
            if !b.active {
                if b.prepared_at.is_some_and(|t| t.elapsed() > PREPARED_FOR) {
                    // Nobody picked a TV: stop ffmpeg.
                    b.clear();
                    state.stop_cast();
                    let _ = app.emit("airplay://unprepared", ());
                }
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

    use super::{Item, Rect};

    pub enum Control {
        Play,
        Pause,
        Seek(f64),
        Stop,
    }

    pub fn set_source(_app: &AppHandle, _item: Option<Item>) {}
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
