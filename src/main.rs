use std::process::Stdio;

use tokio::process::Command;

const MAGNET: &str = "magnet:?xt=urn:btih:9fcea6ce07c4ea9b75328551ab3bcaeabbf09cf6&dn=%5BSubsPlease%5D%20One%20Piece%20-%201144%20%281080p%29%20%5BEFED504E%5D.mkv&tr=http%3A%2F%2Fnyaa.tracker.wf%3A7777%2Fannounce&tr=udp%3A%2F%2Fopen.stealth.si%3A80%2Fannounce&tr=udp%3A%2F%2Ftracker.opentrackr.org%3A1337%2Fannounce&tr=udp%3A%2F%2Fexodus.desync.com%3A6969%2Fannounce&tr=udp%3A%2F%2Ftracker.torrent.eu.org%3A451%2Fannounce";

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Logging
    // tracing_subscriber::fmt().init();

    let stream = mf2::torrent::download_torrent(MAGNET).await?;

    let (url, server_handle) = mf2::http::start_http_server(stream.clone()).await?;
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
