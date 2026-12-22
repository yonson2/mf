use std::{cmp::Reverse, collections::HashMap, fmt, sync::Arc, time::Duration};

use crate::{Error, Result, tracker::Show};

use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, Api, Session, SessionOptions,
    TorrentStatsState,
};
use serde::Deserialize;
use tracing::{debug, warn};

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
    // #[serde(rename = "nyaa:leechers", default)]
    // leechers: u32,
    #[serde(rename = "nyaa:downloads", default)]
    downloads: u32,
    #[serde(rename = "nyaa:trusted")]
    trusted: Option<String>,
    #[serde(rename = "nyaa:remake")]
    remake: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SubsPleaseSchedule {
    schedule: HashMap<String, Vec<SubsPleaseShow>>,
}

#[derive(Debug, Deserialize)]
struct SubsPleaseShow {
    title: String,
}

#[derive(Debug, Clone)]
pub struct TorrentResult {
    pub title: String,
    pub link: String,
    pub seeders: u32,
    pub downloads: u32,
    pub trusted: bool,
    pub remake: bool,
}

impl TorrentResult {
    fn score(&self) -> (u32, bool, bool) {
        (self.seeders, self.trusted, !self.remake)
    }
}

impl From<NyaaItem> for TorrentResult {
    fn from(value: NyaaItem) -> Self {
        let NyaaItem {
            title,
            link,
            seeders,
            downloads,
            trusted,
            remake,
        } = value;
        let resolved_title = title.unwrap_or_else(|| link.clone());
        let trusted_flag = trusted
            .as_deref()
            .map(|v| v.eq_ignore_ascii_case("yes"))
            .unwrap_or(false);
        let remake_flag = remake
            .as_deref()
            .map(|v| v.eq_ignore_ascii_case("yes"))
            .unwrap_or(false);
        Self {
            title: resolved_title,
            link,
            seeders,
            downloads,
            trusted: trusted_flag,
            remake: remake_flag,
        }
    }
}

#[derive(Clone)]
pub struct TorrentStream {
    pub torrent_id: usize,
    pub file_id: usize,
    pub torrent_api: librqbit::Api,
    pub torrent_name: String,
    session: Arc<Session>,
}

impl fmt::Debug for TorrentStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TorrentStream")
            .field("torrent_id", &self.torrent_id)
            .field("file_id", &self.file_id)
            .field("torrent_name", &self.torrent_name)
            .field("file_api", &"<librqbit::Api>")
            .field("session", &"<librqbit::Session>")
            .finish()
    }
}

/// `download_torrent` takes in a link to a torrent page/file or magnet URI,
/// adds it to the session, selects the largest file and starts downloading it.
/// Returns a `TorrentStream` used by the HTTP server for streaming.
pub async fn download_torrent(link: &str) -> Result<TorrentStream> {
    // Output folder - always use OS temp directory
    let output_dir = downloads_root_dir().to_string_lossy().to_string();
    std::fs::create_dir_all(&output_dir).ok();

    // Create the session and Api
    let session = Session::new_with_opts(output_dir.clone().into(), SessionOptions::default())
        .await
        .map_err(|e| Error::TorrentError(format!("creating torrent session: {e}")))?;
    let api = Api::new(session.clone(), None);

    // Determine torrent source: magnet link or HTTP URL
    let is_magnet = link.starts_with("magnet:");
    let torrent_bytes = if is_magnet {
        None
    } else {
        Some(torrent_bytes_from_link(link).await?)
    };

    // Resolve metadata first to pick the largest file (list_only)
    let add_torrent = if is_magnet {
        AddTorrent::from_url(link)
    } else {
        AddTorrent::from_bytes(torrent_bytes.clone().unwrap())
    };
    let list_only = session
        .add_torrent(
            add_torrent,
            Some(AddTorrentOptions {
                list_only: true,
                ..Default::default()
            }),
        )
        .await
        .map_err(|e| Error::TorrentError(format!("Adding list_only: {e}")))?;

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

    debug!(
        "Torrent: {}, selected largest file index={} size={} bytes",
        name, file_id, largest_len
    );

    // 2) Add the torrent for real
    let add_torrent = if is_magnet {
        AddTorrent::from_url(link)
    } else {
        AddTorrent::from_bytes(torrent_bytes.unwrap())
    };
    let added = session
        .add_torrent(
            add_torrent,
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
        session,
    })
}

