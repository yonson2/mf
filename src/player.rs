use crate::config::Config;
use crate::tracker::{Show, TrackerClient};
use crate::tui::UiEvent;
use crate::{Result, http, torrent};

use std::process::Stdio;
use std::sync::mpsc;
use std::time::Duration;
use tokio::process::Command;
use tokio::time::sleep;

/// Core playback flow: download torrent, start HTTP server, play with mpv,
/// then clean up. No AniList integration.
pub async fn play_torrent_raw(torrent_url: &str) -> Result<()> {
    let stream = torrent::download_torrent(torrent_url).await?;

    let (url, server_handle) = http::start_http_server(stream.clone()).await?;

    // Launch mpv
    let mut child = Command::new("mpv")
        .arg(&url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| crate::Error::TorrentError(format!("Failed to launch mpv: {}", e)))?;

    // Wait for mpv to exit
    let _status = child
        .wait()
        .await
        .map_err(|e| crate::Error::TorrentError(format!("Failed to wait for mpv: {}", e)))?;

    // Stop the HTTP server
    server_handle.abort();

    // Shut down the torrent session gracefully to release resources
    torrent::shutdown_stream(&stream).await;

    // Cleanup any downloaded files
    torrent::cleanup_download(&stream)
}

/// End-to-end flow to add a torrent to the client, expose it over HTTP,
/// play it with `mpv`, and cleanup once playback ends. Also schedules
/// an AniList progress update after 5 minutes of playback.
pub async fn play_torrent_with_mpv(
    show: &Show,
    torrent_url: &str,
    tx: mpsc::Sender<UiEvent>,
) -> Result<()> {
    let stream = torrent::download_torrent(torrent_url).await?;

    let (url, server_handle) = http::start_http_server(stream.clone()).await?;

    // Launch mpv
    let mut child = Command::new("mpv")
        .arg(&url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| crate::Error::TorrentError(format!("Failed to launch mpv: {}", e)))?;

    // Schedule a progress update exactly after 5 minutes of playback.
    const MIN_WATCH_DURATION: Duration = Duration::from_secs(300);
    let show_for_update = show.clone();
    let tx_for_update = tx.clone();
    let progress_update_task = tokio::spawn(async move {
        sleep(MIN_WATCH_DURATION).await;
        let cfg = Config::load().unwrap();
        let tc = TrackerClient::new(cfg.anilist_api_key);
        match tc
            .client
            .user()
            .update_media_list_progress(show_for_update.entry_id, show_for_update.progress + 1)
            .await
        {
            Ok(_) => {
                let _ = tx_for_update.send(UiEvent::ProgressUpdated(None));
            }
            Err(e) => {
                let _ = tx_for_update.send(UiEvent::Error(format!(
                    "Error updating {}'s progress: {}",
                    show_for_update.title, e
                )));
            }
        }
    });

    // Wait for mpv to exit; if it exits before 5 minutes, cancel the scheduled update
    let _status = child
        .wait()
        .await
        .map_err(|e| crate::Error::TorrentError(format!("Failed to wait for mpv: {}", e)))?;

    // Abort the progress update task if still pending
    progress_update_task.abort();

    // Stop the HTTP server
    server_handle.abort();

    // Shut down the torrent session gracefully to release resources
    torrent::shutdown_stream(&stream).await;

    // Cleanup any downloaded files
    torrent::cleanup_download(&stream)
}
