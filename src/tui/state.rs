use crate::tracker::SearchResult;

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
    Status(StatusKind),
    Error(String),
}