/// Puts the releases of `episode` first, then sorts by score.
fn sort_torrents(results: &mut [TorrentResult], episode: i32) {
    results.sort_by_cached_key(|r| Reverse((is_episode(&r.title, episode), r.score())));
}

/// Tells if a release title is for this one episode, not for another one or a batch.
pub fn is_episode(title: &str, episode: i32) -> bool {
    // What follows the resolution is codecs and tags, with numbers that aren't episodes.
    let title = title.to_lowercase();
    let name = title.split("1080p").next().unwrap_or_default();
    let is_number = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    let is_range = |word: &str| {
        word.split_once(['-', '~'])
            .is_some_and(|(from, to)| is_number(from) && is_number(to))
    };
    if name
        .split(|c: char| c.is_whitespace() || "()[]".contains(c))
        .any(is_range)
    {
        return false;
    }

    let mut depth = 0;
    let name: String = name
        .chars()
        .map(|c| {
            match c {
                '(' | '[' => depth += 1,
                ')' | ']' => depth -= 1,
                '.' | '_' => return ' ',
                _ if depth == 0 => return c,
                _ => {}
            }
            ' '
        })
        .collect();

    let mut last = None;
    let mut marked = None;
    let mut previous = "";
    for word in name.split_whitespace() {
        // S01E05
        if let Some((season, number)) = word.strip_prefix('s').and_then(|w| w.split_once('e'))
            && is_number(season)
        {
            return season.parse() != Ok(0) && parse_episode(number) == Some(episode);
        }
        let prefixed = word.strip_prefix("ep").or(word.strip_prefix('e'));
        if let Some(number) = prefixed.and_then(parse_episode) {
            marked = Some(number);
        } else if let Some(number) = parse_episode(word)
            && previous != "season"
        {
            last = Some(number);
            if matches!(previous, "-" | "episode" | "ep") {
                marked = last;
            }
        }
        previous = word;
    }
    marked.or(last) == Some(episode)
}

/// Reads "05" and "05v2".
fn parse_episode(word: &str) -> Option<i32> {
    let number = word.split_once('v').map_or(word, |(number, _)| number);
    number.parse().ok()
}

