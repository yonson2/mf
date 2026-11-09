use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("HTTP server error: {0}")]
    HTTPError(#[from] std::io::Error),
    #[error("Torrent client error: {0}")]
    TorrentError(String),
    #[error("Configuration error: {0}")]
    ConfigurationError(#[from] confy::ConfyError),
    #[error("Anilist error: {0}")]
    AnilistError(#[from] anilist_sdk::error::AniListError),
    #[error("TV error: {0}")]
    TvError(String),
}

/// Our own `Result` type wrapping our possible Errors
pub type Result<T> = std::result::Result<T, Error>;
