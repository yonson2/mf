use crate::{
    torrent::TorrentResult,
    tracker::{SearchResult, Show},
};

#[derive(Debug, Clone, Copy)]
pub enum StatusKind {
    FindingEpisode,
    PlayingEpisode,
    UpdatingList,
}

#[derive(Debug, Clone)]
pub enum AppState {
    AddingSearchInput(String),
    // original query, results
    AddingSearchResults(String, Vec<SearchResult>),
    // selected show, current input
    AddingEpisodeInput(SearchResult, String),
    Loading,
    Loaded,
    SelectingTorrent(Show, Vec<TorrentResult>),
    Status(StatusKind),
    Error(String),
}
