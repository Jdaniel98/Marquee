use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use libmpv2::events::{Event, PropertyData};
use libmpv2::{Format, Mpv};
use serde::Serialize;

use crate::error::{Error, Result};
use crate::quality::{DropMonitor, Quality};
use crate::safety;
use crate::tracks::{self, SubtitleStyle, Track, TrackPrefs};

/// Where the picture goes. See the crate docs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderMode {
    /// libmpv render API; the host draws frames (macOS `VideoSurface`).
    Embedded,
    /// mpv draws into a native view it is given, as a raw pointer.
    Wid(i64),
    /// mpv opens its own window.
    Window,
    /// No video output.
    Headless,
}

#[derive(Debug, Clone)]
pub struct PlayerOptions {
    pub mode: RenderMode,
    /// `auto-safe` uses VideoToolbox on macOS and D3D11VA on Windows.
    pub hwdec: String,
    /// Seconds of video to keep buffered ahead.
    pub cache_secs: u32,
    /// Starting render quality.
    pub quality: Quality,
    /// Step down to [`Quality::Fast`] if frames keep dropping.
    pub adaptive: bool,
    /// Extra mpv options, applied before init. Not exposed to the UI.
    pub extra: Vec<(String, String)>,
}

impl Default for PlayerOptions {
    fn default() -> Self {
        Self {
            mode: RenderMode::Window,
            hwdec: "auto-safe".into(),
            cache_secs: 120,
            quality: Quality::Default,
            adaptive: true,
            extra: vec![],
        }
    }
}

/// Per-load settings from the host (never from the UI directly).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LoadOptions {
    /// Start here, in seconds, to resume.
    pub start: Option<f64>,
    /// HTTP headers an addon asks for, such as a User-Agent or Referer.
    /// Checked with [`safety::check_header`]; invalid ones are dropped.
    pub headers: Vec<(String, String)>,
}

/// A value for [`Player::set_property`].
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(untagged)]
pub enum PropValue {
    Flag(bool),
    Int(i64),
    Double(f64),
    Str(String),
}

/// Playback state sent to the UI. Times are in seconds.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerState {
    pub loaded: bool,
    pub paused: bool,
    pub buffering: bool,
    pub ended: bool,
    pub position: Option<f64>,
    pub duration: Option<f64>,
    /// Seconds buffered ahead of the playhead.
    pub cache_ahead: Option<f64>,
    /// How fast the stream is downloading, in bytes per second.
    pub net_speed: Option<i64>,
    /// The video's bitrate in bits per second, once mpv has measured it.
    pub video_bitrate: Option<f64>,
    pub volume: Option<f64>,
    pub muted: bool,
    pub speed: Option<f64>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    /// Video frame rate after filters, as mpv measures it.
    pub video_fps: Option<f64>,
    /// Frames the host actually drew in the last second (embedded mode).
    pub render_fps: Option<u32>,
    pub dropped_frames: Option<i64>,
    pub decoder_dropped_frames: Option<i64>,
    /// Render quality: `default`, `fast`, `high`, with ` (auto)` when the
    /// player stepped down by itself.
    pub quality: String,
    pub hwdec: Option<String>,
    pub video_codec: Option<String>,
    /// Short codec names and container, for deciding what can be AirPlayed:
    /// `h264`/`hevc`, `aac`/`eac3`, `mov,mp4,m4a,3gp,3g2,mj2`/`hls`/`matroska,webm`.
    pub video_format: Option<String>,
    pub audio_codec: Option<String>,
    pub file_format: Option<String>,
    /// Transfer function, such as `pq` (HDR10) or `hlg`. `None` or `bt.1886` is SDR.
    pub gamma: Option<String>,
    pub primaries: Option<String>,
    /// Audio and subtitle tracks of the current file.
    pub tracks: Vec<Track>,
    /// Subtitle delay in seconds; positive shows them later.
    pub sub_delay: Option<f64>,
    pub error: Option<String>,
}

impl PlayerState {
    pub fn is_hdr(&self) -> bool {
        matches!(self.gamma.as_deref(), Some("pq" | "hlg"))
    }
}

