use super::state::StatusKind;
use crate::{
    torrent::TorrentResult,
    tracker::{SearchResult, Show},
    tui::AppState,
};

#[derive(Debug)]
pub enum UiEvent {
    /// `LoadResult` is called when the user's currently watching list
    /// has been loaded.
    LoadResult(std::result::Result<Vec<Show>, String>),
    /// `LoadSearchResult` is called when the shows for a user's query have been loaded
    LoadSearchResult(std::result::Result<(String, Vec<SearchResult>), String>),
    /// `DataUpdated` is called after a user finishes watching an episode, we update
    /// the list without triggering a repaint of the current view.
    DataUpdated(std::result::Result<Vec<Show>, String>),
    /// `SetStatus` changes the view of the screen while the user is playing an episode
    /// (finding, playing, etc...)
    SetStatus(StatusKind),
    /// Torrent search completed, allowing the user to choose a specific result.
    LoadTorrentResults(std::result::Result<(Show, Vec<TorrentResult>), String>),
    /// Event to transition to the main list after playing an episode.
    PlaybackDone,
    /// Playback ended with an error, displays it to the user.
    PlaybackFailed(String),
    /// Event to trigger an update of the user's current list.
    /// Optionally sets the state to a new one.
    ProgressUpdated(Option<AppState>),
    /// When an error happens, displays it to the user.
    Error(String),
}
