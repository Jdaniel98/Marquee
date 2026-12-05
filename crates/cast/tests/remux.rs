//! End to end with real ffmpeg: an MKV with HEVC video and 5.1 FLAC audio
//! (audio a TV can't take over AirPlay) becomes HLS with the video copied
//! and E-AC-3 audio, served over HTTP from a chosen start point, with its
//! subtitles (embedded or a separate file) as a WebVTT rendition.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use marquee_cast::{Audio, Caster, Plan, Subtitle, SubtitleInput, find_ffmpeg};

const SRT: &str = "1\n00:00:01,000 --> 00:00:03,000\nBefore the start\n\n\
                   2\n00:00:14,000 --> 00:00:16,000\nAt fourteen\n\n\
                   3\n00:00:25,000 --> 00:00:27,000\nAt twenty-five\n";

/// Every subtitle segment of a session, joined, once ffmpeg has made at
/// least `secs` of it.
async fn subtitle_text(
    http: &reqwest::Client,
    caster: &Caster,
    session: &marquee_cast::Session,
    secs: f64,
) -> String {
    for _ in 0..120 {
        if caster.produced(&session.token) >= secs {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let base = session.url.trim_end_matches("master.m3u8");
    let master = http.get(&session.url).send().await.unwrap().text().await.unwrap();
    assert!(
        master.contains("TYPE=SUBTITLES") && master.contains("LANGUAGE=\"en\""),
        "{master}"
    );
    assert!(master.contains("SUBTITLES=\"subs\"\nindex.m3u8"), "{master}");
    let list = http
        .get(format!("{base}subs.m3u8"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(list.contains("sub0.vtt") && !list.contains(".m4s"), "{list}");
    let mut all = String::new();
    for name in list.lines().filter(|l| l.ends_with(".vtt")) {
        let r = http.get(format!("{base}{name}")).send().await.unwrap();
        assert_eq!(r.status(), 200);
        assert!(
            r.headers()["content-type"]
                .to_str()
                .unwrap()
                .starts_with("text/vtt")
        );
        all.push_str(&r.text().await.unwrap());
    }
    all
}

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
    let srt = dir.join("en.srt");
    std::fs::write(&srt, SRT).unwrap();
    let video = if hevc {
        ["-c:v", "libx265", "-x265-params", "log-level=error"]
    } else {
        ["-c:v", "libx264", "-tune", "zerolatency"]
    };
    let status = Command::new(&ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(["-f", "lavfi", "-i", "testsrc=size=640x360:rate=24:duration=40"])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=40"])
        .arg("-i")
        .arg(&srt)
        .args([
            "-filter_complex",
            "[1:a]pan=5.1|c0=c0|c1=c0|c2=c0|c3=c0|c4=c0|c5=c0[a]",
        ])
        .args(["-map", "0:v", "-map", "[a]", "-map", "2:s"])
        .args(video)
        .args(["-preset", "ultrafast", "-g", "48", "-c:a", "flac", "-c:s", "srt"])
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

    // Subtitles, from the MKV and from a separate file, line up with the
    // session's start (12 s): the cue at 14 s shows 2 s in.
    for input in [
        SubtitleInput::Embedded(2),
        SubtitleInput::External(srt.to_string_lossy().into_owned()),
    ] {
        let session = caster
            .start_session(&Plan {
                input: source.to_string_lossy().into_owned(),
                start: 12.0,
                video_codec: if hevc { "hevc" } else { "h264" }.into(),
                audio: Audio {
                    index: Some(1),
                    codec: Some("flac".into()),
                    channels: Some(6),
                },
                subtitle: Some(Subtitle {
                    input: input.clone(),
                    language: Some("en".into()),
                    name: "English".into(),
                    delay: 0.0,
                }),
                ..Default::default()
            })
            .await
            .unwrap();
        assert!(session.url.ends_with("/master.m3u8"), "{}", session.url);
        let text = subtitle_text(&http, &caster, &session, 20.0).await;
        assert!(
            text.contains("00:00:02.000 --> 00:00:04.000\nAt fourteen"),
            "{input:?}: {text}"
        );
        assert!(
            text.contains("00:00:13.000 --> 00:00:15.000\nAt twenty-five"),
            "{input:?}: {text}"
        );
        assert!(!text.contains("Before the start"), "{input:?}: {text}");
        caster.stop(&session.token).await;
    }
    let _ = std::fs::remove_dir_all(&dir);
}
