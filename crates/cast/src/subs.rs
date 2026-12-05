//! Subtitles for the TV.
//!
//! mpv draws subtitles into the picture on the Mac, so the TV never sees
//! them. For AirPlay they travel as a WebVTT rendition of the HLS stream,
//! which Apple's player draws itself.
//!
//! ffmpeg writes the chosen track as one growing WebVTT file next to the
//! video. Its own HLS subtitle segmenter shifts cues after a seek, so the
//! server cuts that file into segments itself, lined up with the video's.

/// One cue, in seconds on the session's timeline.
#[derive(Debug, Clone, PartialEq)]
pub struct Cue {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// `HH:MM:SS.mmm` or `MM:SS.mmm`.
fn parse_time(s: &str) -> Option<f64> {
    let mut total = 0.0;
    for part in s.trim().split(':') {
        total = total * 60.0 + part.parse::<f64>().ok()?;
    }
    total.is_finite().then_some(total)
}

fn format_time(t: f64) -> String {
    let ms = (t.max(0.0) * 1000.0).round() as u64;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

/// The cues in a WebVTT file, ignoring the header, notes and styles.
pub fn parse_vtt(text: &str) -> Vec<Cue> {
    let text = text.replace("\r\n", "\n");
    let mut cues = vec![];
    for block in text.split("\n\n") {
        let mut lines = block.lines().skip_while(|l| l.trim().is_empty());
        // An optional identifier line comes before the timing line.
        let Some(timing) = lines.by_ref().find(|l| l.contains("-->")) else {
            continue;
        };
        let Some((a, b)) = timing.split_once("-->") else {
            continue;
        };
        // Cue settings (position, alignment) follow the end time.
        let end = b.split_whitespace().next().unwrap_or("");
        let (Some(start), Some(end)) = (parse_time(a), parse_time(end)) else {
            continue;
        };
        let body: Vec<&str> = lines.collect();
        if end > start && !body.is_empty() {
            cues.push(Cue {
                start,
                end,
                text: body.join("\n"),
            });
        }
    }
    cues
}

/// One WebVTT segment holding the cues that overlap `[from, to)`, moved by
/// `shift` seconds (the subtitle delay, and for a separate subtitle file,
/// minus where the session starts). Cue times are on the playlist's
/// timeline, which starts at the video's first timestamp, 0.
pub fn segment(cues: &[Cue], from: f64, to: f64, shift: f64) -> String {
    let mut out = String::from("WEBVTT\nX-TIMESTAMP-MAP=MPEGTS:0,LOCAL:00:00:00.000\n");
    for c in cues {
        let (start, end) = (c.start + shift, c.end + shift);
        if end > from && start < to && end > 0.0 {
            out.push_str(&format!(
                "\n{} --> {}\n{}\n",
                format_time(start),
                format_time(end),
                // A blank line would end the cue early.
                c.text.replace("\n\n", "\n")
            ));
        }
    }
    out
}

/// Where each video segment starts and ends, from the video playlist.
pub fn segment_bounds(video_playlist: &str) -> Vec<(f64, f64)> {
    let mut at = 0.0;
    video_playlist
        .lines()
        .filter_map(|l| l.strip_prefix("#EXTINF:"))
        .filter_map(|v| v.split(',').next()?.trim().parse::<f64>().ok())
        .map(|d| {
            let span = (at, at + d);
            at += d;
            span
        })
        .collect()
}

/// The subtitle playlist: one WebVTT segment per video segment, so it grows
/// and ends with the video's.
pub fn playlist(video_playlist: &str) -> String {
    let mut out = String::new();
    let mut n = 0;
    let mut lines = video_playlist.lines();
    while let Some(line) = lines.next() {
        if line.starts_with("#EXTINF:") {
            out.push_str(line);
            out.push('\n');
            // The segment's file name follows its duration.
            if lines.next().is_some() {
                out.push_str(&format!("sub{n}.vtt\n"));
                n += 1;
            }
        } else if line.starts_with("#EXT-X-MAP") || line.starts_with("#EXT-X-INDEPENDENT-SEGMENTS") {
            // Video only.
        } else if line.starts_with('#') {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// The multivariant playlist the TV opens: the video, with the subtitles
/// as a rendition that's on by default.
pub fn master(language: Option<&str>, name: &str) -> String {
    let clean = |s: &str| -> String {
        s.chars()
            .filter(|c| !matches!(c, '"' | '\n' | '\r' | ','))
            .take(60)
            .collect()
    };
    let name = match clean(name) {
        n if n.trim().is_empty() => "Subtitles".to_owned(),
        n => n,
    };
    let language = language
        .map(clean)
        .filter(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .map(|l| format!(",LANGUAGE=\"{l}\""))
        .unwrap_or_default();
    format!(
        "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-INDEPENDENT-SEGMENTS\n\
         #EXT-X-MEDIA:TYPE=SUBTITLES,GROUP-ID=\"subs\",NAME=\"{name}\"{language},DEFAULT=YES,AUTOSELECT=YES,FORCED=NO,URI=\"subs.m3u8\"\n\
         #EXT-X-STREAM-INF:BANDWIDTH=40000000,SUBTITLES=\"subs\"\n\
         index.m3u8\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const VTT: &str = "WEBVTT\n\n00:02.000 --> 00:04.000\nAt fourteen\n\n\
                       1\n00:01:13.500 --> 00:01:15.000 align:start\nTwo\nlines\n\n\
                       NOTE ignored\n\n00:05.000 --> 00:04.000\nbackwards\n";

    #[test]
    fn reads_cues() {
        let cues = parse_vtt(VTT);
        assert_eq!(cues.len(), 2);
        assert_eq!(
            cues[0],
            Cue {
                start: 2.0,
                end: 4.0,
                text: "At fourteen".into()
            }
        );
        assert_eq!(cues[1].start, 73.5);
        assert_eq!(cues[1].text, "Two\nlines");
    }

    #[test]
    fn segments_hold_overlapping_cues_moved_by_the_shift() {
        let cues = parse_vtt(VTT);
        let s = segment(&cues, 0.0, 6.0, 0.0);
        assert!(s.starts_with("WEBVTT\nX-TIMESTAMP-MAP"));
        assert!(s.contains("00:00:02.000 --> 00:00:04.000\nAt fourteen"));
        assert!(!s.contains("Two"));
        // A 1.5 s subtitle delay pushes the first cue across the boundary.
        let s = segment(&cues, 4.0, 10.0, 1.5);
        assert!(s.contains("00:00:03.500 --> 00:00:05.500"), "{s}");
        // A separate file starting 70 s before the session.
        let s = segment(&cues, 0.0, 6.0, -70.0);
        assert!(s.contains("00:00:03.500 --> 00:00:05.000\nTwo\nlines"), "{s}");
    }

    #[test]
    fn subtitle_playlist_follows_the_video() {
        let video = "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:6\n#EXT-X-PLAYLIST-TYPE:EVENT\n\
                     #EXT-X-INDEPENDENT-SEGMENTS\n#EXT-X-MAP:URI=\"init.mp4\"\n\
                     #EXTINF:6.0,\nseg00000.m4s\n#EXTINF:5.5,\nseg00001.m4s\n#EXT-X-ENDLIST\n";
        let p = playlist(video);
        assert!(!p.contains("EXT-X-MAP") && !p.contains(".m4s"));
        assert!(p.contains("#EXT-X-TARGETDURATION:6\n"));
        assert!(p.contains("#EXTINF:6.0,\nsub0.vtt\n#EXTINF:5.5,\nsub1.vtt\n#EXT-X-ENDLIST"));
        assert_eq!(segment_bounds(video), vec![(0.0, 6.0), (6.0, 11.5)]);
    }

    #[test]
    fn master_names_the_rendition_safely() {
        let m = master(Some("en"), "English \"SDH\"");
        assert!(m.contains("NAME=\"English SDH\",LANGUAGE=\"en\",DEFAULT=YES"));
        assert!(m.contains("SUBTITLES=\"subs\"\nindex.m3u8"));
        assert!(!master(Some("e n"), "").contains("LANGUAGE"));
        assert!(master(None, "").contains("NAME=\"Subtitles\""));
    }
}