/// Properties observed on the event client, with the field they feed.
const OBSERVED: &[(&str, Format)] = &[
    ("time-pos", Format::Double),
    ("duration", Format::Double),
    ("pause", Format::Flag),
    ("paused-for-cache", Format::Flag),
    ("eof-reached", Format::Flag),
    ("demuxer-cache-duration", Format::Double),
    ("cache-speed", Format::Int64),
    ("video-bitrate", Format::Double),
    ("volume", Format::Double),
    ("mute", Format::Flag),
    ("speed", Format::Double),
    ("width", Format::Int64),
    ("height", Format::Int64),
    ("estimated-vf-fps", Format::Double),
    ("frame-drop-count", Format::Int64),
    ("decoder-frame-drop-count", Format::Int64),
    // These three only trigger a re-read of the track list.
    ("track-list/count", Format::Int64),
    ("sid", Format::String),
    ("aid", Format::String),
    ("sub-delay", Format::Double),
    ("hwdec-current", Format::String),
    ("video-codec", Format::String),
    ("video-format", Format::String),
    ("audio-codec-name", Format::String),
    ("file-format", Format::String),
    ("video-params/gamma", Format::String),
    ("video-params/primaries", Format::String),
];

type Listener = Box<dyn Fn(&PlayerState) + Send + 'static>;

const DEFAULT_UA: &str = concat!("Marquee/", env!("CARGO_PKG_VERSION"));

/// A libmpv instance. Cheap to share behind an `Arc`.
pub struct Player {
    mpv: &'static Mpv,
    state: Arc<Mutex<PlayerState>>,
    render_fps: Arc<AtomicU32>,
    mode: RenderMode,
}

impl Player {
    /// Create the player and start its event thread. `on_state` is called
    /// from that thread, at most about ten times a second while playing.
    pub fn new(opts: PlayerOptions, on_state: impl Fn(&PlayerState) + Send + 'static) -> Result<Self> {
        let mode = opts.mode;
        let mpv = Mpv::with_initializer(|init| {
            // Predictable behavior: no user config, scripts, key bindings or OSC.
            for (k, v) in [
                ("config", "no"),
                ("load-scripts", "no"),
                ("ytdl", "no"),
                ("osc", "no"),
                ("input-default-bindings", "no"),
                ("input-vo-keyboard", "no"),
                ("terminal", "no"),
                ("idle", "yes"),
                ("keep-open", "yes"),
                ("force-window", "no"),
                ("sub-auto", "fuzzy"),
                ("demuxer-max-bytes", "512MiB"),
                ("demuxer-max-back-bytes", "128MiB"),
                ("network-timeout", "20"),
                // Captions: larger and softer than mpv's defaults, closer
                // to what TV apps show. Styled (ASS) subtitles keep their look.
                (
                    "sub-font",
                    if cfg!(target_os = "macos") {
                        "Helvetica Neue"
                    } else {
                        "sans-serif"
                    },
                ),
                ("sub-font-size", "46"),
                ("sub-bold", "no"),
                ("sub-border-size", "2.2"),
                ("sub-shadow-offset", "1.4"),
                ("sub-shadow-color", "#99000000"),
                ("sub-blur", "0.2"),
                ("sub-margin-y", "44"),
                ("sub-spacing", "0.2"),
            ] {
                init.set_option(k, v)?;
            }
            init.set_option("hwdec", opts.hwdec.as_str())?;
            init.set_option("cache", "yes")?;
            init.set_option("cache-secs", opts.cache_secs as i64)?;
            if let Some(p) = opts.quality.profile() {
                init.set_option("profile", p)?;
            }
            match mode {
                RenderMode::Embedded => init.set_option("vo", "libmpv")?,
                // gpu-next needs Vulkan (MoltenVK) on macOS, which not every
                // mpv build has; fall back to the OpenGL renderer.
                RenderMode::Wid(wid) => {
                    init.set_option("vo", "gpu-next,gpu")?;
                    init.set_option("wid", wid)?;
                }
                RenderMode::Window => {
                    init.set_option("vo", "gpu-next,gpu")?;
                    init.set_option("force-window", "yes")?;
                }
                RenderMode::Headless => {
                    init.set_option("vo", "null")?;
                    init.set_option("ao", "null")?;
                }
            }
            for (k, v) in &opts.extra {
                init.set_option(k.as_str(), v.as_str())?;
            }
            Ok(())
        })?;
        // mpv lives for the rest of the process. Render contexts and the
        // event client borrow it, and leaking avoids a self-referential struct.
        let mpv: &'static Mpv = Box::leak(Box::new(mpv));

        let state = Arc::new(Mutex::new(PlayerState {
            quality: opts.quality.label().to_owned(),
            ..PlayerState::default()
        }));
        // Already at the cheapest level: nothing to step down to.
        let adaptive = opts.adaptive && opts.quality != Quality::Fast;
        let render_fps = Arc::new(AtomicU32::new(0));
        spawn_event_thread(
            mpv,
            state.clone(),
            render_fps.clone(),
            mode,
            adaptive,
            Box::new(on_state),
        )?;
        Ok(Self {
            mpv,
            state,
            render_fps,
            mode,
        })
    }