/// Lowercases and replaces every run of non-alphanumeric characters with one space.
fn normalize_title(title: &str) -> String {
    title
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Returns the SubsPlease title that matches the show's title or one of its alt titles.
fn match_subsplease_title(show: &Show, subsplease_titles: &[String]) -> Option<String> {
    let names: Vec<String> = std::iter::once(&show.title)
        .chain(&show.alt_titles)
        .map(|t| normalize_title(t))
        .collect();
    subsplease_titles
        .iter()
        .find(|t| names.contains(&normalize_title(t)))
        .cloned()
}

/// Finds the name SubsPlease uses for the show in its current airing schedule.
async fn subsplease_title(show: &Show) -> Result<Option<String>> {
    let body = reqwest::get("https://subsplease.org/api/?f=schedule&tz=UTC")
        .await
        .map_err(|e| Error::TorrentError(format!("Failed to fetch SubsPlease schedule: {}", e)))?
        .text()
        .await
        .map_err(|e| Error::TorrentError(format!("Failed to read SubsPlease schedule: {}", e)))?;
    let schedule: SubsPleaseSchedule = serde_json::from_str(&body)
        .map_err(|e| Error::TorrentError(format!("Failed to parse SubsPlease schedule: {}", e)))?;

    let titles: Vec<String> = schedule
        .schedule
        .into_values()
        .flatten()
        .map(|s| s.title)
        .collect();
    Ok(match_subsplease_title(show, &titles))
}

/// Searches torrents for the next episode of the provided show. Releases of that episode come
/// first, then what else the search found. Both are sorted by score.
pub async fn search_torrents(show: &Show) -> Result<Vec<TorrentResult>> {
    let next_episode = show.progress + 1;
    let title = match subsplease_title(show).await {
        Ok(Some(title)) => title,
        Ok(None) => show.title.clone(),
        Err(e) => {
            warn!("{}", e);
            show.title.clone()
        }
    };
    let query = format!("{} {:02} 1080p", title, next_episode);
    let encoded_query = urlencoding::encode(&query);

    let url = format!(
        "https://nyaa.si/?f=0&c=1_2&s=seeders&o=desc&page=rss&q={}",
        encoded_query
    );

    debug!("Searching nyaa.si for: {}", query);

    let xml_content = reqwest::get(&url)
        .await
        .map_err(|e| Error::TorrentError(format!("Failed to fetch from nyaa.si: {}", e)))?
        .text()
        .await
        .map_err(|e| Error::TorrentError(format!("Failed to read nyaa response: {}", e)))?;

    let rss: NyaaRss = serde_xml_rs::from_str(&xml_content)
        .map_err(|e| Error::TorrentError(format!("Failed to parse XML: {}", e)))?;

    if rss.channel.item.is_empty() {
        return Err(Error::TorrentError(format!(
            "Couldn't find torrent for show: {}, episode: {}",
            show.title, next_episode
        )));
    }

    let mut results: Vec<TorrentResult> = rss.channel.item.into_iter().map(Into::into).collect();
    sort_torrents(&mut results, next_episode);

    debug!(
        "Found {} torrents for '{}' episode {}",
        results.len(),
        show.title,
        next_episode
    );

    Ok(results)
}

/// `find_torrent` tries to find a torrent link from `nyaa` for the next
/// episode we haven't yet seen in a `Show`
pub async fn find_torrent(show: &Show) -> Result<String> {
    let TorrentResult {
        link,
        title,
        seeders,
        trusted,
        remake,
        downloads,
    } = search_torrents(show)
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| {
            Error::TorrentError(format!(
                "Couldn't find torrent for show: {}, episode: {}",
                show.title,
                show.progress + 1
            ))
        })?;

    debug!(
        "Found torrent: '{}' with {} seeders (trusted={}, remake={}, downloads={})",
        title, seeders, trusted, remake, downloads
    );

    Ok(link)
}

/// Async wrapper to download .torrent bytes without blocking the async runtime
async fn torrent_bytes_from_link(link: &str) -> Result<Vec<u8>> {
    let bytes = reqwest::get(link)
        .await
        .map_err(|e| Error::TorrentError(format!("Failed to fetch torrent data: {}", e)))?
        .bytes()
        .await
        .map_err(|e| Error::TorrentError(format!("Failed to store bytes: {}", e)))?;

    Ok(bytes.to_vec())
}

/// Root directory used to store temporary torrent downloads.
pub fn downloads_root_dir() -> std::path::PathBuf {
    std::env::temp_dir().join("mf_downloads")
}

/// Returns the expected download path for the main file/folder of a torrent stream.
pub fn download_path_for(stream: &TorrentStream) -> std::path::PathBuf {
    downloads_root_dir().join(&stream.torrent_name)
}

/// Deletes the downloaded file or directory associated with the given stream.
pub fn cleanup_download(stream: &TorrentStream) -> Result<()> {
    let download_path = download_path_for(stream);
    if !download_path.exists() {
        warn!("Download path not found: {}", download_path.display());
        return Ok(());
    }

    if download_path.is_dir() {
        std::fs::remove_dir_all(&download_path).map_err(|e| {
            Error::TorrentError(format!(
                "Failed to delete directory {}: {}",
                download_path.display(),
                e
            ))
        })?;
    } else {
        std::fs::remove_file(&download_path).map_err(|e| {
            Error::TorrentError(format!(
                "Failed to delete file {}: {}",
                download_path.display(),
                e
            ))
        })?;
    }
    Ok(())
}

