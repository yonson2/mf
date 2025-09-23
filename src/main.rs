use std::{net::SocketAddr, time::Duration};

use axum::{
    Router,
    body::Body,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode},
    response::IntoResponse,
    routing::get,
};
use http::header;
use mf2::torrent::TorrentStream;
use tokio::io::AsyncSeekExt;
use tokio::net::TcpListener;
use tokio_util::io::ReaderStream;
use tracing::{info, warn};

const MAGNET: &str = "magnet:?xt=urn:btih:c630d2c8e3dcd2937252100284ea5ad1090371e1&dn=%5BSubsPlease%5D%20Gachiakuta%20-%2011%20%281080p%29%20%5BE4D9692C%5D.mkv&tr=http%3A%2F%2Fnyaa.tracker.wf%3A7777%2Fannounce&tr=udp%3A%2F%2Fopen.stealth.si%3A80%2Fannounce&tr=udp%3A%2F%2Ftracker.opentrackr.org%3A1337%2Fannounce&tr=udp%3A%2F%2Fexodus.desync.com%3A6969%2Fannounce&tr=udp%3A%2F%2Ftracker.torrent.eu.org%3A451%2Fannounce";

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Logging
    // tracing_subscriber::fmt().init();
    // Optional: print stats periodically via Api
    let stream = mf2::torrent::download_torrent(MAGNET).await?;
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

    // 3) Start Axum HTTP server exposing GET /stream
    let app = Router::new()
        .route("/stream", get(stream_handler))
        .with_state(stream);

    // Bind to a free ephemeral port
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let addr: SocketAddr = listener.local_addr()?;
    let url = format!("http://{}/stream", addr);
    println!("Stream URL (try with mpv): {}", url);

    axum::serve(listener, app).await?;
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