    pub fn mode(&self) -> RenderMode {
        self.mode
    }

    /// The raw handle, for the render surface. Not for UI input.
    pub fn mpv(&self) -> &'static Mpv {
        self.mpv
    }

    /// Counter the render surface bumps; reported as `render_fps`.
    pub fn render_fps_counter(&self) -> Arc<AtomicU32> {
        self.render_fps.clone()
    }

    pub fn state(&self) -> PlayerState {
        self.state.lock().unwrap().clone()
    }

    /// Open a source after checking it with [`safety::check_source`].
    pub fn load(&self, source: &str) -> Result<()> {
        self.load_with(source, &LoadOptions::default())
    }

    /// Open a source with a start position and request headers.
    pub fn load_with(&self, source: &str, opts: &LoadOptions) -> Result<()> {
        let source = safety::check_source(source)?;
        // `start` and the header options apply to the next file, so set
        // them every time to clear the previous file's values.
        match opts.start {
            Some(t) if t.is_finite() && t > 0.0 => {
                self.mpv.set_property("start", format!("{t:.3}").as_str())?
            }
            _ => self.mpv.set_property("start", "none")?,
        }
        let mut user_agent = String::new();
        let mut fields = vec![];
        for (k, v) in &opts.headers {
            if safety::check_header(k, v).is_err() {
                tracing::warn!(header = %k, "dropping invalid stream header");
                continue;
            }
            if k.eq_ignore_ascii_case("user-agent") {
                user_agent = v.clone();
            } else {
                fields.push(format!("{k}: {v}"));
            }
        }
        self.mpv
            .set_property("http-header-fields", fields.join(",").as_str())?;
        self.mpv.set_property(
            "user-agent",
            if user_agent.is_empty() {
                DEFAULT_UA
            } else {
                &user_agent
            },
        )?;
        {
            let mut s = self.state.lock().unwrap();
            *s = PlayerState {
                volume: s.volume,
                muted: s.muted,
                quality: std::mem::take(&mut s.quality),
                ..PlayerState::default()
            };
        }
        // Arguments go to mpv_command as an argv array, so no quoting or
        // command injection through the path is possible.
        self.mpv.command("loadfile", &[&source, "replace"])?;
        self.mpv.set_property("pause", false)?;
        Ok(())
    }

    /// Run a command from the UI after checking it against the allowlist.
    pub fn command(&self, name: &str, args: &[String]) -> Result<()> {
        safety::check_command(name, args)?;
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        self.mpv.command(name, &args)?;
        Ok(())
    }

    /// Set a property from the UI after checking it against the allowlist.
    pub fn set_property(&self, name: &str, value: PropValue) -> Result<()> {
        safety::check_property(name)?;
        match value {
            PropValue::Flag(v) => self.mpv.set_property(name, v)?,
            PropValue::Int(v) => self.mpv.set_property(name, v)?,
            PropValue::Double(v) => self.mpv.set_property(name, v)?,
            PropValue::Str(v) => self.mpv.set_property(name, v.as_str())?,
        }
        Ok(())
    }

    /// Read any property. For the host only.
    pub fn get_string(&self, name: &str) -> Option<String> {
        self.mpv.get_property::<String>(name).ok()
    }

    /// The current file's chapters as (title, start in seconds), for the
    /// Skip Engine. Capped at 200 so a malformed file can't stall this.
    pub fn chapters(&self) -> Vec<(String, f64)> {
        let count = self
            .mpv
            .get_property::<i64>("chapters")
            .unwrap_or(0)
            .clamp(0, 200);
        (0..count)
            .filter_map(|i| {
                let time = self
                    .mpv
                    .get_property::<f64>(&format!("chapter-list/{i}/time"))
                    .ok()?;
                let title = self
                    .mpv
                    .get_property::<String>(&format!("chapter-list/{i}/title"))
                    .unwrap_or_default();
                Some((title, time))
            })
            .collect()
    }

    /// Add a subtitle file from an addon. It shows in the track list, and
    /// is selected straight away when `select` is set. mpv downloads it,
    /// so the URL goes through [`safety::check_source`] like a video does.
    pub fn add_subtitle(&self, url: &str, label: &str, lang: &str, select: bool) -> Result<()> {
        let url = safety::check_source(url)?;
        let label = tracks::clean_label(label);
        let lang = tracks::clean_label(lang);
        let flag = if select { "select" } else { "auto" };
        self.mpv.command("sub-add", &[&url, flag, &label, &lang])?;
        Ok(())
    }

    /// Change how captions look. Applies to the current file and later ones.
    pub fn set_subtitle_style(&self, style: &SubtitleStyle) {
        for (k, v) in style.options() {
            if let Err(e) = self.mpv.set_property(k, v.as_str()) {
                // Older mpv lacks `background-box`; the per-line box is close.
                if k == "sub-border-style" && v == "background-box" {
                    let _ = self.mpv.set_property(k, "opaque-box");
                } else {
                    tracing::warn!(option = k, error = %e, "couldn't apply subtitle style");
                }
            }
        }
    }

    /// Which audio and subtitle tracks start selected in later files.
    pub fn set_track_prefs(&self, prefs: &TrackPrefs) {
        for (k, v) in prefs.options() {
            if let Err(e) = self.mpv.set_property(k, v.as_str()) {
                tracing::warn!(option = k, error = %e, "couldn't apply track preference");
            }
        }
    }
}

