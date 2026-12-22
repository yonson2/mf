//! Kotlin bindings of `mf-core`.

mod pairing;

use std::future::Future;
use std::sync::{Arc, LazyLock};

use anilist_sdk::error::AniListError;
use anilist_sdk::models::MediaStatus;
use mf_core::{
    http::{self, HttpServerHandle},
    torrent::{self, TorrentStream},
    tracker::{self, TrackerClient},
};
use tokio::runtime::Runtime;
use tokio_util::task::AbortOnDropHandle;

uniffi::setup_scaffolding!();

/// librqbit needs a multi-threaded runtime, which UniFFI's own tokio support doesn't use.
static RUNTIME: LazyLock<Runtime> =
    LazyLock::new(|| Runtime::new().expect("couldn't start the tokio runtime"));

/// Runs `future` on `RUNTIME`. It is aborted if the Kotlin coroutine is cancelled.
async fn run<T: Send + 'static>(
    future: impl Future<Output = Result<T, MfError>> + Send + 'static,
) -> Result<T, MfError> {
    AbortOnDropHandle::new(RUNTIME.spawn(future))
        .await
        .map_err(|e| MfError::Failed(e.to_string()))?
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
#[uniffi(flat_error)]
pub enum MfError {
    #[error("AniList did not accept the token")]
    Unauthorized,
    #[error("{0}")]
    Failed(String),
}

impl From<AniListError> for MfError {
    fn from(error: AniListError) -> Self {
        match error {
            AniListError::AuthenticationRequired { .. } => Self::Unauthorized,
            // AniList answers a malformed or expired token with a 400.
            AniListError::BadRequest { message } if message.contains("Invalid token") => {
                Self::Unauthorized
            }
            error => Self::Failed(error.to_string()),
        }
    }
}

impl From<mf_core::Error> for MfError {
    fn from(error: mf_core::Error) -> Self {
        match error {
            mf_core::Error::AnilistError(error) => error.into(),
            error => Self::Failed(error.to_string()),
        }
    }
}

#[derive(uniffi::Record)]
pub struct Show {
    pub title: String,
    pub alt_titles: Vec<String>,
    pub media_id: i32,
    pub entry_id: i32,
    pub progress: i32,
    pub latest: i32,
    pub cover_url: Option<String>,
    pub cover_color: Option<String>,
}

impl From<tracker::Show> for Show {
    fn from(show: tracker::Show) -> Self {
        Self {
            title: show.title,
            alt_titles: show.alt_titles,
            media_id: show.media_id,
            entry_id: show.entry_id,
            progress: show.progress,
            latest: show.latest,
            cover_url: show.cover_url,
            cover_color: show.cover_color,
        }
    }
}

impl From<Show> for tracker::Show {
    fn from(show: Show) -> Self {
        Self {
            title: show.title,
            alt_titles: show.alt_titles,
            media_id: show.media_id,
            entry_id: show.entry_id,
            progress: show.progress,
            latest: show.latest,
            // The torrent search doesn't use the status.
            status: MediaStatus::Releasing,
            cover_url: show.cover_url,
            cover_color: show.cover_color,
        }
    }
}

#[derive(uniffi::Record)]
pub struct Torrent {
    pub title: String,
    pub link: String,
    pub seeders: u32,
    pub trusted: bool,
    pub remake: bool,
    /// False for the other episodes and batches that the search also finds.
    pub exact_episode: bool,
}

#[derive(uniffi::Object)]
pub struct MfClient {
    tracker: TrackerClient,
}

#[uniffi::export]
impl MfClient {
    #[uniffi::constructor]
    pub fn new(token: String) -> Self {
        Self {
            tracker: TrackerClient::new(token),
        }
    }

    /// The shows of the user's current list that have new episodes.
    pub async fn new_shows(&self) -> Result<Vec<Show>, MfError> {
        let tracker = self.tracker.clone();
        run(async move {
            let shows = tracker.get_new_shows().await?;
            Ok(shows.into_iter().map(Into::into).collect())
        })
        .await
    }

    pub async fn set_progress(&self, entry_id: i32, progress: i32) -> Result<(), MfError> {
        let tracker = self.tracker.clone();
        run(async move { Ok(tracker.update_show_progress(entry_id, progress).await?) }).await
    }

    pub async fn drop_show(&self, entry_id: i32) -> Result<(), MfError> {
        let tracker = self.tracker.clone();
        run(async move { Ok(tracker.drop_show(entry_id).await?) }).await
    }
}

/// Finds torrents for the next episode of `show`, exact matches first.
#[uniffi::export]
pub async fn search_torrents(show: Show) -> Result<Vec<Torrent>, MfError> {
    run(async move {
        let episode = show.progress + 1;
        let torrents = torrent::search_torrents(&show.into()).await?;
        Ok(torrents
            .into_iter()
            .map(|t| Torrent {
                exact_episode: torrent::is_episode(&t.title, episode),
                title: t.title,
                link: t.link,
                seeders: t.seeders,
                trusted: t.trusted,
                remake: t.remake,
            })
            .collect())
    })
    .await
}

#[derive(uniffi::Record)]
pub struct StreamStats {
    /// Download speed in MiB/s.
    pub speed: f64,
    pub peers: u32,
}

/// A torrent that downloads while a local HTTP server exposes it at `url`.
#[derive(uniffi::Object)]
pub struct Stream {
    url: String,
    stream: TorrentStream,
    server: HttpServerHandle,
}

/// Deletes what an earlier run left behind if the system killed the app.
#[uniffi::export]
pub fn cleanup_downloads() -> Result<(), MfError> {
    Ok(torrent::cleanup_all_downloads()?)
}

#[uniffi::export]
pub async fn start_stream(link: String) -> Result<Arc<Stream>, MfError> {
    run(async move {
        let stream = torrent::download_torrent(&link).await?;
        let (url, server) = http::start_http_server(stream.clone(), None).await?;
        Ok(Arc::new(Stream {
            url,
            stream,
            server,
        }))
    })
    .await
}

#[uniffi::export]
impl Stream {
    pub fn url(&self) -> String {
        self.url.clone()
    }

    pub fn stats(&self) -> Option<StreamStats> {
        let stats = self
            .stream
            .torrent_api
            .api_stats_v1(self.stream.torrent_id.into())
            .ok()?;
        let live = stats.live?;
        Some(StreamStats {
            speed: live.download_speed.mbps,
            peers: live.snapshot.peer_stats.live as u32,
        })
    }

    /// Stops the download and deletes its files.
    pub async fn stop(&self) -> Result<(), MfError> {
        self.server.abort();
        let stream = self.stream.clone();
        run(async move {
            torrent::shutdown_stream(&stream).await;
            Ok(torrent::cleanup_download(&stream)?)
        })
        .await
    }
}
