//! Audio and subtitle tracks: listing, adding addon subtitles, and the
//! settings that decide which tracks start selected and how captions look.

use libmpv2::Mpv;
use serde::{Deserialize, Serialize};

/// Most tracks read from one file, so a malformed file can't stall the
/// event thread.
const MAX_TRACKS: i64 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrackKind {
    Audio,
    Sub,
}

/// One audio or subtitle track of the current file.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: i64,
    pub kind: Option<TrackKind>,
    pub title: Option<String>,
    /// Language tag from the file, such as `eng` or `en`.
    pub lang: Option<String>,
    pub codec: Option<String>,
    pub default: bool,
    pub forced: bool,
    /// Loaded from a separate file (an addon subtitle), not the video.
    pub external: bool,
    pub selected: bool,
    /// For external tracks: the URL it was loaded from.
    pub source: Option<String>,
    /// Audio only.
    pub channels: Option<i64>,
    pub hearing_impaired: bool,
    /// ffmpeg's stream index, for picking the same track when repackaging.
    pub ff_index: Option<i64>,
}

/// Reads the current file's audio and subtitle tracks.
pub(crate) fn read(mpv: &Mpv) -> Vec<Track> {
    let count = mpv
        .get_property::<i64>("track-list/count")
        .unwrap_or(0)
        .clamp(0, MAX_TRACKS);
    let s = |i: i64, f: &str| {
        mpv.get_property::<String>(&format!("track-list/{i}/{f}"))
            .ok()
            .filter(|v| !v.is_empty())
    };
    let b = |i: i64, f: &str| {
        mpv.get_property::<bool>(&format!("track-list/{i}/{f}"))
            .unwrap_or(false)
    };
    (0..count)
        .filter_map(|i| {
            let kind = match s(i, "type")?.as_str() {
                "audio" => TrackKind::Audio,
                "sub" => TrackKind::Sub,
                _ => return None,
            };
            Some(Track {
                id: mpv.get_property::<i64>(&format!("track-list/{i}/id")).ok()?,
                kind: Some(kind),
                title: s(i, "title"),
                lang: s(i, "lang"),
                codec: s(i, "codec"),
                default: b(i, "default"),
                forced: b(i, "forced"),
                external: b(i, "external"),
                selected: b(i, "selected"),
                source: s(i, "external-filename"),
                channels: mpv
                    .get_property::<i64>(&format!("track-list/{i}/demux-channel-count"))
                    .ok(),
                hearing_impaired: b(i, "hearing-impaired"),
                ff_index: mpv.get_property::<i64>(&format!("track-list/{i}/ff-index")).ok(),
            })
        })
        .collect()
}

/// How captions look. Applied straight away and kept for later files.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SubtitleStyle {
    /// Scale on top of the base size, 0.5 to 2.
    pub scale: f64,
    /// A dark box behind the text instead of an outline.
    pub background: bool,
    /// Vertical position: 100 is the bottom edge, lower moves up.
    pub position: i64,
}

impl Default for SubtitleStyle {
    fn default() -> Self {
        Self {
            scale: 1.0,
            background: false,
            position: 100,
        }
    }
}

impl SubtitleStyle {
    pub(crate) fn options(&self) -> Vec<(&'static str, String)> {
        let scale = if self.scale.is_finite() {
            self.scale.clamp(0.5, 2.0)
        } else {
            1.0
        };
        let mut out = vec![
            ("sub-scale", format!("{scale:.2}")),
            ("sub-pos", self.position.clamp(50, 100).to_string()),
        ];
        if self.background {
            out.push(("sub-border-style", "background-box".into()));
            out.push(("sub-back-color", "#B3000000".into()));
        } else {
            out.push(("sub-border-style", "outline-and-shadow".into()));
        }
        out
    }
}

/// Which tracks start selected when a file opens.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TrackPrefs {
    /// Turn subtitles on by themselves, in [`Self::subtitle_lang`].
    pub auto_subtitles: bool,
    /// Preferred subtitle languages, such as `en` or `en,fr`.
    pub subtitle_lang: Option<String>,
    /// Preferred audio languages. `None` keeps the file's default.
    pub audio_lang: Option<String>,
}

impl TrackPrefs {
    pub(crate) fn options(&self) -> Vec<(&'static str, String)> {
        let slang = clean_langs(self.subtitle_lang.as_deref());
        let alang = clean_langs(self.audio_lang.as_deref());
        if self.auto_subtitles {
            vec![
                ("slang", slang),
                ("alang", alang),
                // Nothing in the chosen language: fall back to the track
                // the file marks as default.
                ("subs-fallback", "default".into()),
            ]
        } else {
            vec![
                ("slang", String::new()),
                ("alang", alang),
                // Off means off, except forced subtitles (signs, foreign
                // dialogue) in the audio's language.
                ("subs-fallback", "no".into()),
                ("subs-fallback-forced", "yes".into()),
            ]
        }
    }
}

/// Keeps only language tags made of letters, so nothing odd reaches mpv's
/// list options.
fn clean_langs(raw: Option<&str>) -> String {
    raw.unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|l| (2..=3).contains(&l.len()) && l.bytes().all(|b| b.is_ascii_alphabetic()))
        .take(8)
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>()
        .join(",")
}

/// A short, printable label for a track added from an addon.
pub(crate) fn clean_label(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect::<String>()
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_are_sanitised() {
        assert_eq!(clean_langs(Some(" EN, fr ,x, eng ,e1,toolong")), "en,fr,eng");
        assert_eq!(clean_langs(None), "");
    }

    #[test]
    fn style_is_clamped() {
        let o = SubtitleStyle {
            scale: 9.0,
            background: true,
            position: 4,
        }
        .options();
        assert!(o.contains(&("sub-scale", "2.00".into())));
        assert!(o.contains(&("sub-pos", "50".into())));
        assert!(o.iter().any(|(k, _)| *k == "sub-back-color"));
    }

    #[test]
    fn subtitles_off_keeps_forced_tracks() {
        let o = TrackPrefs {
            auto_subtitles: false,
            subtitle_lang: Some("en".into()),
            audio_lang: None,
        }
        .options();
        assert!(o.contains(&("slang", String::new())));
        assert!(o.contains(&("subs-fallback-forced", "yes".into())));
    }

    #[test]
    fn labels_drop_control_characters() {
        assert_eq!(clean_label("  English\n(SDH)\u{7}  "), "English(SDH)");
    }
}