fn spawn_event_thread(
    mpv: &'static Mpv,
    state: Arc<Mutex<PlayerState>>,
    render_fps: Arc<AtomicU32>,
    mode: RenderMode,
    adaptive: bool,
    on_state: Listener,
) -> Result<()> {
    let client = mpv.create_client(Some("marquee-events"))?;
    client.disable_deprecated_events()?;
    for (id, (name, format)) in OBSERVED.iter().enumerate() {
        client.observe_property(name, *format, id as u64)?;
    }
    thread::Builder::new()
        .name("mpv-events".into())
        .spawn(move || {
            let mut last_emit = Instant::now() - Duration::from_secs(1);
            let mut last_sent = PlayerState::default();
            let mut monitor = adaptive.then(DropMonitor::new);
            loop {
                // Wake at least every 250 ms so render_fps stays current.
                let event = client.wait_event(0.25);
                let mut changed_discrete = false;
                let mut refresh_tracks = false;
                {
                    let mut s = state.lock().unwrap();
                    match event {
                        Some(Ok(Event::Shutdown)) => break,
                        Some(Ok(Event::StartFile)) => {
                            s.error = None;
                            s.ended = false;
                        }
                        Some(Ok(Event::FileLoaded)) => s.loaded = true,
                        Some(Ok(Event::EndFile(reason))) => {
                            // MPV_END_FILE_REASON_ERROR
                            if reason == 4 {
                                s.error =
                                    Some("Playback failed. The source may be offline or unsupported.".into());
                            }
                            s.loaded = false;
                        }
                        Some(Ok(Event::PropertyChange { name, change, .. })) => {
                            if matches!(name, "track-list/count" | "sid" | "aid") {
                                refresh_tracks = true;
                            }
                            apply(&mut s, name, change);
                        }
                        Some(Ok(_)) | None => {}
                        Some(Err(e)) => tracing::warn!(error = %e, "mpv event error"),
                    }
                    if mode == RenderMode::Embedded {
                        s.render_fps = Some(render_fps.load(Ordering::Relaxed));
                    }
                    if let Some(m) = monitor.as_mut() {
                        let playing = s.loaded && !s.paused && !s.buffering && !s.ended;
                        if m.observe(Instant::now(), playing, s.dropped_frames) {
                            match client.command("apply-profile", &["fast"]) {
                                Ok(()) => {
                                    tracing::info!(drops = ?s.dropped_frames, "frames dropping; switched to fast rendering");
                                    s.quality = "fast (auto)".into();
                                }
                                Err(e) => tracing::warn!(error = %e, "couldn't switch to fast rendering"),
                            }
                            // Step down once; the setting holds for later files.
                            monitor = None;
                        }
                    }
                    let mut a = s.clone();
                    let mut b = last_sent.clone();
                    // Continuous values alone don't justify an immediate emit.
                    for st in [&mut a, &mut b] {
                        st.position = None;
                        st.cache_ahead = None;
                        st.net_speed = None;
                        st.video_bitrate = None;
                        st.render_fps = None;
                        st.video_fps = None;
                        st.dropped_frames = None;
                        st.decoder_dropped_frames = None;
                    }
                    if a != b {
                        changed_discrete = true;
                    }
                }
                if refresh_tracks {
                    // Read outside the state lock: it's a few dozen property reads.
                    let list = tracks::read(&client);
                    let mut s = state.lock().unwrap();
                    if s.tracks != list {
                        s.tracks = list;
                        changed_discrete = true;
                    }
                }
                let due = last_emit.elapsed() >= Duration::from_millis(100);
                let snapshot = state.lock().unwrap().clone();
                if (changed_discrete || due) && snapshot != last_sent {
                    on_state(&snapshot);
                    last_sent = snapshot;
                    last_emit = Instant::now();
                }
            }
        })
        .map_err(|e| Error::Mpv(e.to_string()))?;
    Ok(())
}

