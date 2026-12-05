//! Repackaging for AirPlay.
//!
//! An AirPlay TV fetches the video itself and only takes formats Apple's
//! player knows: MP4/MOV or HLS, with H.264 or HEVC, and AAC or Dolby audio.
//! Most addon sources are MKV, often with TrueHD or DTS audio. [`Caster`]
//! runs ffmpeg on this machine to turn such a source into HLS while it
//! plays: the video is copied as is (HDR included), and the audio is copied
//! when the TV can play it and converted to E-AC-3 or AAC when it can't.
//! The result is served on the home network to the TV, one session at a
//! time, behind a random token.
//!
//! A session starts at a given position, so the TV picks up where the Mac
//! was. Seeking past what's been made so far starts a new session there.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Body;
use axum::extract::{Path as UrlPath, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use tokio::io::AsyncReadExt;
use tokio::process::{Child, Command};

/// HLS segment length. Short enough to start fast, long enough that the
/// playlist stays small.
const SEGMENT_SECS: u32 = 6;
/// Segments to have before handing the playlist to the TV.
const READY_SEGMENTS: usize = 2;
/// How long ffmpeg may take to produce them (slow sources, cold torrents).
const START_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("ffmpeg isn't installed, so this video can't be prepared for AirPlay")]
    NoFfmpeg,
    #[error("this video's codec ({0}) can't be played over AirPlay")]
    Codec(String),
    #[error("no home network address to share on")]
    NoNetwork,
    #[error("couldn't prepare the video for AirPlay: {0}")]
    Ffmpeg(String),
    #[error("preparing the video for AirPlay took too long")]
    Timeout,
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

/// The audio track to send, as mpv describes it.
#[derive(Debug, Clone, Default)]
pub struct Audio {
    /// ffmpeg's stream index (mpv's `ff-index`). `None` picks the first.
    pub index: Option<usize>,
    /// Short codec name, such as `aac`, `eac3`, `truehd`, `dts`.
    pub codec: Option<String>,
    pub channels: Option<u32>,
}

/// What to repackage, and from where.
#[derive(Debug, Clone, Default)]
pub struct Plan {
    /// The source: an http(s) URL or a local path.
    pub input: String,
    /// Request headers the source needs (ffmpeg sends them; the TV can't).
    pub headers: Vec<(String, String)>,
    /// Start here, in seconds.
    pub start: f64,
    /// Short video codec name: `h264` or `hevc`.
    pub video_codec: String,
    pub audio: Audio,
}

/// A running session, ready for the TV.
#[derive(Debug, Clone)]
pub struct Session {
    /// The playlist on the home network.
    pub url: String,
    pub token: String,
    /// Where in the video the session starts; the playlist's 0 is here.
    pub offset: f64,
}

