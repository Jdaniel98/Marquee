use thiserror::Error;

pub type Result<T> = std::result::Result<T, AddonError>;

#[derive(Debug, Error)]
pub enum AddonError {
    #[error("invalid addon URL: {0}")]
    InvalidUrl(String),

    #[error("addon URL is not allowed: {0}")]
    BlockedUrl(String),

    #[error("addon does not provide `{resource}` for type `{kind}`")]
    Unsupported { resource: String, kind: String },

    #[error("request to addon timed out")]
    Timeout,

    #[error("addon responded with HTTP {0}")]
    Status(u16),

    #[error("addon response is larger than the {limit} byte limit")]
    TooLarge { limit: usize },

    #[error("addon response is not valid JSON for this resource: {0}")]
    Parse(#[from] serde_json::Error),

    #[error("network error: {0}")]
    Network(String),
}

impl From<reqwest::Error> for AddonError {
    fn from(err: reqwest::Error) -> Self {
        if err.is_timeout() {
            AddonError::Timeout
        } else if let Some(status) = err.status() {
            AddonError::Status(status.as_u16())
        } else {
            AddonError::Network(err.to_string())
        }
    }
}
