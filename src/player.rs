use crate::config::Config;
use crate::tracker::{Show, TrackerClient};
use crate::tui::UiEvent;
use crate::{Result, http, torrent};

use std::process::Stdio;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};
use tokio::process::Command;

/// End-to-end flow to add a torrent to the client, expose it over HTTP,
/// play it with `mpv`, and cleanup once playback ends.
pub async fn play_torrent_with_mpv(
    show: &Show,
    torrent_url: &str,
    tx: Option<mpsc::Sender<UiEvent>>,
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

    // Start timing when mpv starts
    let start_time = Instant::now();

    // Wait for mpv to exit
    let _status = child
        .wait()
        .await
        .map_err(|e| crate::Error::TorrentError(format!("Failed to wait for mpv: {}", e)))?;

    // Check if mpv ran for at least 5 minutes (300 seconds)
    let watch_duration = start_time.elapsed();
    const MIN_WATCH_DURATION: Duration = Duration::from_secs(300);

    if watch_duration >= MIN_WATCH_DURATION {
        let show = show.clone();
        thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async move {
                let cfg = Config::load().unwrap();
                let tc = TrackerClient::new(cfg.anilist_api_key);
                match tc
                    .client
                    .user()
                    .update_media_list_progress(show.entry_id, show.progress + 1)
                    .await
                {
                    Ok(_) => {
                        if let Some(tx) = tx.as_ref() {
                            let _ = tx.send(UiEvent::ProgressUpdated);
                        }
                    }
                    Err(e) => {
                        if let Some(tx) = tx.as_ref() {
                            let _ = tx.send(UiEvent::Error(format!(
                                "Error updating {}'s progress: {}",
                                show.title, e
                            )));
                        }
                    }
                }
            })
        });
    }

    // Stop the HTTP server
    server_handle.abort();

    // Cleanup any downloaded files
    torrent::cleanup_download(&stream)
}
