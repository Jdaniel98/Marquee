//! Choosing which file of a torrent to play, and building the magnet link.

/// Video file extensions, for picking a file when the addon didn't say.
const VIDEO: &[&str] = &[
    "mkv", "mp4", "m4v", "mov", "avi", "webm", "ts", "m2ts", "wmv", "flv", "mpg", "mpeg", "ogv",
];

/// Public trackers added to every magnet, so a torrent whose addon listed
/// few or no trackers still finds peers. DHT covers the rest.
const DEFAULT_TRACKERS: &[&str] = &[
    "udp://tracker.opentrackr.org:1337/announce",
    "udp://open.stealth.si:80/announce",
    "udp://tracker.torrent.eu.org:451/announce",
    "udp://exodus.desync.com:6969/announce",
    "udp://open.demonii.com:1337/announce",
];
const MAX_TRACKERS: usize = 30;

/// One file of a torrent, as far as picking is concerned.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub index: usize,
    /// Path inside the torrent, `/`-separated.
    pub path: String,
    pub len: u64,
    pub padding: bool,
}

/// What the stream asked for.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Want<'a> {
    pub file_idx: Option<usize>,
    pub file_name: Option<&'a str>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
}

pub fn is_video(path: &str) -> bool {
    path.rsplit('.')
        .next()
        .is_some_and(|ext| VIDEO.contains(&ext.to_ascii_lowercase().as_str()))
}

fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// `S01E02`, `s1e2`, `1x02` and the like, for this season and episode.
fn matches_episode(path: &str, season: u32, episode: u32) -> bool {
    let name = basename(path).to_ascii_lowercase();
    let b = name.as_bytes();
    let num_at = |mut i: usize| -> Option<(u32, usize)> {
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() && i - start < 4 {
            i += 1;
        }
        (i > start).then(|| (name[start..i].parse().unwrap_or(u32::MAX), i))
    };
    // `<num><sep><num>` starting at `i`, for this season and episode.
    let pair_at = |i: usize, sep: u8| -> bool {
        let Some((s, j)) = num_at(i) else { return false };
        if j >= b.len() || b[j] != sep {
            return false;
        }
        let Some((e, k)) = num_at(j + 1) else { return false };
        s == season && e == episode && (k == b.len() || !b[k].is_ascii_digit())
    };
    for i in 0..b.len() {
        let after_break = i == 0 || !b[i - 1].is_ascii_alphanumeric();
        // sNNeNN
        if b[i] == b's' && (i == 0 || !b[i - 1].is_ascii_alphabetic()) && pair_at(i + 1, b'e') {
            return true;
        }
        // NxNN
        if b[i].is_ascii_digit() && after_break && pair_at(i, b'x') {
            return true;
        }
    }
    false
}

/// The file to play: the index the addon gave, else the file it named,
/// else the episode by its SxxEyy tag, else the largest video file.
pub fn pick(files: &[Candidate], want: &Want<'_>) -> Option<usize> {
    let usable = |c: &&Candidate| !c.padding && c.len > 0;
    if let Some(i) = want.file_idx
        && let Some(c) = files.iter().filter(usable).find(|c| c.index == i)
    {
        return Some(c.index);
    }
    if let Some(name) = want.file_name.map(str::trim).filter(|n| !n.is_empty())
        && let Some(c) = files
            .iter()
            .filter(usable)
            .find(|c| basename(&c.path).eq_ignore_ascii_case(basename(name)))
    {
        return Some(c.index);
    }
    let videos: Vec<&Candidate> = files
        .iter()
        .filter(usable)
        .filter(|c| is_video(&c.path))
        .collect();
    if let (Some(s), Some(e)) = (want.season, want.episode)
        && let Some(c) = videos
            .iter()
            .filter(|c| matches_episode(&c.path, s, e))
            .max_by_key(|c| c.len)
    {
        return Some(c.index);
    }
    videos.iter().max_by_key(|c| c.len).map(|c| c.index)
}

/// A 40-character hex info hash, lowercased; `None` for anything else.
pub fn normalise_info_hash(raw: &str) -> Option<String> {
    let h = raw.trim();
    (h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| h.to_ascii_lowercase())
}

