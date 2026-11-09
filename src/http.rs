use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    time::Duration,
};

use crate::torrent::TorrentStream;
use axum::{
    Router,
    body::Body,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode},
    response::IntoResponse,
    routing::get,
};
use http::header;
use tokio::net::TcpListener;
use tokio::{io::AsyncSeekExt, task::JoinHandle};
use tokio_util::io::ReaderStream;
use tracing::{info, warn};
use urlencoding::encode;

pub struct HttpServerHandle {
    server: JoinHandle<Result<(), std::io::Error>>,
    stats: JoinHandle<()>,
}

impl HttpServerHandle {
    pub fn abort(&self) {
        self.server.abort();
        self.stats.abort();
    }
}

impl Drop for HttpServerHandle {
    fn drop(&mut self) {
        self.abort();
    }
}

/// Serves the stream on localhost, or on `lan_ip` so that another device can play it.
pub async fn start_http_server(
    stream: TorrentStream,
    lan_ip: Option<IpAddr>,
) -> crate::Result<(String, HttpServerHandle)> {
    let stats_stream = stream.clone();
    let stats_handle = tokio::spawn(async move {
        let api = stats_stream.torrent_api.clone();
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            match api.api_stats_v1(stats_stream.torrent_id.into()) {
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
    // Start Axum HTTP server exposing GET /stream with filename
    let encoded_filename = encode(&stream.torrent_name);
    let mut app = Router::new();
    let (bind_ip, path) = match lan_ip {
        // The whole network can reach this server, so the URL must be unguessable.
        Some(ip) => (
            ip,
            format!("/{:032x}/{}", rand::random::<u128>(), encoded_filename),
        ),
        None => {
            app = app.route("/stream", get(stream_handler));
            (
                IpAddr::V4(Ipv4Addr::LOCALHOST),
                format!("/{}", encoded_filename),
            )
        }
    };
    let app = app
        .route(&path, get(stream_handler))
        .with_state(stream.clone());

    // Bind to a free ephemeral port
    let listener = TcpListener::bind((bind_ip, 0)).await?;
    let addr: SocketAddr = listener.local_addr()?;
    let url = format!("http://{}{}", addr, path);

    let handle = tokio::spawn(async move { axum::serve(listener, app).await });
    tokio::time::sleep(Duration::from_millis(100)).await;

    Ok((
        url,
        HttpServerHandle {
            server: handle,
            stats: stats_handle,
        },
    ))
}

async fn stream_handler(
    State(state): State<TorrentStream>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let mut stream = state
        .torrent_api
        .api_stream(state.torrent_id.into(), state.file_id)
        .map_err(internal_err)?;

    let mut status = StatusCode::OK;
    let mut out = HeaderMap::new();
    out.insert("Accept-Ranges", HeaderValue::from_static("bytes"));

    if let Some(val) = state
        .torrent_api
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