/// ffmpeg arguments for `plan`, writing the playlist into `dir`.
pub fn ffmpeg_args(plan: &Plan, dir: &Path) -> Result<Vec<String>> {
    let tag = match plan.video_codec.as_str() {
        "h264" => None,
        // Apple's player wants HEVC tagged hvc1, not hev1.
        "hevc" => Some("hvc1"),
        other => return Err(Error::Codec(other.to_uppercase())),
    };
    let mut a: Vec<String> = ["-hide_banner", "-nostdin", "-loglevel", "error"]
        .map(String::from)
        .into();
    let remote = plan.input.starts_with("http://") || plan.input.starts_with("https://");
    if remote {
        let headers: String = plan
            .headers
            .iter()
            .filter(|(k, v)| !k.contains(['\r', '\n', ':']) && !v.contains(['\r', '\n']))
            .map(|(k, v)| format!("{k}: {v}\r\n"))
            .collect();
        if !headers.is_empty() {
            a.extend(["-headers".into(), headers]);
        }
        a.extend(
            [
                "-reconnect",
                "1",
                "-reconnect_streamed",
                "1",
                "-reconnect_delay_max",
                "5",
            ]
            .map(String::from),
        );
    }
    if plan.start > 0.5 {
        a.extend(["-ss".into(), format!("{:.3}", plan.start)]);
    }
    a.extend(["-i".into(), plan.input.clone()]);
    a.extend(["-map".into(), "0:v:0".into()]);
    a.extend([
        "-map".into(),
        plan.audio.index.map_or("0:a:0?".to_owned(), |i| format!("0:{i}")),
    ]);
    a.extend(["-c:v".into(), "copy".into()]);
    if let Some(t) = tag {
        a.extend(["-tag:v".into(), t.into()]);
    }
    let codec = plan.audio.codec.as_deref().unwrap_or("");
    if matches!(codec, "aac" | "ac3" | "eac3") {
        a.extend(["-c:a".into(), "copy".into()]);
    } else if plan.audio.channels.unwrap_or(2) > 2 {
        // Keeps surround: TrueHD/DTS 5.1 or 7.1 becomes E-AC-3 5.1.
        a.extend(["-c:a", "eac3", "-b:a", "640k", "-ac", "6"].map(String::from));
    } else {
        a.extend(["-c:a", "aac", "-b:a", "192k", "-ac", "2"].map(String::from));
    }
    a.extend(["-sn".into(), "-dn".into()]);
    a.extend(
        [
            "-f",
            "hls",
            "-hls_time",
            &SEGMENT_SECS.to_string(),
            "-hls_list_size",
            "0",
            "-hls_playlist_type",
            "event",
            "-hls_segment_type",
            "fmp4",
            "-hls_fmp4_init_filename",
            "init.mp4",
            "-hls_flags",
            "independent_segments+temp_file",
            "-hls_segment_filename",
        ]
        .map(String::from),
    );
    a.push(dir.join("seg%05d.m4s").to_string_lossy().into_owned());
    a.push(dir.join("index.m3u8").to_string_lossy().into_owned());
    Ok(a)
}

/// Seconds of media listed in a playlist so far, and how many segments.
pub fn playlist_duration(text: &str) -> (f64, usize) {
    text.lines()
        .filter_map(|l| l.strip_prefix("#EXTINF:"))
        .filter_map(|v| v.split(',').next()?.trim().parse::<f64>().ok())
        .fold((0.0, 0), |(d, n), s| (d + s, n + 1))
}