/// Gracefully shuts down the torrent session associated with this stream.
pub async fn shutdown_stream(stream: &TorrentStream) {
    stream.session.stop().await;
}

/// Deletes the entire downloads directory used by mf.
pub fn cleanup_all_downloads() -> Result<()> {
    let root = downloads_root_dir();
    if !root.exists() {
        return Ok(());
    }

    if root.is_dir() {
        std::fs::remove_dir_all(&root).map_err(|e| {
            Error::TorrentError(format!(
                "Failed to delete downloads directory {}: {}",
                root.display(),
                e
            ))
        })?;
    } else {
        std::fs::remove_file(&root).map_err(|e| {
            Error::TorrentError(format!(
                "Failed to delete downloads file {}: {}",
                root.display(),
                e
            ))
        })?;
    }
    Ok(())
}

/// RAII helper to ensure downloads are removed when the application exits.
pub struct DownloadsCleanupGuard;

impl DownloadsCleanupGuard {
    pub fn new() -> Self {
        Self
    }
}

impl Drop for DownloadsCleanupGuard {
    fn drop(&mut self) {
        if let Err(e) = cleanup_all_downloads() {
            warn!("Failed to cleanup downloads on exit: {}", e);
        }
    }
}

#[cfg(test)]
mod tests {
    use anyhow::Context;

    use super::*;

    #[test]
    fn test_match_subsplease_title() {
        let show = Show {
            title: "Tsuihou Sareta Cheat Fuyo Majutsushi wa Kimama na Second Life wo Ouka Suru."
                .to_string(),
            alt_titles: vec![
                "The Laid-Off Cheat-Granting Mage Enjoys a Second Lease on Life".to_string(),
                "Chii-Fuyo".to_string(),
            ],
            media_id: 207329,
            entry_id: 0,
            progress: 0,
            latest: 1,
            status: anilist_sdk::models::MediaStatus::Releasing,
            cover_url: None,
            cover_color: None,
        };
        let titles = vec!["Black Clover".to_string(), "Chii Fuyo".to_string()];
        assert_eq!(
            match_subsplease_title(&show, &titles),
            Some("Chii Fuyo".to_string())
        );
        assert_eq!(match_subsplease_title(&show, &titles[..1]), None);
    }

    #[test]
    fn test_is_episode() {
        for (title, episode) in [
            (
                "[SubsPlease] Mob Psycho 100 S3 - 05 (1080p) [F27350CA].mkv",
                5,
            ),
            (
                "[ShouryuuReppa] Mob Psycho 100 S3 05 1080p [HEVC][x265][10bit][AAC]",
                5,
            ),
            (
                "[Raze] Mob Psycho 100 S3 - 05 x265 10bit 1080p 143.88fps.mkv",
                5,
            ),
            (
                "Mob Psycho 100 II 05 (1080p WEBRip x265 HEVC 10bit AAC 2.0) [UTR]",
                5,
            ),
            (
                "[Arukoru] Mob Psycho 100 II - Episode 05 - Discord  - Choices [1080p]",
                5,
            ),
            ("[SubsPlease] Some Show - 05v2 (1080p) [F27350CA].mkv", 5),
            (
                "Some Show S02E05 100 Meters 1080p CR WEB-DL DDP2.0 H.264-VARYG",
                5,
            ),
            ("Some.Show.S02E05.1080p.WEB-DL.AAC2.0.H.264", 5),
            (
                "One Piece - 1100 - 1080p WEB x264 -NanDesuKa (CR).mkv",
                1100,
            ),
        ] {
            assert!(is_episode(title, episode), "{title}");
            assert!(!is_episode(title, episode + 1), "{title}");
        }
        for (title, episode) in [
            (
                "[SubsPlease] Mob Psycho 100 S3 - 05 (1080p) [F27350CA].mkv",
                100,
            ),
            ("[HatSubs] One Piece 1100-1104 (BD 1080p 10-bit Opus)", 1100),
            ("[SweetSpot] Spy x Family (01-38) [BD HEVC 1080p AAC]", 1),
            ("[SubsPlease] Isekai Quartet 3 (01-12) (1080p) [Batch]", 3),
            (
                "SPY.x.FAMILY.S01E13-E25.1080p.BluRay.REMUX.AVC.FLAC.2.0-NAN0",
                13,
            ),
            (
                "My Hero Academia S01 1080p NF WEB-DL MULTi AAC2.0 H 264-VARYG",
                1,
            ),
            (
                "[Sylvar] SPY x FAMILY Season 3 v2 (BD Remux 1080p x264 8-bit FLAC)",
                3,
            ),
            (
                "[Yameii] My Hero Academia - S00E24 [English Dub] [CR WEB-DL 1080p]",
                24,
            ),
        ] {
            assert!(!is_episode(title, episode), "{title}");
        }
    }

