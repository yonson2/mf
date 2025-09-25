use std::process::Stdio;

use mf2::{
    config::{self},
    torrent::find_torrent,
    tracker::{Show, TrackerClient},
};
use tokio::process::Command;

const MAGNET: &str = "magnet:?xt=urn:btih:939f70e1382ceb977962e47ed300c0c79b55f00d&dn=I%20Was%20Reincarnated%20as%20the%207th%20Prince%20so%20I%20Can%20Take%20My%20Time%20Perfecting%20My%20Magical%20Ability%20S02E12%201080p%20NF%20WEB-DL%20AAC2.0%20H%20264-VARYG%20%28Tensei%20Shitara%20Dai%20Nana%20Ouji%20Dattanode%2C%20Kimamani%20Majutsu%20wo%20Kiwamemasu%202nd%20Season%2C%20Multi-Subs%29&tr=http%3A%2F%2Fnyaa.tracker.wf%3A7777%2Fannounce&tr=udp%3A%2F%2Fopen.stealth.si%3A80%2Fannounce&tr=udp%3A%2F%2Ftracker.opentrackr.org%3A1337%2Fannounce&tr=udp%3A%2F%2Fexodus.desync.com%3A6969%2Fannounce&tr=udp%3A%2F%2Ftracker.torrent.eu.org%3A451%2Fannounce";

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    config::Config::check_auth()?;
    let cfg = config::Config::load()?;
    let tracker = TrackerClient::new(cfg.anilist_api_key);

    // Get current user information
    let current_user = tracker.client.user().get_current_user().await?;
    println!("Current user: {} {}", current_user.name, current_user.id);

    // Get current user's anime list
    let anime_list = tracker
        .client
        .user()
        .get_current_user_anime_list(Some("CURRENT"))
        .await?;

    println!("LEN: {}", anime_list.len());

    for anime in anime_list {
        let show: Show = anime.into();
        println!("Watching: {} - {}", show.title, show.progress);

        if show.latest > show.progress {
            let torrent = find_torrent(&show)?;
            println!("NEW EPISODE for {} - {}", show.title, torrent);
        }
    }

    // println!("Currently watching {:#?} anime", anime_list.len());

    Ok(())
}

// #[tokio::main]
async fn main2() -> anyhow::Result<()> {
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
