use crate::{
    config::Config,
    tracker::{Show, TrackerClient},
};
use color_eyre::Result;
use ratatui::DefaultTerminal;
use std::sync::mpsc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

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
    on_tv: bool,
    /// Set while an episode is playing. Cancelling it stops the playback.
    playback_stop: Option<CancellationToken>,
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
            on_tv: false,
            playback_stop: None,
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

    pub fn with_tv(mut self, on_tv: bool) -> Self {
        self.on_tv = on_tv;
        self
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
                            if matches!(
                                self.state,
                                AppState::Loaded | AppState::Status(StatusKind::UpdatingList)
                            ) {
                                self.clamp_main_selection();
                                self.state = AppState::Loaded;
                            }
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
                        self.finish_playback();
                        self.restore_main_selection();
                        self.state = AppState::Loaded;
                    }
                    UiEvent::PlaybackFailed(e) => {
                        self.finish_playback();
                        self.restore_main_selection();
                        self.state = AppState::Error(e);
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
    /// Quits now if the user asked to quit during the playback that just ended.
    fn finish_playback(&mut self) {
        if self
            .playback_stop
            .take()
            .is_some_and(|stop| stop.is_cancelled())
        {
            self.running = false;
        }
    }

    pub(super) fn restore_main_selection(&mut self) {
        if let Some(index) = self.previous_main_selection.take() {
            if self.items.is_empty() {
                self.list_state.select(None);
            } else {
                self.list_state
                    .select(Some(index.min(self.items.len() - 1)));
            }
        }
    }

    fn clamp_main_selection(&mut self) {
        let index = self
            .previous_main_selection
            .take()
            .or_else(|| self.list_state.selected());
        if self.items.is_empty() {
            self.list_state.select(None);
        } else {
            let clamped = index.unwrap_or(0).min(self.items.len() - 1);
            self.list_state.select(Some(clamped));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anilist_sdk::models::MediaStatus;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::{Terminal, backend::TestBackend};

    fn sample_show(entry_id: i32, title: &str) -> Show {
        Show {
            title: title.to_string(),
            alt_titles: Vec::new(),
            media_id: entry_id * 10,
            entry_id,
            progress: 3,
            latest: 5,
            status: MediaStatus::Releasing,
            cover_url: None,
            cover_color: None,
        }
    }

    fn test_app(items: Vec<Show>, selected: Option<usize>) -> App {
        let mut list_state = ratatui::widgets::ListState::default();
        list_state.select(selected);
        App {
            running: true,
            list_state,
            items,
            state: AppState::Loaded,
            event_ch: mpsc::channel::<UiEvent>(),
            client: TrackerClient::new(String::new()),
            previous_main_selection: None,
            on_tv: false,
            playback_stop: None,
        }
    }

    fn render_to_string(app: &mut App, width: u16, height: u16) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        let buf = terminal.backend().buffer();
        (0..height)
            .map(|y| (0..width).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn drop_key_opens_confirmation_and_cancel_restores_selection() {
        let mut app = test_app(
            vec![sample_show(1, "Frieren"), sample_show(2, "Dandadan")],
            Some(1),
        );

        app.on_key_event(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE));
        assert!(matches!(
            &app.state,
            AppState::ConfirmDrop(show) if show.entry_id == 2 && show.title == "Dandadan"
        ));
        assert!(app.running);

        // Esc cancels instead of quitting
        app.on_key_event(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(matches!(app.state, AppState::Loaded));
        assert!(app.running);
        assert_eq!(app.list_state.selected(), Some(1));

        // n also cancels without quitting
        app.on_key_event(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE));
        app.on_key_event(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));
        assert!(matches!(app.state, AppState::Loaded));
        assert!(app.running);
        assert_eq!(app.list_state.selected(), Some(1));
    }

    #[test]
    fn drop_key_ignored_when_list_empty() {
        let mut app = test_app(vec![], None);
        app.on_key_event(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE));
        assert!(matches!(app.state, AppState::Loaded));
    }

    #[test]
    fn clamp_main_selection_handles_shrinking_and_empty_list() {
        let mut app = test_app(vec![sample_show(1, "A"), sample_show(2, "B")], Some(1));
        app.previous_main_selection = Some(1);
        app.items.pop();
        app.clamp_main_selection();
        assert_eq!(app.list_state.selected(), Some(0));

        app.items.clear();
        app.clamp_main_selection();
        assert_eq!(app.list_state.selected(), None);
    }

    #[test]
    fn renders_drop_confirmation_dialog_cleanly() {
        let mut app = test_app(vec![sample_show(1, "Frieren")], Some(0));
        let main_screen = render_to_string(&mut app, 80, 12);
        assert!(main_screen.contains("d: Drop"));

        app.on_key_event(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE));
        let confirm_screen = render_to_string(&mut app, 80, 12);
        assert!(confirm_screen.contains("Drop series"));
        assert!(confirm_screen.contains("Drop 'Frieren'?"));
        assert!(confirm_screen.contains("y / Enter: Drop • n / Esc: Cancel"));

        // Long title wraps cleanly without clipping
        let long_title = "I Was Reincarnated as the 7th Prince so I Can Take My Time Perfecting My Magical Ability Season 2";
        app.state = AppState::ConfirmDrop(sample_show(2, long_title));
        let long_screen = render_to_string(&mut app, 80, 12);
        assert!(long_screen.contains("Drop 'I Was Reincarnated"));
        assert!(long_screen.contains("Season 2'?"));
    }
}