    #[test]
    fn test_seeders_parsing() {
        let xml_content = r#"<?xml version="1.0" encoding="utf-8"?>
<rss xmlns:atom="http://www.w3.org/2005/Atom" xmlns:nyaa="https://nyaa.si/xmlns/nyaa" version="2.0">
    <channel>
        <title>Test RSS</title>
        <item>
            <title>[Erai-raws] Tougen Anki - 12 [1080p CR WEBRip HEVC AAC][MultiSub][5A4E59FD]</title>
            <link>https://nyaa.si/download/2024299.torrent</link>
            <nyaa:seeders>206</nyaa:seeders>
        </item>
        <item>
            <title>[SubsPlease] Tougen Anki - 12 (1080p) [6DC5B13C].mkv</title>
            <link>https://nyaa.si/download/2024219.torrent</link>
            <nyaa:seeders>809</nyaa:seeders>
        </item>
    </channel>
</rss>"#;

        println!("Raw XML:\n{}", xml_content);

        let rss: anyhow::Result<NyaaRss> =
            serde_xml_rs::from_str(xml_content).context("wrong format");
        match rss {
            Ok(parsed) => {
                println!("Successfully parsed RSS");
                println!("Number of items: {}", parsed.channel.item.len());

                for (i, item) in parsed.channel.item.iter().enumerate() {
                    println!(
                        "Item {}: title={:?}, seeders={}",
                        i, item.title, item.seeders
                    );
                }

                let best_item = parsed
                    .channel
                    .item
                    .iter()
                    .max_by_key(|item| item.seeders)
                    .unwrap();

                println!("Best item has {} seeders", best_item.seeders);
                assert!(best_item.seeders > 0, "Seeders should be parsed correctly");
            }
            Err(e) => {
                println!("Failed to parse RSS: {}", e);
                panic!("RSS parsing failed: {}", e);
            }
        }
    }

    #[tokio::test]
    async fn test_live_nyaa_search() {
        let query = "tougen anki 12 1080p";
        let encoded_query = urlencoding::encode(query);
        let url = format!(
            "https://nyaa.si/?f=0&c=1_2&s=seeders&o=desc&page=rss&q={}",
            encoded_query
        );

        println!("Searching URL: {}", url);

        let xml_content = reqwest::get(&url)
            .await
            .expect("Failed to fetch from nyaa.si")
            .text()
            .await
            .expect("Failed to read response");

        let rss: NyaaRss = serde_xml_rs::from_str(&xml_content).expect("Failed to parse XML");

        println!("Found {} items", rss.channel.item.len());

        for (i, item) in rss.channel.item.iter().take(3).enumerate() {
            println!(
                "Item {}: title={:?}, seeders={}",
                i, item.title, item.seeders
            );
        }

        if !rss.channel.item.is_empty() {
            let best_item = rss
                .channel
                .item
                .iter()
                .max_by_key(|item| item.seeders)
                .unwrap();
            println!(
                "Best item {:#?} has {} seeders",
                best_item.title, best_item.seeders
            );
        }
    }
}
