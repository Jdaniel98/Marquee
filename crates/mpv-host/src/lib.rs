//! Video playback for Marquee.
//!
//! [`Player`] wraps libmpv: it loads media, runs commands, and reports
//! playback state through a callback. Where the picture goes is decided by
//! [`RenderMode`]:
//!
//! - [`RenderMode::Embedded`] (macOS): libmpv's render API draws with OpenGL
//!   into an `NSView` placed beneath a transparent `WKWebView`, so the React
//!   UI sits on top of the video. Set up with [`macos::VideoSurface`].
//! - [`RenderMode::Wid`] (macOS, experiment): mpv draws into that `NSView`
//!   itself with `vo=gpu-next`. This is the path that may keep true HDR.
//! - [`RenderMode::Window`]: mpv opens its own window. The fallback, and
//!   the way to try the player on Linux.
//! - [`RenderMode::Headless`]: no video output. Used by tests.

mod error;
mod player;
mod quality;
pub mod safety;
mod tracks;

#[cfg(target_os = "macos")]
pub mod macos;

pub use error::{Error, Result};
pub use player::{LoadOptions, Player, PlayerOptions, PlayerState, PropValue, RenderMode};
pub use quality::{DropMonitor, Quality};
pub use tracks::{SubtitleStyle, Track, TrackKind, TrackPrefs};
