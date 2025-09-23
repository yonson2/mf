use std::fmt;

use crate::{Error, Result};

use librqbit::{AddTorrent, AddTorrentOptions, AddTorrentResponse, Api, Session, SessionOptions};
use tracing::{info, warn};

#[derive(Clone)]
pub struct TorrentStream {
    pub torrent_id: usize,
    pub file_id: usize,
    pub file_api: librqbit::Api,
}

impl fmt::Debug for TorrentStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TorrentStream")
            .field("torrent_id", &self.torrent_id)
            .field("file_id", &self.file_id)
            // Since file_api doesn't implement Debug, we provide a placeholder string.
            .field("file_api", &"<librqbit::Api>")
            .finish()
    }
}

/// `download_torrent` takes in a magnet link, fetches the largest file from it and
/// starts downloading it, returns the necessary info so
pub async fn download_torrent(magnet: &str) -> Result<TorrentStream> {
    // Output folder
    let output_dir = std::env::var("RQBIT_OUTPUT").unwrap_or_else(|_| "./downloads".into());
    std::fs::create_dir_all(&output_dir).ok();

    // Create the session and Api
    let session = Session::new_with_opts(output_dir.into(), SessionOptions::default())
        .await
        .map_err(|_| Error::TorrentError("creating torrent session".to_string()))?;
    let api = Api::new(session.clone(), None);

    // 1) Resolve metadata first to pick the largest file (list_only)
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

    // Choose largest file index using info.iter_file_details()
    let (largest_idx, largest_len) = info
        .iter_file_details()
        // 1. map_err is called on the Result *before* using '?' to unwrap it.
        .map_err(|_| Error::TorrentError("couldn't get file details".to_string()))?
        .enumerate()
        .max_by_key(|(_, d)| d.len)
        .map(|(i, d)| (i, d.len))
        // 2. ok_or_else's closure should return the Error value itself, not a Result<T, E>.
        .ok_or_else(|| Error::TorrentError("no file found".to_string()))?;

    info!(
        "Torrent: {}, selected largest file index={} size={} bytes",
        name, largest_idx, largest_len
    );

    // 2) Add the torrent for real, selecting only that file
    let added = session
        .add_torrent(
            AddTorrent::from_url(magnet),
            Some(AddTorrentOptions {
                paused: false,
                overwrite: true,
                only_files: Some(vec![largest_idx]),
                ..Default::default()
            }),
        )
        .await
        .map_err(|_| Error::TorrentError("starting file download".to_string()))?;

    let (id, _handle) = match added {
        AddTorrentResponse::Added(id, handle) => (id, handle),
        AddTorrentResponse::AlreadyManaged(id, handle) => {
            warn!("Torrent was already managed; reusing existing handle");
            (id, handle)
        }
        AddTorrentResponse::ListOnly(_) => unreachable!("we didn't set list_only this time"),
    };

    Ok(TorrentStream {
        torrent_id: id,
        file_id: largest_idx,
        file_api: api,
    })
}
