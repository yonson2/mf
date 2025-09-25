use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("HTTP server error: {0}")]
    HTTPError(#[from] std::io::Error),
    #[error("Torrent client error: {0}")]
    TorrentError(String),
    #[error("Configuration error: {0}")]
    ConfigurationError(#[from] confy::ConfyError),
}

/// Our own `Result` type wrapping our possible Errors
pub type Result<T> = std::result::Result<T, Error>;
