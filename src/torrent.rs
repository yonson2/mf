use std::{fmt, time::Duration};

use crate::{Error, Result, tracker::Show};

use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, Api, Session, SessionOptions,
    TorrentStatsState,
};
use serde::Deserialize;
use tracing::{info, warn};

#[derive(Debug, Deserialize)]
struct NyaaRss {
    channel: NyaaChannel,
}

#[derive(Debug, Deserialize)]
struct NyaaChannel {
    item: Vec<NyaaItem>,
}

#[derive(Debug, Deserialize)]
struct NyaaItem {
    title: Option<String>,
    link: String,
    #[serde(rename = "nyaa:seeders", default)]
    seeders: u32,
}

#[derive(Clone)]
pub struct TorrentStream {
    pub torrent_id: usize,
    pub file_id: usize,
    pub torrent_api: librqbit::Api,
    pub torrent_name: String,
}

impl fmt::Debug for TorrentStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TorrentStream")
            .field("torrent_id", &self.torrent_id)
            .field("file_id", &self.file_id)
            .field("torrent_name", &self.torrent_name)
            .field("file_api", &"<librqbit::Api>")
            .finish()
    }
}

/// `download_torrent` takes in a magnet link, fetches the largest file from it and
/// starts downloading it, returns the necessary info so we can start an http route
/// from it that can be sent to video players
pub async fn download_torrent(magnet: &str) -> Result<TorrentStream> {
    // Output folder - always use OS temp directory
    let output_dir = std::env::temp_dir()
        .join("mf2_downloads")
        .to_string_lossy()
        .to_string();
    std::fs::create_dir_all(&output_dir).ok();

    // Create the session and Api
    let session = Session::new_with_opts(output_dir.clone().into(), SessionOptions::default())
        .await
        .map_err(|_| Error::TorrentError("creating torrent session".to_string()))?;
    let api = Api::new(session.clone(), None);

    // Resolve metadata first to pick the largest file (list_only)
    let list_only = session
        .add_torrent(
            AddTorrent::from_url(magnet),
            Some(AddTorrentOptions {
                list_only: true,
                ..Default::default()
            }),
        )
        .await
        .map_err(|_| Error::TorrentError("adding list_only torrent".to_string()))?;

    let (info, name) = match list_only {
        AddTorrentResponse::ListOnly(r) => {
            let torrent_name = r
                .info
                .clone()
                .name
                .map(|s| s.to_string())
                .unwrap_or_else(|| "<unknown>".into());
            (r.info, torrent_name)
        }
        _ => {
            return Err(Error::TorrentError(
                "expected ListOnly response, got other".to_string(),
            ));
        }
    };

    // Choose largest file
    let (file_id, largest_len) = info
        .iter_file_details()
        .map_err(|_| Error::TorrentError("couldn't get file details".to_string()))?
        .enumerate()
        .max_by_key(|(_, d)| d.len)
        .map(|(i, d)| (i, d.len))
        .ok_or_else(|| Error::TorrentError("no file found".to_string()))?;

    info!(
        "Torrent: {}, selected largest file index={} size={} bytes",
        name, file_id, largest_len
    );

    // 2) Add the torrent for real
    let added = session
        .add_torrent(
            AddTorrent::from_url(magnet),
            Some(AddTorrentOptions {
                paused: false,
                overwrite: true,
                only_files: Some(vec![file_id]),
                ..Default::default()
            }),
        )
        .await
        .map_err(|_| Error::TorrentError("starting file download".to_string()))?;

    let (torrent_id, _handle) = match added {
        AddTorrentResponse::Added(id, handle) => (id, handle),
        AddTorrentResponse::AlreadyManaged(id, handle) => {
            warn!("Torrent was already managed; reusing existing handle");
            (id, handle)
        }
        AddTorrentResponse::ListOnly(_) => unreachable!("we didn't set list_only this time"),
    };

    // Wait for torrent to be ready for streaming
    loop {
        match api.api_stats_v1(torrent_id.into()) {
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
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    Ok(TorrentStream {
        torrent_id,
        file_id,
        torrent_api: api,
        torrent_name: name,
    })
}

/// `find_torrent` tries to find a torrent link from `nyaa` for the next
///  episode we haven't yet seen in a `Show`
pub fn find_torrent(show: &Show) -> Result<String> {
    let next_episode = show.progress + 1;
    let query = format!("{} {} 1080p", show.title, next_episode);
    let encoded_query = urlencoding::encode(&query);

    let url = format!(
        "https://nyaa.si/?f=0&c=1_2&s=seeders&o=desc&page=rss&q={}",
        encoded_query
    );

    info!("Searching nyaa.si for: {}", query);

    let xml_content = ureq::get(&url)
        .call()
        .map_err(|e| Error::TorrentError(format!("Failed to fetch from nyaa.si: {}", e)))?
        .body_mut()
        .read_to_string()
        .map_err(|e| Error::TorrentError(format!("Failed to read nyaa response: {}", e)))?;

    let rss: NyaaRss = serde_xml_rs::from_str(&xml_content)
        .map_err(|e| Error::TorrentError(format!("Failed to parse XML: {}", e)))?;

    if rss.channel.item.is_empty() {
        return Err(Error::TorrentError(format!(
            "Couldn't find torrent for show: {}, episode: {}",
            show.title, next_episode
        )));
    }

    // Find the item with the highest seeders
    let best_item = rss
        .channel
        .item
        .iter()
        .max_by_key(|item| item.seeders)
        .unwrap(); // Safe because we checked is_empty above

    info!(
        "Found torrent: '{}' with {} seeders",
        best_item.title.as_deref().unwrap_or("No title"),
        best_item.seeders
    );

    Ok(best_item.link.clone())
}
