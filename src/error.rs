use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("An error occurred in the http server: {0}")]
    HTTPError(#[from] std::io::Error),
    #[error("An error occurred in the torrent client: {0}")]
    TorrentError(String),
}

pub type Result<T> = std::result::Result<T, Error>;
