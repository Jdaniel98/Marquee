//! Reads quality hints out of the free text addons put in stream names.
//!
//! There is no standard: addons write things like "Torrentio\n4k HDR" or
//! "1080p WEB-DL x265 · 2.1 GB". This pulls out the parts people choose by.

use serde::Serialize;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Quality {
    /// Vertical resolution: 2160, 1440, 1080, 720, 480.
    pub resolution: Option<u32>,
    pub hdr: bool,
    pub dolby_vision: bool,
    /// `hevc`, `av1` or `h264`.
    pub codec: Option<&'static str>,
    pub atmos: bool,
    pub size_bytes: Option<u64>,
}

impl Quality {
    pub fn parse(text: &str, size_hint: Option<u64>) -> Self {
        let lower = text.to_lowercase();
        // Split on anything that isn't a letter, digit or '+', so "4k"
        // matches in "[4K]" or "Movie.4K.HDR" but not inside "4k3j".
        let normalized = lower.replace("h.265", "h265").replace("h.264", "h264");
        let tokens: Vec<&str> = normalized
            .split(|c: char| !(c.is_alphanumeric() || c == '+'))
            .filter(|t| !t.is_empty())
            .collect();
        let has = |words: &[&str]| tokens.iter().any(|t| words.contains(t));

        let resolution = if has(&["2160p", "4k", "uhd", "2160"]) {
            Some(2160)
        } else if has(&["1440p", "2k"]) {
            Some(1440)
        } else if has(&["1080p", "1080", "fhd"]) {
            Some(1080)
        } else if has(&["720p", "720", "hd"]) {
            Some(720)
        } else if has(&["480p", "576p", "sd"]) {
            Some(480)
        } else {
            None
        };
        let dolby_vision = has(&["dv", "dovi", "dolbyvision"]) || lower.contains("dolby vision");
        let hdr = dolby_vision || has(&["hdr", "hdr10", "hdr10+", "hlg"]);
        let codec = if has(&["hevc", "x265", "h265"]) {
            Some("hevc")
        } else if has(&["av1"]) {
            Some("av1")
        } else if has(&["x264", "h264", "avc"]) {
            Some("h264")
        } else {
            None
        };
        Self {
            resolution,
            hdr,
            dolby_vision,
            codec,
            atmos: has(&["atmos"]),
            size_bytes: size_hint.or_else(|| parse_size(&lower)),
        }
    }
}

/// Finds "2.1 GB", "2.1GB" or "850 MB" anywhere in the text.
fn parse_size(text: &str) -> Option<u64> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if !bytes[i].is_ascii_digit()
            || (i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'.'))
        {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
            i += 1;
        }
        let number: f64 = match text[start..i].parse() {
            Ok(n) => n,
            Err(_) => continue,
        };
        let mut j = i;
        while j < bytes.len() && bytes[j] == b' ' {
            j += 1;
        }
        let rest = &text[j..];
        let unit = [
            ("tb", 1024f64.powi(4)),
            ("gib", 1024f64.powi(3)),
            ("gb", 1024f64.powi(3)),
            ("mib", 1024f64.powi(2)),
            ("mb", 1024f64.powi(2)),
        ]
        .into_iter()
        .find(|(u, _)| {
            rest.starts_with(u)
                && !rest[u.len()..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphabetic())
        });
        if let Some((_, m)) = unit {
            return Some((number * m) as u64);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_common_names() {
        let q = Quality::parse(
            "Torrentio\n4k HDR\nThe.Movie.2023.2160p.WEB-DL.DV.HDR10+.HEVC.Atmos 💾 18.4 GB",
            None,
        );
        assert_eq!(q.resolution, Some(2160));
        assert!(q.hdr && q.dolby_vision && q.atmos);
        assert_eq!(q.codec, Some("hevc"));
        assert_eq!(q.size_bytes, Some((18.4 * 1024.0 * 1024.0 * 1024.0) as u64));

        let q = Quality::parse("[1080p] WEB x264 850MB", None);
        assert_eq!(q.resolution, Some(1080));
        assert!(!q.hdr);
        assert_eq!(q.codec, Some("h264"));
        assert_eq!(q.size_bytes, Some(850 * 1024 * 1024));
    }

    #[test]
    fn avoids_false_matches() {
        let q = Quality::parse("Shadow Divers (2007)", None);
        assert_eq!(q, Quality::default());
        assert_eq!(Quality::parse("x", Some(42)).size_bytes, Some(42));
    }
}
