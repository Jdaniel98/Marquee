use std::time::Duration;

use reqwest::{StatusCode, redirect};
use serde::de::DeserializeOwned;

use crate::error::{AddonError, Result};
use crate::manifest::Manifest;
use crate::types::{CatalogResponse, MetaResponse, StreamsResponse, SubtitlesResponse};
use crate::url::AddonUrl;

/// Limits for talking to addons.
#[derive(Debug, Clone)]
pub struct ClientConfig {
    /// Whole-request timeout. Slow addons are dropped rather than holding up
    /// the stream list.
    pub timeout: Duration,
    pub connect_timeout: Duration,
    /// Largest response body accepted, in bytes.
    pub max_body_bytes: usize,
    pub max_redirects: usize,
    /// Allow addons on localhost and private networks. Off by default; on
    /// for tests and for people who run addons on their own network.
    pub allow_private_hosts: bool,
    pub user_agent: String,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(6),
            connect_timeout: Duration::from_secs(3),
            max_body_bytes: 2 * 1024 * 1024,
            max_redirects: 3,
            allow_private_hosts: false,
            user_agent: concat!("Marquee/", env!("CARGO_PKG_VERSION")).to_owned(),
        }
    }
}

/// Fetches manifests and resources from addons.
///
/// Cheap to clone; clones share one connection pool.
#[derive(Debug, Clone)]
pub struct AddonClient {
    http: reqwest::Client,
    config: ClientConfig,
}

impl AddonClient {
    pub fn new(config: ClientConfig) -> Result<Self> {
        let allow_private = config.allow_private_hosts;
        let max_redirects = config.max_redirects;
        // Re-check every redirect target, so an addon can't bounce a request
        // to a host we would have refused up front.
        let policy = redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() >= max_redirects {
                return attempt.error("too many redirects");
            }
            match AddonUrl::parse_with(attempt.url().as_str(), allow_private) {
                Ok(_) => attempt.follow(),
                Err(e) => attempt.error(e.to_string()),
            }
        });
        let http = reqwest::Client::builder()
            .timeout(config.timeout)
            .connect_timeout(config.connect_timeout)
            .redirect(policy)
            .user_agent(config.user_agent.clone())
            .build()
            .map_err(|e| AddonError::Network(e.to_string()))?;
        Ok(Self { http, config })
    }

    pub fn config(&self) -> &ClientConfig {
        &self.config
    }

    /// Parse an install URL with this client's host policy.
    pub fn parse_url(&self, input: &str) -> Result<AddonUrl> {
        AddonUrl::parse_with(input, self.config.allow_private_hosts)
    }

    pub async fn fetch_manifest(&self, addon: &AddonUrl) -> Result<Manifest> {
        self.get_json(&addon.manifest_url()).await
    }

    pub async fn catalog(
        &self,
        addon: &AddonUrl,
        kind: &str,
        id: &str,
        extra: &[(&str, &str)],
    ) -> Result<CatalogResponse> {
        self.get_json(&addon.resource_url("catalog", kind, id, extra))
            .await
    }

    pub async fn meta(&self, addon: &AddonUrl, kind: &str, id: &str) -> Result<MetaResponse> {
        self.get_json(&addon.resource_url("meta", kind, id, &[])).await
    }

    pub async fn streams(&self, addon: &AddonUrl, kind: &str, id: &str) -> Result<StreamsResponse> {
        self.get_json(&addon.resource_url("stream", kind, id, &[])).await
    }

    pub async fn subtitles(
        &self,
        addon: &AddonUrl,
        kind: &str,
        id: &str,
        extra: &[(&str, &str)],
    ) -> Result<SubtitlesResponse> {
        self.get_json(&addon.resource_url("subtitles", kind, id, extra))
            .await
    }

    /// Like [`AddonClient::streams`], but checks the manifest first so addons
    /// that can't answer are skipped without a request.
    pub async fn streams_if_supported(
        &self,
        addon: &AddonUrl,
        manifest: &Manifest,
        kind: &str,
        id: &str,
    ) -> Result<StreamsResponse> {
        if !manifest.supports("stream", kind, id) {
            return Err(AddonError::Unsupported {
                resource: "stream".into(),
                kind: kind.into(),
            });
        }
        self.streams(addon, kind, id).await
    }

    async fn get_json<T: DeserializeOwned>(&self, url: &str) -> Result<T> {
        tracing::debug!(url, "addon request");
        let mut res = self
            .http
            .get(url)
            .header("accept", "application/json")
            .send()
            .await?;
        let status = res.status();
        if status != StatusCode::OK {
            return Err(AddonError::Status(status.as_u16()));
        }
        let limit = self.config.max_body_bytes;
        if res.content_length().is_some_and(|len| len > limit as u64) {
            return Err(AddonError::TooLarge { limit });
        }
        // Read in chunks so a server that lies about (or omits) its length
        // still can't push more than the limit into memory.
        let mut body =
            Vec::with_capacity(res.content_length().unwrap_or(16 * 1024).min(limit as u64) as usize);
        while let Some(chunk) = res.chunk().await? {
            if body.len() + chunk.len() > limit {
                return Err(AddonError::TooLarge { limit });
            }
            body.extend_from_slice(&chunk);
        }
        Ok(serde_json::from_slice(&body)?)
    }
}