/// ffmpeg: `MARQUEE_FFMPEG`, next to the app's executable (bundled), or the
/// usual Homebrew/MacPorts/system places, then `PATH`.
pub fn find_ffmpeg() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = vec![];
    if let Some(p) = std::env::var_os("MARQUEE_FFMPEG") {
        candidates.push(p.into());
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("ffmpeg"));
        candidates.push(dir.join("../Resources/ffmpeg"));
    }
    for d in [
        "/opt/homebrew/bin",
        "/opt/local/bin",
        "/usr/local/bin",
        "/usr/bin",
    ] {
        candidates.push(Path::new(d).join("ffmpeg"));
    }
    if let Some(path) = std::env::var_os("PATH") {
        candidates.extend(std::env::split_paths(&path).map(|d| d.join("ffmpeg")));
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// This machine's address on the home network (the default route's
/// interface). Connecting a UDP socket sends nothing.
fn lan_ip() -> Option<IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

struct Running {
    dir: PathBuf,
    child: Child,
}

type Sessions = Arc<Mutex<HashMap<String, PathBuf>>>;

pub struct Caster {
    ffmpeg: PathBuf,
    root: PathBuf,
    addr: SocketAddr,
    sessions: Sessions,
    running: tokio::sync::Mutex<HashMap<String, Running>>,
}

impl Caster {
    /// Start the home-network server. `root` holds the sessions' files and
    /// is emptied first. `ip` overrides the detected network address.
    pub async fn start(root: PathBuf, ip: Option<IpAddr>) -> Result<Self> {
        let ffmpeg = find_ffmpeg().ok_or(Error::NoFfmpeg)?;
        let ip = ip.or_else(lan_ip).ok_or(Error::NoNetwork)?;
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root)?;
        let sessions: Sessions = Arc::default();
        let listener = tokio::net::TcpListener::bind((ip, 0)).await?;
        let addr = listener.local_addr()?;
        let app = Router::new()
            .route("/h/{token}/{file}", get(serve))
            .with_state(Served {
                sessions: sessions.clone(),
                host: addr.to_string(),
            });
        tokio::spawn(async move {
            if let Err(e) = axum::serve(listener, app).await {
                tracing::error!(error = %e, "AirPlay server stopped");
            }
        });
        tracing::info!(%addr, ffmpeg = %ffmpeg.display(), "AirPlay remuxer ready");
        Ok(Self {
            ffmpeg,
            root,
            addr,
            sessions,
            running: tokio::sync::Mutex::default(),
        })
    }

    /// Start ffmpeg for `plan` and wait until the TV can begin playing.
    pub async fn start_session(&self, plan: &Plan) -> Result<Session> {
        let token = uuid::Uuid::new_v4().simple().to_string();
        let dir = self.root.join(&token);
        std::fs::create_dir_all(&dir)?;
        let args = ffmpeg_args(plan, &dir)?;
        let mut child = Command::new(&self.ffmpeg)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let playlist = dir.join("index.m3u8");
        let started = Instant::now();
        loop {
            if let Ok(text) = std::fs::read_to_string(&playlist)
                && playlist_duration(&text).1 >= READY_SEGMENTS
            {
                break;
            }
            if let Some(status) = child.try_wait()? {
                // Finished already: fine if it made a (short) playlist.
                if status.success() && playlist.exists() {
                    break;
                }
                let mut err = String::new();
                if let Some(mut e) = child.stderr.take() {
                    let _ = e.read_to_string(&mut err).await;
                }
                let _ = std::fs::remove_dir_all(&dir);
                let last = err
                    .lines()
                    .rev()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("ffmpeg stopped");
                return Err(Error::Ffmpeg(last.chars().take(300).collect()));
            }
            if started.elapsed() > START_TIMEOUT {
                let _ = child.kill().await;
                let _ = std::fs::remove_dir_all(&dir);
                return Err(Error::Timeout);
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(token.clone(), dir.clone());
        self.running
            .lock()
            .await
            .insert(token.clone(), Running { dir, child });
        Ok(Session {
            url: format!("http://{}/h/{token}/index.m3u8", self.addr),
            token,
            offset: plan.start.max(0.0),
        })
    }

    /// Seconds made so far in a session.
    pub fn produced(&self, token: &str) -> f64 {
        let dir = self
            .sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(token)
            .cloned();
        dir.and_then(|d| std::fs::read_to_string(d.join("index.m3u8")).ok())
            .map_or(0.0, |t| playlist_duration(&t).0)
    }

    /// Stop ffmpeg and delete the session's files.
    pub async fn stop(&self, token: &str) {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(token);
        if let Some(mut r) = self.running.lock().await.remove(token) {
            let _ = r.child.kill().await;
            let _ = std::fs::remove_dir_all(&r.dir);
        }
    }

    pub async fn stop_all(&self) {
        let tokens: Vec<String> = self.running.lock().await.keys().cloned().collect();
        for t in tokens {
            self.stop(&t).await;
        }
    }
}

/// A playlist without an end tag reads as live, and players start near its
/// end. The session starts where the person was, so begin at the start.
fn from_the_start(text: &str) -> String {
    if text.contains("#EXT-X-START") {
        return text.to_owned();
    }
    match text.split_once('\n') {
        Some((first, rest)) => format!("{first}\n#EXT-X-START:TIME-OFFSET=0,PRECISE=YES\n{rest}"),
        None => text.to_owned(),
    }
}

#[derive(Clone)]
struct Served {
    sessions: Sessions,
    host: String,
}

fn content_type(file: &str) -> &'static str {
    if file.ends_with(".m3u8") {
        "application/vnd.apple.mpegurl"
    } else if file.ends_with(".m4s") {
        "video/iso.segment"
    } else {
        "video/mp4"
    }
}

async fn serve(
    State(s): State<Served>,
    UrlPath((token, file)): UrlPath<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let host_ok = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|h| h == s.host);
    // Only the files ffmpeg writes: no paths, nothing else in the folder.
    let name_ok =
        (file == "index.m3u8" || file == "init.mp4" || (file.starts_with("seg") && file.ends_with(".m4s")))
            && file.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.');
    if !host_ok || !name_ok {
        return StatusCode::FORBIDDEN.into_response();
    }
    let dir = s
        .sessions
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&token)
        .cloned();
    let Some(dir) = dir else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match tokio::fs::read(dir.join(&file)).await {
        Ok(mut bytes) => {
            if file.ends_with(".m3u8") {
                bytes = from_the_start(&String::from_utf8_lossy(&bytes)).into_bytes();
            }
            let mut h = HeaderMap::new();
            h.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static(content_type(&file)),
            );
            // The playlist grows while ffmpeg works; segments never change.
            let cache = if file.ends_with(".m3u8") {
                "no-cache"
            } else {
                "max-age=3600"
            };
            h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
            (StatusCode::OK, h, Body::from(bytes)).into_response()
        }
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(video: &str, audio: &str, channels: u32) -> Plan {
        Plan {
            input: "https://cdn.test/film.mkv".into(),
            headers: vec![
                ("Referer".into(), "https://a.test/".into()),
                ("Bad\r\nX".into(), "y".into()),
            ],
            start: 1265.4,
            video_codec: video.into(),
            audio: Audio {
                index: Some(2),
                codec: Some(audio.into()),
                channels: Some(channels),
            },
        }
    }

    fn joined(p: &Plan) -> String {
        ffmpeg_args(p, Path::new("/tmp/s")).unwrap().join(" ")
    }

    #[test]
    fn video_is_copied_and_audio_converted_only_when_needed() {
        let a = joined(&plan("hevc", "truehd", 8));
        assert!(a.contains("-c:v copy -tag:v hvc1"));
        assert!(a.contains("-c:a eac3 -b:a 640k -ac 6"), "surround kept as E-AC-3");
        assert!(a.contains("-ss 1265.400 -i https://cdn.test/film.mkv"));
        assert!(a.contains("-map 0:2"));
        assert!(a.contains("-headers Referer: https://a.test/\r\n"));
        assert!(!a.contains("Bad"), "headers with line breaks are dropped");
        assert!(a.contains("-hls_segment_type fmp4"));

        assert!(joined(&plan("h264", "eac3", 6)).contains("-c:a copy"));
        assert!(joined(&plan("h264", "dts", 2)).contains("-c:a aac -b:a 192k -ac 2"));
        assert!(!joined(&plan("h264", "aac", 2)).contains("-tag:v"));
        assert!(matches!(
            ffmpeg_args(&plan("av1", "aac", 2), Path::new("/x")),
            Err(Error::Codec(_))
        ));
    }

    #[test]
    fn playlist_durations() {
        let text =
            "#EXTM3U\n#EXT-X-PLAYLIST-TYPE:EVENT\n#EXTINF:6.006,\nseg00000.m4s\n#EXTINF:5.5,\nseg00001.m4s\n";
        assert_eq!(playlist_duration(text), (11.506, 2));
        assert_eq!(playlist_duration("#EXTM3U\n"), (0.0, 0));
    }

    #[test]
    fn playlists_start_at_the_beginning() {
        let p = from_the_start("#EXTM3U\n#EXT-X-VERSION:7\n");
        assert!(p.starts_with("#EXTM3U\n#EXT-X-START:TIME-OFFSET=0"));
        assert_eq!(from_the_start(&p), p, "added once");
    }
}
