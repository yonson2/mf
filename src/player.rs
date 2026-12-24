use crate::config::Config;
use crate::tracker::{Show, TrackerClient};
use crate::tui::UiEvent;
use crate::tv::Tv;
use crate::{Result, http, torrent};

use std::process::Stdio;
use std::sync::mpsc;
use std::time::Duration;
use tokio::process::Command;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;

/// Plays `url` on the TV if there is one, otherwise with a local `mpv`.
/// Returns when the player closes, or after closing it if `stop` is cancelled.
/// Without `terminal_input`, `mpv` leaves the keys and the mouse of the terminal to the TUI.
async fn run_player(
    url: &str,
    tv: Option<&Tv>,
    stop: &CancellationToken,
    terminal_input: bool,
) -> Result<()> {
    if let Some(tv) = tv {
        tv.play(url).await?;
        tokio::select! {
            _ = tv.wait_until_closed() => {}
            _ = stop.cancelled() => tv.close().await?,
        }
        return Ok(());
    }

    // Launch mpv
    let mut child = Command::new("mpv")
        .arg(url)
        .args((!terminal_input).then_some("--input-terminal=no"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| crate::Error::PlayerError(format!("Failed to launch mpv: {}", e)))?;

    // Wait for mpv to exit
    tokio::select! {
        status = child.wait() => {
            status.map_err(|e| crate::Error::PlayerError(format!("Failed to wait for mpv: {}", e)))?;
        }
        _ = stop.cancelled() => {
            child.kill().await.map_err(|e| crate::Error::PlayerError(format!("Failed to kill mpv: {}", e)))?;
        }
    }

    Ok(())
}

/// Cancels `stop` on Ctrl-C, so that playback cleans up. A second press quits at once.
async fn stop_on_ctrl_c(stop: CancellationToken) {
    if tokio::signal::ctrl_c().await.is_err() {
        return;
    }
    stop.cancel();
    if tokio::signal::ctrl_c().await.is_ok() {
        let _ = torrent::cleanup_all_downloads();
        std::process::exit(130);
    }
}

/// Core playback flow: download torrent, start HTTP server, play it,
/// then clean up. No AniList integration.
pub async fn play_torrent_raw(torrent_url: &str, on_tv: bool) -> Result<()> {
    let stop = CancellationToken::new();
    tokio::spawn(stop_on_ctrl_c(stop.clone()));

    let tv = if on_tv { Some(Tv::find().await?) } else { None };
    let stream = tokio::select! {
        stream = torrent::download_torrent(torrent_url) => stream?,
        _ = stop.cancelled() => return Ok(()),
    };

    let (url, server_handle) =
        http::start_http_server(stream.clone(), tv.as_ref().map(|t| t.local_ip)).await?;

    let played = run_player(&url, tv.as_ref(), &stop, true).await;

    // Stop the HTTP server
    server_handle.abort();

    // Shut down the torrent session gracefully to release resources
    torrent::shutdown_stream(&stream).await;

    // Cleanup any downloaded files
    torrent::cleanup_download(&stream)?;

    played
}

/// End-to-end flow to add a torrent to the client, expose it over HTTP,
/// play it, and cleanup once playback ends. Also schedules
/// an AniList progress update after 5 minutes of playback.
/// Cancelling `stop` closes the player and runs the same cleanup.
pub async fn play_torrent_with_mpv(
    show: &Show,
    torrent_url: &str,
    tx: mpsc::Sender<UiEvent>,
    on_tv: bool,
    stop: CancellationToken,
) -> Result<()> {
    let tv = if on_tv { Some(Tv::find().await?) } else { None };
    let stream = tokio::select! {
        stream = torrent::download_torrent(torrent_url) => stream?,
        _ = stop.cancelled() => return Ok(()),
    };

    let (url, server_handle) =
        http::start_http_server(stream.clone(), tv.as_ref().map(|t| t.local_ip)).await?;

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

    let played = run_player(&url, tv.as_ref(), &stop, false).await;

    // Abort the progress update task if still pending
    progress_update_task.abort();

    // Stop the HTTP server
    server_handle.abort();

    // Shut down the torrent session gracefully to release resources
    torrent::shutdown_stream(&stream).await;

    // Cleanup any downloaded files
    torrent::cleanup_download(&stream)?;

    played
}
