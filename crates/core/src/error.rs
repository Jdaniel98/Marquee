use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error(transparent)]
    Addon(#[from] addon_client::AddonError),

    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("stored data is corrupt: {0}")]
    Corrupt(#[from] serde_json::Error),

    #[error("{0}")]
    Invalid(String),

    #[error("not found: {0}")]
    NotFound(String),
}