fn apply(s: &mut PlayerState, name: &str, change: PropertyData<'_>) {
    let f = |c: &PropertyData<'_>| match c {
        PropertyData::Double(v) => Some(*v),
        _ => None,
    };
    let i = |c: &PropertyData<'_>| match c {
        PropertyData::Int64(v) => Some(*v),
        _ => None,
    };
    let b = |c: &PropertyData<'_>| matches!(c, PropertyData::Flag(true));
    let st = |c: &PropertyData<'_>| match c {
        PropertyData::Str(v) if !v.is_empty() && *v != "no" => Some((*v).to_owned()),
        _ => None,
    };
    match name {
        "time-pos" => s.position = f(&change),
        "duration" => s.duration = f(&change),
        "pause" => s.paused = b(&change),
        "paused-for-cache" => s.buffering = b(&change),
        "eof-reached" => s.ended = b(&change),
        "demuxer-cache-duration" => s.cache_ahead = f(&change),
        "cache-speed" => s.net_speed = i(&change),
        "video-bitrate" => s.video_bitrate = f(&change),
        "volume" => s.volume = f(&change),
        "mute" => s.muted = b(&change),
        "speed" => s.speed = f(&change),
        "width" => s.width = i(&change),
        "height" => s.height = i(&change),
        "estimated-vf-fps" => s.video_fps = f(&change),
        "frame-drop-count" => s.dropped_frames = i(&change),
        "decoder-frame-drop-count" => s.decoder_dropped_frames = i(&change),
        "sub-delay" => s.sub_delay = f(&change),
        "hwdec-current" => s.hwdec = st(&change),
        "video-codec" => s.video_codec = st(&change),
        "video-format" => s.video_format = st(&change),
        "audio-codec-name" => s.audio_codec = st(&change),
        "file-format" => s.file_format = st(&change),
        "video-params/gamma" => s.gamma = st(&change),
        "video-params/primaries" => s.primaries = st(&change),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hdr_detection() {
        let mut s = PlayerState {
            gamma: Some("pq".into()),
            ..Default::default()
        };
        assert!(s.is_hdr());
        s.gamma = Some("bt.1886".into());
        assert!(!s.is_hdr());
    }

    #[test]
    fn prop_values_deserialize_from_ui_json() {
        let v: Vec<PropValue> = serde_json::from_str(r#"[true, 3, 0.5, "auto"]"#).unwrap();
        assert_eq!(
            v,
            vec![
                PropValue::Flag(true),
                PropValue::Int(3),
                PropValue::Double(0.5),
                PropValue::Str("auto".into())
            ]
        );
    }
}
