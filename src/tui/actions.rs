use std::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::{
    player,
    torrent::{self, TorrentResult},
    tracker::{SearchResult, Show},
};

use super::App;
use super::events::UiEvent;
use super::state::{AppState, StatusKind};

pub trait Actions {
    fn spawn_load_anime_data(&self, tx: mpsc::Sender<UiEvent>, repaint: bool) -> JoinHandle<()>;
    fn previous_item(&mut self);
    fn next_item(&mut self);
    fn previous_row(&mut self);
    fn next_row(&mut self);
    fn can_interact_with_list(&self) -> bool;
    fn quit(&mut self);
    fn increase_watch_count(&mut self);
    fn play_selected(&mut self);
    fn perform_search(&mut self, query: &str) -> JoinHandle<()>;
    fn add_show_to_list(&mut self, show: &SearchResult, episode: u32);
    fn navigate_list_up(&mut self, list_len: usize);
    fn navigate_list_down(&mut self, list_len: usize);
    fn select_search_result(&mut self, results: &[SearchResult]);
    fn play_torrent_choice(&mut self, show: Show, torrent: TorrentResult);
    fn cancel_torrent_selection(&mut self);
    fn start_custom_link_input(&mut self);
    fn play_with_custom_link(&mut self, show: Show, link: String);
    fn cancel_custom_link_input(&mut self);
    fn start_drop_confirmation(&mut self);
    fn confirm_drop_show(&mut self, show: Show);
    fn cancel_drop_confirmation(&mut self);
    fn dismiss_error(&mut self);
}

impl Actions for App {
    fn spawn_load_anime_data(&self, tx: mpsc::Sender<UiEvent>, repaint: bool) -> JoinHandle<()> {
        let client = self.client.clone();
        tokio::spawn(async move {
            let msg = match client.get_new_shows().await {
                Ok(shows) => {
                    if repaint {
                        UiEvent::LoadResult(Ok(shows))
                    } else {
                        UiEvent::DataUpdated(Ok(shows))
                    }
                }
                Err(e) => UiEvent::LoadResult(Err(e.to_string())),
            };
            let _ = tx.send(msg);
        })
    }

    fn previous_item(&mut self) {
        if !self.can_interact_with_list() {
            return;
        }
        self.navigate_list_up(self.items.len());
    }

    fn next_item(&mut self) {
        if !self.can_interact_with_list() {
            return;
        }
        self.navigate_list_down(self.items.len());
    }

    fn previous_row(&mut self) {
        if self.grid_columns == 1 {
            return self.previous_item();
        }
        let selected = self.list_state.selected().unwrap_or(0);
        if self.can_interact_with_list() && selected >= self.grid_columns {
            self.list_state.select(Some(selected - self.grid_columns));
        }
    }

    fn next_row(&mut self) {
        if self.grid_columns == 1 {
            return self.next_item();
        }
        let selected = self.list_state.selected().unwrap_or(0);
        let last = self.items.len().saturating_sub(1);
        if self.can_interact_with_list() && selected / self.grid_columns < last / self.grid_columns
        {
            self.list_state
                .select(Some((selected + self.grid_columns).min(last)));
        }
    }

    fn can_interact_with_list(&self) -> bool {
        !self.items.is_empty() && matches!(self.state, AppState::Loaded)
    }

    fn quit(&mut self) {
        // Playback cleans up first and then quits. A second press quits at once.
        match &self.playback_stop {
            Some(stop) if !stop.is_cancelled() => stop.cancel(),
            _ => self.running = false,
        }
    }

    fn increase_watch_count(&mut self) {
        let Some(selected) = self.list_state.selected() else {
            return;
        };
        let Some(show) = self.items.get(selected).cloned() else {
            return;
        };
        let tc = self.client.clone();
        let tx = self.event_ch.0.clone();
        tokio::spawn(async move {
            let _ = tx.send(UiEvent::SetStatus(StatusKind::UpdatingList));
            match tc
                .update_show_progress(show.entry_id, show.progress + 1)
                .await
            {
                Ok(_) => {
                    let _ = tx.send(UiEvent::ProgressUpdated(Some(AppState::Loaded)));
                }
                Err(e) => {
                    let _ = tx.send(UiEvent::Error(format!(
                        "Error updating {}'s progress: {}",
                        show.title, e
                    )));
                }
            }
        });
    }
    fn play_selected(&mut self) {
        if !self.can_interact_with_list() {
            return;
        }

        let Some(selected) = self.list_state.selected() else {
            return;
        };
        let Some(show) = self.items.get(selected).cloned() else {
            return;
        };

        self.previous_main_selection = Some(selected);
        self.state = AppState::Status(StatusKind::FindingEpisode);
        let tx = self.event_ch.0.clone();

        tokio::spawn(async move {
            let msg = match torrent::search_torrents(&show).await {
                Ok(results) => UiEvent::LoadTorrentResults(Ok((show, results))),
                Err(e) => {
                    UiEvent::LoadTorrentResults(Err(format!("Failed to find torrent: {}", e)))
                }
            };
            let _ = tx.send(msg);
        });
    }

    fn play_torrent_choice(&mut self, show: Show, torrent: TorrentResult) {
        self.state = AppState::Status(StatusKind::PlayingEpisode);
        let tx = self.event_ch.0.clone();
        let on_tv = self.on_tv;
        let stop = CancellationToken::new();
        self.playback_stop = Some(stop.clone());

        tokio::spawn(async move {
            let _ = tx.send(UiEvent::SetStatus(StatusKind::PlayingEpisode));
            match player::play_torrent_with_mpv(&show, &torrent.link, tx.clone(), on_tv, stop).await
            {
                Ok(_) => {
                    let _ = tx.send(UiEvent::PlaybackDone);
                }
                Err(e) => {
                    let _ = tx.send(UiEvent::PlaybackFailed(format!("Playback failed: {}", e)));
                }
            }
        });
    }