/// Trackers from an addon's `sources` (`tracker:udp://…`), plus the defaults.
/// Only udp, http and https announce URLs are kept.
pub fn trackers(sources: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let from_addon = sources.iter().filter_map(|s| s.strip_prefix("tracker:"));
    for t in from_addon.chain(DEFAULT_TRACKERS.iter().copied()) {
        let Ok(u) = url::Url::parse(t.trim()) else {
            continue;
        };
        if matches!(u.scheme(), "udp" | "http" | "https")
            && u.host_str().is_some()
            && !out.contains(&u.to_string())
        {
            out.push(u.to_string());
        }
        if out.len() == MAX_TRACKERS {
            break;
        }
    }
    out
}

pub fn magnet(info_hash: &str, trackers: &[String]) -> String {
    let mut m = format!("magnet:?xt=urn:btih:{info_hash}");
    for t in trackers {
        m.push_str("&tr=");
        m.push_str(&url::form_urlencoded::byte_serialize(t.as_bytes()).collect::<String>());
    }
    m
}

pub fn mime(path: &str) -> &'static str {
    match path.rsplit('.').next().map(str::to_ascii_lowercase).as_deref() {
        Some("mp4" | "m4v") => "video/mp4",
        Some("mkv") => "video/x-matroska",
        Some("webm") => "video/webm",
        Some("mov") => "video/quicktime",
        Some("avi") => "video/x-msvideo",
        Some("ts" | "m2ts") => "video/mp2t",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(index: usize, path: &str, len: u64) -> Candidate {
        Candidate {
            index,
            path: path.into(),
            len,
            padding: false,
        }
    }

    #[test]
    fn picks_by_index_name_episode_then_size() {
        let files = vec![
            c(0, "Show/sample.mkv", 50),
            c(1, "Show/Show.S01E01.1080p.mkv", 900),
            c(2, "Show/Show.S01E02.1080p.mkv", 950),
            c(3, "Show/Show.S01E10.1080p.mkv", 990),
            c(4, "Show/notes.nfo", 9999),
            Candidate {
                index: 5,
                path: ".pad/1".into(),
                len: 10,
                padding: true,
            },
        ];
        let want = |file_idx, file_name, season, episode| Want {
            file_idx,
            file_name,
            season,
            episode,
        };
        assert_eq!(pick(&files, &want(Some(2), None, None, None)), Some(2));
        assert_eq!(
            pick(&files, &want(Some(5), None, None, None)),
            Some(3),
            "padding index ignored"
        );
        assert_eq!(
            pick(&files, &want(None, Some("show.s01e01.1080p.MKV"), None, None)),
            Some(1)
        );
        assert_eq!(
            pick(&files, &want(None, None, Some(1), Some(1))),
            Some(1),
            "E01 not E10"
        );
        assert_eq!(pick(&files, &want(None, None, Some(1), Some(10))), Some(3));
        assert_eq!(
            pick(&files, &want(None, None, None, None)),
            Some(3),
            "largest video, not the .nfo"
        );
        assert_eq!(pick(&[c(0, "readme.txt", 5)], &Want::default()), None);
    }

    #[test]
    fn episode_tags() {
        assert!(matches_episode("Show.s02e05.mkv", 2, 5));
        assert!(matches_episode("Show - 2x05 - Title.mp4", 2, 5));
        assert!(!matches_episode("Show.S02E50.mkv", 2, 5));
        assert!(!matches_episode("Show.S12E05.mkv", 2, 5));
        assert!(!matches_episode("1080x720.mkv", 1080, 72));
    }

    #[test]
    fn hashes_trackers_and_magnets() {
        assert_eq!(
            normalise_info_hash(" 08ADA5A7A6183AAE1E09D831DF6748D566095A10 ").as_deref(),
            Some("08ada5a7a6183aae1e09d831df6748d566095a10")
        );
        assert!(normalise_info_hash("xyz").is_none());
        let t = trackers(&[
            "tracker:udp://a.test:80/announce".into(),
            "dht:08ada5a7a6183aae1e09d831df6748d566095a10".into(),
            "tracker:wss://b.test".into(),
            "tracker:file:///etc/passwd".into(),
        ]);
        assert_eq!(t[0], "udp://a.test:80/announce");
        assert!(!t.iter().any(|t| t.starts_with("wss") || t.starts_with("file")));
        assert_eq!(t.len(), 1 + DEFAULT_TRACKERS.len());
        let m = magnet("abc", &t[..1]);
        assert_eq!(m, "magnet:?xt=urn:btih:abc&tr=udp%3A%2F%2Fa.test%3A80%2Fannounce");
    }
}
