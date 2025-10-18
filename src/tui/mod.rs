use crate::{
    config::Config,
    tracker::{Show, TrackerClient},
};
use color_eyre::Result;
use ratatui::DefaultTerminal;
use std::sync::mpsc;
use std::time::Duration;

mod actions;
mod events;
mod input;
mod state;
mod utils;
mod view;

pub use events::UiEvent;
pub use state::{AppState, StatusKind};

use actions::Actions;
use input::HandleInput;
use view::RenderView;

use crossterm::event as ct_event;

pub struct App {
    running: bool,
    list_state: ratatui::widgets::ListState,
    items: Vec<Show>,
    state: AppState,
    client: TrackerClient,
    event_ch: (mpsc::Sender<UiEvent>, mpsc::Receiver<UiEvent>),
    previous_main_selection: Option<usize>,
}

impl Default for App {
    fn default() -> Self {
        //NOTE: safe to do because of the `check_auth` call in main
        let cfg = Config::load().unwrap();

        Self {
            running: false,
            list_state: ratatui::widgets::ListState::default(),
            items: vec![],
            state: AppState::Loading,
            event_ch: mpsc::channel::<UiEvent>(),
            client: TrackerClient::new(cfg.anilist_api_key),
            previous_main_selection: None,
        }
    }
}

impl App {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn new_with_state(state: AppState) -> Self {
        Self {
            state,
            ..Default::default()
        }
    }

    pub async fn run(mut self, mut terminal: DefaultTerminal) -> Result<()> {
        self.running = true;

        if matches!(self.state, AppState::Loading) {
            self.spawn_load_anime_data(self.event_ch.0.clone(), true);
        }

        while self.running {
            if let Ok(evt) = self.event_ch.1.try_recv() {
                match evt {
                    UiEvent::LoadResult(res) => match res {
                        Ok(shows) => {
                            self.items = shows;
                            self.state = AppState::Loaded;
                            if !self.items.is_empty() {
                                self.list_state.select(Some(0));
                            }
                        }
                        Err(e) => self.state = AppState::Error(e),
                    },
                    UiEvent::DataUpdated(res) => match res {
                        Ok(shows) => {
                            self.items = shows;
                        }
                        Err(e) => self.state = AppState::Error(e),
                    },
                    UiEvent::LoadSearchResult(res) => match res {
                        Ok((query, results)) => {
                            if !results.is_empty() {
                                self.list_state.select(Some(0));
                            }
                            self.state = AppState::AddingSearchResults(query, results);
                        }
                        Err(e) => self.state = AppState::Error(e),
                    },
                    UiEvent::SetStatus(st) => self.state = AppState::Status(st),
                    UiEvent::LoadTorrentResults(res) => match res {
                        Ok((show, results)) => {
                            if results.is_empty() {
                                self.restore_main_selection();
                                self.state = AppState::Error(format!(
                                    "No torrents found for {}",
                                    show.title
                                ));
                            } else {
                                if self.previous_main_selection.is_none() {
                                    self.previous_main_selection = self.list_state.selected();
                                }
                                self.list_state.select(Some(0));
                                self.state = AppState::SelectingTorrent(show, results);
                            }
                        }
                        Err(e) => {
                            self.restore_main_selection();
                            self.state = AppState::Error(e);
                        }
                    },
                    UiEvent::PlaybackDone => {
                        self.restore_main_selection();
                        self.state = AppState::Loaded;
                    }
                    UiEvent::ProgressUpdated(new_state) => {
                        if let Some(state) = new_state {
                            self.state = state
                        }
                        self.spawn_load_anime_data(self.event_ch.0.clone(), false);
                    }
                    UiEvent::Error(e) => {
                        self.restore_main_selection();
                        self.state = AppState::Error(e);
                    }
                }
            }

            terminal.draw(|frame| self.render(frame))?;

            if ct_event::poll(Duration::from_millis(100))? {
                self.handle_crossterm_events()?;
            }
        }

        Ok(())
    }
}

impl App {
    pub(super) fn restore_main_selection(&mut self) {
        if let Some(index) = self.previous_main_selection.take() {
            self.list_state.select(Some(index));
        }
    }
}
