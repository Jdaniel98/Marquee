//! A private HTTP server the player reads torrent files from.
//!
//! It listens on 127.0.0.1 only, on a random port, and does one thing:
//! serve the bytes of a file that the engine opened, with Range support so
//! the player can seek. Each opened file gets a random 128-bit token in its
//! path; without the token there's nothing to fetch. The Host header must
//! be our own address, so a web page can't reach the server through a
//! DNS-rebinding trick.
//!
//! For AirPlay, a second listener can serve on the home network, because the
//! TV fetches the file itself. It serves only files explicitly shared for
//! that (`lan`), still behind their tokens.

use std::collections::HashMap;
use std::io::SeekFrom;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use librqbit::ManagedTorrent;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

#[derive(Clone)]
pub(crate) struct Target {
    pub torrent: Arc<ManagedTorrent>,
    pub file_id: usize,
    pub mime: &'static str,
    /// Info hash, so closing a torrent can drop its tokens.
    pub info_hash: String,
    /// Also reachable from the home network (for AirPlay).
    pub lan: bool,
}

pub(crate) type Targets = Arc<Mutex<HashMap<String, Target>>>;

#[derive(Clone)]
struct AppState {
    targets: Targets,
    host: String,
    /// The home-network listener: serves only targets shared with `lan`.
    lan: bool,
}

pub(crate) async fn start(targets: Targets) -> std::io::Result<SocketAddr> {
    serve_on(targets, std::net::IpAddr::from([127, 0, 0, 1]), false).await
}

/// Listen on the home-network address too, for AirPlay.
pub(crate) async fn start_lan(targets: Targets, ip: std::net::IpAddr) -> std::io::Result<SocketAddr> {
    serve_on(targets, ip, true).await
}

async fn serve_on(targets: Targets, ip: std::net::IpAddr, lan: bool) -> std::io::Result<SocketAddr> {
    let listener = tokio::net::TcpListener::bind((ip, 0)).await?;
    let addr = listener.local_addr()?;
    let state = AppState {
        targets,
        host: addr.to_string(),
        lan,
    };
    let app = Router::new()
        .route("/s/{token}/{*name}", get(serve))
        .with_state(state);
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app).await {
            tracing::error!(error = %e, "torrent stream server stopped");
        }
    });
    Ok(addr)
}

/// `bytes=START-END`, `bytes=START-` or `bytes=-SUFFIX` as a half-open range
/// within `len`. `None` for no header; `Some(Err)` for one we can't satisfy.
pub(crate) fn parse_range(header: Option<&str>, len: u64) -> Option<Result<(u64, u64), ()>> {
    let spec = header?.trim().strip_prefix("bytes=")?;
    // Only the first range of a multi-range request; players ask for one.
    let spec = spec.split(',').next()?.trim();
    let (a, b) = spec.split_once('-')?;
    let r = match (a.trim(), b.trim()) {
        ("", "") => return Some(Err(())),
        ("", suffix) => match suffix.parse::<u64>() {
            Ok(n) if n > 0 => Ok((len.saturating_sub(n), len)),
            _ => Err(()),
        },
        (start, "") => match start.parse::<u64>() {
            Ok(s) if s < len => Ok((s, len)),
            _ => Err(()),
        },
        (start, end) => match (start.parse::<u64>(), end.parse::<u64>()) {
            (Ok(s), Ok(e)) if s <= e && s < len => Ok((s, (e + 1).min(len))),
            _ => Err(()),
        },
    };
    Some(r)
}

async fn serve(
    State(state): State<AppState>,
    Path((token, _name)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let host_ok = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|h| h == state.host);
    if !host_ok {
        return StatusCode::FORBIDDEN.into_response();
    }
    let target = state
        .targets
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&token)
        .cloned();
    let Some(target) = target.filter(|t| !state.lan || t.lan) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut stream = match target.torrent.clone().stream(target.file_id).await {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!(error = %e, "couldn't open torrent stream");
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    let len = stream.len();
    let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let mut out = HeaderMap::new();
    out.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    out.insert(header::CONTENT_TYPE, HeaderValue::from_static(target.mime));
    out.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));

    let (status, start, end) = match parse_range(range, len) {
        None => (StatusCode::OK, 0, len),
        Some(Ok((s, e))) => (StatusCode::PARTIAL_CONTENT, s, e),
        Some(Err(())) => {
            out.insert(
                header::CONTENT_RANGE,
                HeaderValue::from_str(&format!("bytes */{len}"))
                    .unwrap_or(HeaderValue::from_static("bytes */0")),
            );
            return (StatusCode::RANGE_NOT_SATISFIABLE, out).into_response();
        }
    };
    if start > 0
        && let Err(e) = stream.seek(SeekFrom::Start(start)).await
    {
        tracing::warn!(error = %e, "torrent stream seek failed");
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let take = end - start;
    if let Ok(v) = HeaderValue::from_str(&take.to_string()) {
        out.insert(header::CONTENT_LENGTH, v);
    }
    if status == StatusCode::PARTIAL_CONTENT
        && let Ok(v) = HeaderValue::from_str(&format!("bytes {start}-{}/{len}", end.saturating_sub(1)))
    {
        out.insert(header::CONTENT_RANGE, v);
    }
    let body = tokio_util::io::ReaderStream::with_capacity(stream.take(take), 256 * 1024);
    (status, out, Body::from_stream(body)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(parse_range(None, 100), None);
        assert_eq!(parse_range(Some("bytes=0-"), 100), Some(Ok((0, 100))));
        assert_eq!(parse_range(Some("bytes=10-19"), 100), Some(Ok((10, 20))));
        assert_eq!(
            parse_range(Some("bytes=90-500"), 100),
            Some(Ok((90, 100))),
            "end clamped"
        );
        assert_eq!(parse_range(Some("bytes=-30"), 100), Some(Ok((70, 100))));
        assert_eq!(parse_range(Some("bytes=5-9, 20-30"), 100), Some(Ok((5, 10))));
        assert_eq!(parse_range(Some("bytes=100-"), 100), Some(Err(())));
        assert_eq!(parse_range(Some("bytes=20-10"), 100), Some(Err(())));
        assert_eq!(parse_range(Some("bytes=-"), 100), Some(Err(())));
        assert_eq!(parse_range(Some("items=0-1"), 100), None);
    }
}
