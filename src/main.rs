use std::{net::SocketAddr, process::Stdio, time::Duration};

use axum::{
    Router,
    body::Body,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode},
    response::IntoResponse,
    routing::get,
};
use http::header;
use librqbit::TorrentStatsState;
use mf2::torrent::TorrentStream;
use tokio::io::AsyncSeekExt;
use tokio::net::TcpListener;
use tokio::process::Command;
use tokio_util::io::ReaderStream;
use tracing::{info, warn};
use urlencoding::encode;

const MAGNET: &str = "magnet:?xt=urn:btih:9fcea6ce07c4ea9b75328551ab3bcaeabbf09cf6&dn=%5BSubsPlease%5D%20One%20Piece%20-%201144%20%281080p%29%20%5BEFED504E%5D.mkv&tr=http%3A%2F%2Fnyaa.tracker.wf%3A7777%2Fannounce&tr=udp%3A%2F%2Fopen.stealth.si%3A80%2Fannounce&tr=udp%3A%2F%2Ftracker.opentrackr.org%3A1337%2Fannounce&tr=udp%3A%2F%2Fexodus.desync.com%3A6969%2Fannounce&tr=udp%3A%2F%2Ftracker.torrent.eu.org%3A451%2Fannounce";

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Logging
    // tracing_subscriber::fmt().init();

    let stream = mf2::torrent::download_torrent(MAGNET).await?;

    // Wait for torrent to be ready for streaming
    loop {
        match stream.file_api.api_stats_v1(stream.torrent_id.into()) {
            Ok(stats) => {
                if matches!(
                    stats.state,
                    TorrentStatsState::Live | TorrentStatsState::Paused
                ) {
                    break;
                }
            }
            Err(e) => warn!("Error checking torrent state: {e}"),
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }

    {
        let api = stream.file_api.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(2)).await;
                match api.api_stats_v1(stream.torrent_id.into()) {
                    Ok(s) => {
                        let (dl_mbps, ul_mbps, remaining) = if let Some(live) = &s.live {
                            (
                                live.download_speed.mbps,
                                live.upload_speed.mbps,
                                live.time_remaining.as_ref().map(|d| d.to_string()),
                            )
                        } else {
                            (0.0, 0.0, None)
                        };
                        let progress_pct = if s.total_bytes > 0 {
                            (s.progress_bytes as f64) * 100.0 / (s.total_bytes as f64)
                        } else {
                            0.0
                        };
                        info!(
                            "state={:?} progress={:.2}% dl={:.2} Mbps ul={:.2} Mbps finished={} remaining={}",
                            s.state,
                            progress_pct,
                            dl_mbps,
                            ul_mbps,
                            s.finished,
                            remaining.as_deref().unwrap_or("-"),
                        );
                    }
                    Err(e) => {
                        warn!("stats fetch error: {e}");
                    }
                }
            }
        });
    }

    // Start Axum HTTP server exposing GET /stream with filename
    let encoded_filename = encode(&stream.torrent_name);
    let app = Router::new()
        .route("/stream", get(stream_handler))
        .route(&format!("/{}", encoded_filename), get(stream_handler))
        .with_state(stream.clone());

    // Bind to a free ephemeral port
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let addr: SocketAddr = listener.local_addr()?;
    let url = format!("http://{}/{}", addr, encoded_filename);

    // Create a channel to signal when server is ready
    let (tx, rx) = tokio::sync::oneshot::channel();

    // Spawn the HTTP server in a separate task
    let server_handle = tokio::spawn(async move {
        // Signal that we're about to start listening
        let _ = tx.send(());
        axum::serve(listener, app).await
    });

    // Wait for server to signal it's ready
    let _ = rx.await;

    // Small additional delay to ensure binding is complete
    tokio::time::sleep(Duration::from_millis(100)).await;

    // Launch mpv as subprocess
    let mut child = Command::new("mpv")
        .arg(&url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| anyhow::anyhow!("Failed to launch mpv: {}", e))?;

    // Wait for mpv to exit
    let _status = child.wait().await?;

    // Cancel the server when mpv closes
    server_handle.abort();

    // Clean up downloaded files from temp directory
    let temp_dir = std::env::temp_dir().join("mf2_downloads");
    let download_path = temp_dir.join(&stream.torrent_name);
    if download_path.exists() {
        if download_path.is_dir() {
            match std::fs::remove_dir_all(&download_path) {
                Ok(_) => {}
                Err(e) => eprintln!(
                    "Failed to delete directory {}: {}",
                    download_path.display(),
                    e
                ),
            }
        } else {
            match std::fs::remove_file(&download_path) {
                Ok(_) => {}
                Err(e) => eprintln!("Failed to delete file {}: {}", download_path.display(), e),
            }
        }
    } else {
        eprintln!("Download path not found: {}", download_path.display());
    }

    Ok(())
}

async fn stream_handler(
    State(state): State<TorrentStream>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let mut stream = state
        .file_api
        .api_stream(state.torrent_id.into(), state.file_id)
        .map_err(internal_err)?;

    let mut status = StatusCode::OK;
    let mut out = HeaderMap::new();
    out.insert("Accept-Ranges", HeaderValue::from_static("bytes"));

    if let Some(val) = state
        .file_api
        .torrent_file_mime_type(state.torrent_id.into(), state.file_id)
        .ok()
        .and_then(|mime| HeaderValue::from_str(mime).ok())
    {
        out.insert(header::CONTENT_TYPE, val);
    }

    if let Ok(disposition) =
        HeaderValue::from_str(&format!("inline; filename=\"{}\"", state.torrent_name))
    {
        out.insert(header::CONTENT_DISPOSITION, disposition);
    }

    // Handle simple Range: bytes=<start>-
    if let Some(range) = headers.get(header::RANGE) {
        let offset: Option<u64> = range
            .to_str()
            .ok()
            .and_then(|s| s.strip_prefix("bytes="))
            .and_then(|s| s.strip_suffix('-'))
            .and_then(|s| s.parse().ok());
        if let Some(start) = offset {
            use std::io::SeekFrom;
            status = StatusCode::PARTIAL_CONTENT;
            stream
                .seek(SeekFrom::Start(start))
                .await
                .map_err(internal_err)?;
            out.insert(
                header::CONTENT_LENGTH,
                HeaderValue::from_str(&(stream.len() - stream.position()).to_string())
                    .map_err(internal_err)?,
            );
            out.insert(
                header::CONTENT_RANGE,
                HeaderValue::from_str(&format!(
                    "bytes {}-{}/{}",
                    stream.position(),
                    stream.len().saturating_sub(1),
                    stream.len()
                ))
                .map_err(internal_err)?,
            );
        }
    } else {
        out.insert(
            header::CONTENT_LENGTH,
            HeaderValue::from_str(&stream.len().to_string()).map_err(internal_err)?,
        );
    }

    // Stream the body in 64 KiB chunks
    let s = ReaderStream::with_capacity(stream, 65536);
    Ok((status, (out, Body::from_stream(s))))
}

fn internal_err<E: std::fmt::Display>(e: E) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, format!("{e}"))
}
