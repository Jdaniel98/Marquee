//! End to end with real ffmpeg: an MKV with HEVC video and 5.1 FLAC audio
//! (audio a TV can't take over AirPlay) becomes HLS with the video copied
//! and E-AC-3 audio, served over HTTP from a chosen start point.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use marquee_cast::{Audio, Caster, Plan, find_ffmpeg};

fn has_encoder(ffmpeg: &Path, name: &str) -> bool {
    Command::new(ffmpeg)
        .args(["-hide_banner", "-encoders"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains(name))
        .unwrap_or(false)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mkv_becomes_airplay_hls() {
    let Some(ffmpeg) = find_ffmpeg() else {
        assert!(
            std::env::var_os("MARQUEE_CAST_E2E").is_none(),
            "ffmpeg is required here"
        );
        eprintln!("skipped: no ffmpeg");
        return;
    };
    let hevc = has_encoder(&ffmpeg, "libx265");
    let dir = std::env::temp_dir().join(format!("marquee-cast-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("film.mkv");
    let video = if hevc {
        ["-c:v", "libx265", "-x265-params", "log-level=error"]
    } else {
        ["-c:v", "libx264", "-tune", "zerolatency"]
    };
    let status = Command::new(&ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(["-f", "lavfi", "-i", "testsrc=size=640x360:rate=24:duration=40"])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=40"])
        .args([
            "-filter_complex",
            "[1:a]pan=5.1|c0=c0|c1=c0|c2=c0|c3=c0|c4=c0|c5=c0[a]",
        ])
        .args(["-map", "0:v", "-map", "[a]"])
        .args(video)
        .args(["-preset", "ultrafast", "-g", "48", "-c:a", "flac"])
        .arg(&source)
        .status()
        .unwrap();
    assert!(status.success(), "test MKV made");

    let caster = Caster::start(dir.join("sessions"), Some("127.0.0.1".parse().unwrap()))
        .await
        .unwrap();
    let session = tokio::time::timeout(
        Duration::from_secs(90),
        caster.start_session(&Plan {
            input: source.to_string_lossy().into_owned(),
            start: 12.0,
            video_codec: if hevc { "hevc" } else { "h264" }.into(),
            audio: Audio {
                index: Some(1),
                codec: Some("flac".into()),
                channels: Some(6),
            },
            ..Default::default()
        }),
    )
    .await
    .expect("ready in time")
    .unwrap();
    assert_eq!(session.offset, 12.0);

    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let playlist = http.get(&session.url).send().await.unwrap();
    assert_eq!(playlist.status(), 200);
    assert_eq!(
        playlist.headers()["content-type"],
        "application/vnd.apple.mpegurl"
    );
    let text = playlist.text().await.unwrap();
    assert!(text.contains("#EXT-X-MAP:URI=\"init.mp4\""), "{text}");
    assert!(
        text.contains("#EXT-X-START:TIME-OFFSET=0"),
        "starts at the beginning: {text}"
    );
    let first = text.lines().find(|l| l.ends_with(".m4s")).unwrap();

    // Init segment plus first media segment make a playable fMP4: check the
    // codecs with ffprobe (next to ffmpeg).
    let base = session.url.trim_end_matches("index.m3u8");
    let mut bytes = http
        .get(format!("{base}init.mp4"))
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap()
        .to_vec();
    bytes.extend(
        http.get(format!("{base}{first}"))
            .send()
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap(),
    );
    let probe_in = dir.join("probe.mp4");
    std::fs::write(&probe_in, &bytes).unwrap();
    let beside = ffmpeg.with_file_name("ffprobe");
    let ffprobe = if beside.is_file() {
        beside
    } else {
        "ffprobe".into()
    };
    let out = Command::new(ffprobe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_name,codec_tag_string,channels",
            "-of",
            "csv=p=0",
        ])
        .arg(&probe_in)
        .output()
        .unwrap();
    let probe = String::from_utf8_lossy(&out.stdout);
    if hevc {
        assert!(
            probe.contains("hevc,hvc1"),
            "HEVC copied and tagged hvc1: {probe}"
        );
    } else {
        assert!(probe.contains("h264"), "{probe}");
    }
    assert!(probe.contains("eac3"), "FLAC 5.1 converted to E-AC-3: {probe}");
    assert!(probe.contains(",6"), "surround kept: {probe}");

    // Nothing outside the session's own files, and nothing without the token.
    assert_eq!(
        http.get(format!("{base}..%2Fsecret"))
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    let wrong = session.url.replace(&session.token, "0000");
    assert_eq!(http.get(&wrong).send().await.unwrap().status(), 404);
    assert!(caster.produced(&session.token) >= 6.0);

    caster.stop(&session.token).await;
    assert_eq!(http.get(&session.url).send().await.unwrap().status(), 404);
    let _ = std::fs::remove_dir_all(&dir);
}
