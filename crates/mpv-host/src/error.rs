use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("mpv error: {0}")]
    Mpv(String),

    #[error("media source is not allowed: {0}")]
    BlockedSource(String),

    #[error("command or property is not allowed: {0}")]
    NotAllowed(String),

    #[error("video surface error: {0}")]
    Surface(String),

    #[error("this render mode is not supported on this platform")]
    Unsupported,
}

impl From<libmpv2::Error> for Error {
    fn from(err: libmpv2::Error) -> Self {
        Error::Mpv(err.to_string())
    }
}
