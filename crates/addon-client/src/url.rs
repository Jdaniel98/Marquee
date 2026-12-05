use std::fmt;
use std::net::IpAddr;

use url::Url;

use crate::error::{AddonError, Result};

/// A normalised addon base URL, without a trailing slash or `/manifest.json`.
///
/// Users paste addons in several shapes; all of these normalise to
/// `https://example.com/config`:
///
/// - `https://example.com/config/manifest.json`
/// - `https://example.com/config/`
/// - `stremio://example.com/config/manifest.json`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AddonUrl(Url);

impl AddonUrl {
    /// Parse and normalise user input into an addon base URL.
    pub fn parse(input: &str) -> Result<Self> {
        Self::parse_with(input, false)
    }

    /// Like [`AddonUrl::parse`], optionally allowing local and private hosts.
    /// Only tests and explicit developer settings should allow them.
    pub fn parse_with(input: &str, allow_private_hosts: bool) -> Result<Self> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(AddonError::InvalidUrl("empty".into()));
        }

        let rewritten = match trimmed.strip_prefix("stremio://") {
            Some(rest) => format!("https://{rest}"),
            None => trimmed.to_string(),
        };

        let mut url = Url::parse(&rewritten).map_err(|e| AddonError::InvalidUrl(e.to_string()))?;

        match url.scheme() {
            "https" | "http" => {}
            other => return Err(AddonError::BlockedUrl(format!("scheme `{other}`"))),
        }

        let host = url
            .host_str()
            .ok_or_else(|| AddonError::InvalidUrl("missing host".into()))?
            .to_string();

        if !allow_private_hosts && is_private_host(&host) {
            return Err(AddonError::BlockedUrl(format!("private or local host `{host}`")));
        }

        url.set_query(None);
        url.set_fragment(None);

        let mut path = url.path().trim_end_matches('/').to_string();
        if let Some(stripped) = path.strip_suffix("/manifest.json") {
            path = stripped.to_string();
        }
        url.set_path(&path);

        Ok(AddonUrl(url))
    }

    /// The URL of the addon's manifest.
    pub fn manifest_url(&self) -> String {
        format!("{}/manifest.json", self.base())
    }

    /// The URL for a resource request, such as a catalog, meta or stream request.
    ///
    /// `extra` holds catalog extras (`genre`, `skip`, `search`) and is encoded
    /// as an extra path segment, as the protocol requires.
    pub fn resource_url(&self, resource: &str, kind: &str, id: &str, extra: &[(&str, &str)]) -> String {
        let mut out = format!(
            "{}/{}/{}/{}",
            self.base(),
            encode_segment(resource),
            encode_segment(kind),
            encode_segment(id)
        );
        if !extra.is_empty() {
            out.push('/');
            out.push_str(&extra_path_segment(extra));
        }
        out.push_str(".json");
        out
    }

    /// The base URL as a string, without a trailing slash.
    pub fn base(&self) -> String {
        self.0.as_str().trim_end_matches('/').to_string()
    }
}

impl fmt::Display for AddonUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.base())
    }
}

/// Encode catalog extras as `key=value&key=value`, percent-encoding values.
pub fn extra_path_segment(extra: &[(&str, &str)]) -> String {
    extra
        .iter()
        .map(|(k, v)| format!("{}={}", encode_segment(k), encode_segment(v)))
        .collect::<Vec<_>>()
        .join("&")
}

fn encode_segment(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b':' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// True for `localhost`, `.local` names and IP literals in loopback,
/// private, link-local or unspecified ranges. A hostile addon must not be
/// able to make Marquee probe the user's home network.
fn is_private_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    if lower == "localhost" || lower.ends_with(".localhost") || lower.ends_with(".local") {
        return true;
    }
    let bare = lower.trim_start_matches('[').trim_end_matches(']');
    match bare.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified()
        }
        Ok(IpAddr::V6(ip)) => {
            let seg0 = ip.segments()[0];
            ip.is_loopback()
                || ip.is_unspecified()
                || (seg0 & 0xfe00) == 0xfc00 // unique local
                || (seg0 & 0xffc0) == 0xfe80 // link local
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalises_common_shapes() {
        let expected = "https://addon.example.com/abc";
        for input in [
            "https://addon.example.com/abc/manifest.json",
            "https://addon.example.com/abc/",
            "https://addon.example.com/abc",
            "stremio://addon.example.com/abc/manifest.json",
            "  https://addon.example.com/abc/manifest.json?x=1#frag  ",
        ] {
            assert_eq!(AddonUrl::parse(input).unwrap().base(), expected, "input: {input}");
        }
    }

    #[test]
    fn root_addon_has_no_trailing_slash() {
        let url = AddonUrl::parse("https://v3-cinemeta.strem.io/manifest.json").unwrap();
        assert_eq!(url.manifest_url(), "https://v3-cinemeta.strem.io/manifest.json");
    }

    #[test]
    fn blocks_bad_schemes_and_private_hosts() {
        for input in [
            "file:///etc/passwd",
            "ftp://example.com/manifest.json",
            "http://localhost:7000/manifest.json",
            "http://127.0.0.1/manifest.json",
            "http://192.168.1.10/manifest.json",
            "http://10.0.0.5/manifest.json",
            "http://[::1]/manifest.json",
            "http://printer.local/manifest.json",
        ] {
            assert!(
                matches!(AddonUrl::parse(input), Err(AddonError::BlockedUrl(_))),
                "should block {input}"
            );
        }
    }

    #[test]
    fn private_hosts_allowed_when_asked() {
        assert!(AddonUrl::parse_with("http://127.0.0.1:7000/manifest.json", true).is_ok());
    }

    #[test]
    fn builds_resource_urls_with_extras() {
        let url = AddonUrl::parse("https://addon.example.com").unwrap();
        assert_eq!(
            url.resource_url("catalog", "movie", "top", &[]),
            "https://addon.example.com/catalog/movie/top.json"
        );
        assert_eq!(
            url.resource_url("catalog", "movie", "top", &[("genre", "Sci-Fi"), ("skip", "100")]),
            "https://addon.example.com/catalog/movie/top/genre=Sci-Fi&skip=100.json"
        );
        assert_eq!(
            url.resource_url("catalog", "movie", "top", &[("search", "tears of steel")]),
            "https://addon.example.com/catalog/movie/top/search=tears%20of%20steel.json"
        );
        assert_eq!(
            url.resource_url("stream", "series", "tt0903747:1:2", &[]),
            "https://addon.example.com/stream/series/tt0903747:1:2.json"
        );
    }
}
