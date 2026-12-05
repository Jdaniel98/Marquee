//! What the UI is allowed to ask the player to do.
//!
//! The webview renders data from third-party addons, so it is treated as
//! less trusted than the Rust core. mpv can do a lot (run scripts, open
//! arbitrary protocols, write files), so only a small, explicit set of
//! sources, commands and properties is accepted from the UI.

use std::path::Path;

use crate::error::{Error, Result};

/// Checks a media source before it reaches `loadfile`.
///
/// Accepts http(s) URLs and absolute paths to existing local files. Refuses
/// everything else, including mpv's special protocols (`av://`, `lavfi://`,
/// `edl://`, `memory://`, `file://` with tricks, and so on).
pub fn check_source(source: &str) -> Result<String> {
    let source = source.trim();
    if source.is_empty() || source.contains('\n') || source.contains('\0') {
        return Err(Error::BlockedSource("empty or malformed".into()));
    }
    if let Ok(url) = url::Url::parse(source) {
        return match url.scheme() {
            "http" | "https" if url.host_str().is_some() => Ok(url.to_string()),
            // A Windows path like C:\video.mkv parses as scheme "c".
            s if s.len() == 1 && cfg!(windows) => check_local(source),
            s => Err(Error::BlockedSource(format!("scheme `{s}`"))),
        };
    }
    check_local(source)
}

fn check_local(source: &str) -> Result<String> {
    let path = Path::new(source);
    if !path.is_absolute() {
        return Err(Error::BlockedSource("local paths must be absolute".into()));
    }
    if !path.is_file() {
        return Err(Error::BlockedSource("file does not exist".into()));
    }
    Ok(source.to_owned())
}

/// Commands the UI may run, with their argument counts.
const COMMANDS: &[(&str, usize, usize)] = &[
    // name, min args, max args
    ("cycle", 1, 2),
    ("seek", 1, 2),
    ("frame-step", 0, 0),
    ("frame-back-step", 0, 0),
    ("stop", 0, 0),
    ("sub-reload", 0, 1),
    ("show-text", 1, 2),
];

/// Properties `cycle` may touch, and properties the UI may set.
const PROPERTIES: &[&str] = &[
    "pause",
    "mute",
    "volume",
    "speed",
    "sid",
    "aid",
    "secondary-sid",
    "sub-visibility",
    "sub-delay",
    "audio-delay",
    "sub-scale",
    "sub-pos",
    "hwdec",
    "video-zoom",
    "panscan",
    "deband",
    "loop-file",
    "time-pos",
    "percent-pos",
];

pub fn check_command(name: &str, args: &[String]) -> Result<()> {
    let Some(&(_, min, max)) = COMMANDS.iter().find(|(n, ..)| *n == name) else {
        return Err(Error::NotAllowed(format!("command `{name}`")));
    };
    if args.len() < min || args.len() > max {
        return Err(Error::NotAllowed(format!("`{name}` takes {min}–{max} arguments")));
    }
    match name {
        "cycle" => check_property(&args[0])?,
        "seek" => {
            args[0]
                .parse::<f64>()
                .map_err(|_| Error::NotAllowed("seek target must be a number".into()))?;
            if let Some(mode) = args.get(1) {
                const MODES: &[&str] = &[
                    "relative",
                    "absolute",
                    "absolute-percent",
                    "relative-percent",
                    "exact",
                    "keyframes",
                ];
                if !mode.split('+').all(|m| MODES.contains(&m)) {
                    return Err(Error::NotAllowed(format!("seek mode `{mode}`")));
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// Checks an HTTP header an addon asks the player to send. Names must be
/// plain tokens; values can't contain line breaks (header injection) or
/// commas (mpv's list separator for `http-header-fields`).
pub fn check_header(name: &str, value: &str) -> Result<()> {
    let name_ok = !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b));
    let value_ok = value.len() <= 1024
        && !value
            .bytes()
            .any(|b| b == b'\r' || b == b'\n' || b == b',' || b == 0);
    const FORBIDDEN: &[&str] = &[
        "host",
        "content-length",
        "transfer-encoding",
        "connection",
        "cookie",
    ];
    if name_ok && value_ok && !FORBIDDEN.contains(&name.to_ascii_lowercase().as_str()) {
        Ok(())
    } else {
        Err(Error::NotAllowed(format!("header `{name}`")))
    }
}

pub fn check_property(name: &str) -> Result<()> {
    if PROPERTIES.contains(&name) {
        Ok(())
    } else {
        Err(Error::NotAllowed(format!("property `{name}`")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources() {
        assert!(check_source("https://cdn.example.com/a.mkv").is_ok());
        assert!(check_source("  http://10.0.0.5:8080/stream  ").is_ok());
        for bad in [
            "",
            "lavfi://testsrc",
            "av://v4l2:/dev/video0",
            "edl://%10%/etc/passwd",
            "memory://abc",
            "file:///etc/passwd",
            "ytdl://x",
            "relative/path.mkv",
            "https://a.test/x\nset vo null",
        ] {
            assert!(check_source(bad).is_err(), "{bad:?} should be refused");
        }
        let exe = std::env::current_exe().unwrap();
        assert!(check_source(exe.to_str().unwrap()).is_ok());
        assert!(check_source("/definitely/not/here.mkv").is_err());
    }

    #[test]
    fn commands() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(check_command("cycle", &a(&["pause"])).is_ok());
        assert!(check_command("seek", &a(&["-10", "relative+exact"])).is_ok());
        assert!(check_command("frame-step", &[]).is_ok());
        assert!(check_command("cycle", &a(&["script-opts"])).is_err());
        assert!(check_command("seek", &a(&["ten"])).is_err());
        assert!(check_command("seek", &a(&["10", "relative+run"])).is_err());
        assert!(check_command("run", &a(&["sh", "-c", "id"])).is_err());
        assert!(check_command("loadfile", &a(&["lavfi://x"])).is_err());
        assert!(check_command("frame-step", &a(&["x"])).is_err());
        assert!(check_property("volume").is_ok());
        assert!(check_property("input-ipc-server").is_err());
    }

    #[test]
    fn headers() {
        assert!(check_header("User-Agent", "Mozilla/5.0").is_ok());
        assert!(check_header("Referer", "https://site.test/").is_ok());
        assert!(check_header("X-Bad", "a\r\nHost: evil").is_err());
        assert!(check_header("X-List", "a,b").is_err());
        assert!(check_header("Bad Name", "v").is_err());
        assert!(check_header("Host", "evil.test").is_err());
        assert!(check_header("Cookie", "session=1").is_err());
    }
}
