//! Client for the Stremio addon protocol.
//!
//! An addon is an HTTP server that serves `/manifest.json` and answers
//! `/{resource}/{type}/{id}.json` (optionally `/{resource}/{type}/{id}/{extra}.json`).
//! This crate parses manifests, decides which addons can answer a request,
//! builds request URLs, fetches responses with timeouts and size limits, and
//! classifies streams by whether Marquee can play them.
//!
//! Everything an addon returns is treated as untrusted data: it is parsed
//! into strict types, unknown fields are dropped, and nothing is executed.

mod client;
mod error;
mod manifest;
mod types;
mod url;

pub use self::url::{AddonUrl, extra_path_segment};
pub use client::{AddonClient, ClientConfig};
pub use error::{AddonError, Result};
pub use manifest::{CatalogDef, ExtraDef, Manifest, ManifestBehaviorHints, ResourceDef};
pub use types::{
    CatalogResponse, Meta, MetaPreview, MetaResponse, Stream, StreamBehaviorHints, StreamKind,
    StreamsResponse, Subtitle, SubtitlesResponse, Video,
};

/// The public Cinemeta metadata addon, used as a default metadata source.
pub const CINEMETA_URL: &str = "https://v3-cinemeta.strem.io";