    fn cancel_torrent_selection(&mut self) {
        self.restore_main_selection();
        self.state = AppState::Loaded;
    }

    fn start_custom_link_input(&mut self) {
        if !self.can_interact_with_list() {
            return;
        }
        let Some(selected) = self.list_state.selected() else {
            return;
        };
        let Some(show) = self.items.get(selected).cloned() else {
            return;
        };
        self.previous_main_selection = Some(selected);
        self.state = AppState::CustomLinkInput(show, String::new());
    }

    fn play_with_custom_link(&mut self, show: Show, link: String) {
        self.state = AppState::Status(StatusKind::PlayingEpisode);
        let tx = self.event_ch.0.clone();
        let on_tv = self.on_tv;
        let stop = CancellationToken::new();
        self.playback_stop = Some(stop.clone());

        tokio::spawn(async move {
            let _ = tx.send(UiEvent::SetStatus(StatusKind::PlayingEpisode));
            match player::play_torrent_with_mpv(&show, &link, tx.clone(), on_tv, stop).await {
                Ok(_) => {
                    let _ = tx.send(UiEvent::PlaybackDone);
                }
                Err(e) => {
                    let _ = tx.send(UiEvent::PlaybackFailed(format!("Playback failed: {}", e)));
                }
            }
        });
    }

    fn cancel_custom_link_input(&mut self) {
        self.restore_main_selection();
        self.state = AppState::Loaded;
    }

    fn start_drop_confirmation(&mut self) {
        if !self.can_interact_with_list() {
            return;
        }
        let Some(selected) = self.list_state.selected() else {
            return;
        };
        let Some(show) = self.items.get(selected).cloned() else {
            return;
        };
        self.previous_main_selection = Some(selected);
        self.state = AppState::ConfirmDrop(show);
    }

    fn confirm_drop_show(&mut self, show: Show) {
        self.state = AppState::Status(StatusKind::UpdatingList);
        let client = self.client.clone();
        let tx = self.event_ch.0.clone();

        tokio::spawn(async move {
            match client.drop_show(show.entry_id).await {
                Ok(_) => {
                    let _ = tx.send(UiEvent::ProgressUpdated(None));
                }
                Err(e) => {
                    let _ = tx.send(UiEvent::Error(format!(
                        "Error dropping {}: {}",
                        show.title, e
                    )));
                }
            }
        });
    }

    fn cancel_drop_confirmation(&mut self) {
        self.restore_main_selection();
        self.state = AppState::Loaded;
    }

    fn dismiss_error(&mut self) {
        if self.playback_stop.is_some() {
            self.state = AppState::Status(StatusKind::PlayingEpisode);
        } else if self.items.is_empty() {
            // There is no list to go back to, so load it.
            self.state = AppState::Loading;
            self.spawn_load_anime_data(self.event_ch.0.clone(), true);
        } else {
            self.restore_main_selection();
            self.state = AppState::Loaded;
        }
    }

    fn perform_search(&mut self, query: &str) -> JoinHandle<()> {
        let client = self.client.clone();
        let tx = self.event_ch.0.clone();
        let query = query.to_string();
        tokio::spawn(async move {
            let msg = match client.search_shows(query.clone()).await {
                Ok(res) => UiEvent::LoadSearchResult(Ok((query, res))),
                Err(e) => UiEvent::LoadSearchResult(Err(e.to_string())),
            };
            let _ = tx.send(msg);
        })
    }

    fn add_show_to_list(&mut self, show: &SearchResult, _episode: u32) {
        let client = self.client.clone();
        let tx = self.event_ch.0.clone();
        let show = show.clone();

        self.state = AppState::Status(StatusKind::UpdatingList);

        tokio::spawn(async move {
            // TODO: Modify anilist_sdk to allow setting the episode count when adding a show
            // For now, we just add the show with 0 progress
            match client.add_show_to_list(show.id).await {
                Ok(_) => {
                    let _ = tx.send(UiEvent::ProgressUpdated(Some(AppState::Loaded)));
                }
                Err(e) => {
                    let _ = tx.send(UiEvent::Error(format!("Failed to add show: {}", e)));
                }
            }
        });
    }

    fn navigate_list_up(&mut self, list_len: usize) {
        if list_len == 0 {
            return;
        }
        let selected = self.list_state.selected().unwrap_or(0);
        if selected > 0 {
            self.list_state.select(Some(selected - 1));
        } else {
            self.list_state.select(Some(list_len - 1));
        }
    }

    fn navigate_list_down(&mut self, list_len: usize) {
        if list_len == 0 {
            return;
        }
        let selected = self.list_state.selected().unwrap_or(0);
        if selected < list_len - 1 {
            self.list_state.select(Some(selected + 1));
        } else {
            self.list_state.select(Some(0));
        }
    }

    fn select_search_result(&mut self, results: &[SearchResult]) {
        if results.is_empty() {
            return;
        }
        let selected = self.list_state.selected().unwrap_or(0);
        if let Some(show) = results.get(selected) {
            self.state = AppState::AddingEpisodeInput(show.clone(), String::new());
        }
    }
}

// Additional helpers that don't need &mut self
impl App {
    #[allow(dead_code)]
    pub(crate) fn is_valid_episode_input(input: &str) -> bool {
        super::utils::is_valid_episode_input(input)
    }
}
