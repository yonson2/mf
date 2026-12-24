use crate::{
    config::Config,
    tracker::{Show, TrackerClient},
};
use color_eyre::Result;
use ratatui::{DefaultTerminal, layout::Rect};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

mod actions;
mod events;
mod grid;
mod input;
mod state;
mod utils;
mod view;

pub use events::UiEvent;
pub use state::{AppState, StatusKind};

use actions::Actions;
use grid::Covers;
use input::{HandleInput, MouseCapture};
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
    /// Set if the terminal can display images.
    covers: Option<Covers>,
    /// Shows in each row of the main screen, 1 if it is a list.
    grid_columns: usize,
    /// The first visible row of the grid.
    grid_offset: usize,
    /// Where the visible shows or results are on the screen, with their indexes.
    click_areas: Vec<(Rect, usize)>,
    /// When the mouse wheel last moved the selection of the main screen.
    last_scroll: Option<Instant>,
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
            covers: None,
            grid_columns: 1,
            grid_offset: 0,
            click_areas: Vec::new(),
            last_scroll: None,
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
        self.covers = Covers::detect();
        let _mouse_capture = MouseCapture::enable()?;

        if matches!(self.state, AppState::Loading) {
            self.spawn_load_anime_data(self.event_ch.0.clone(), true);
        }

        // Images are heavy to write, so only draw changes.
        let mut redraw = true;
        while self.running {
            if let Ok(evt) = self.event_ch.1.try_recv() {
                redraw = true;
                match evt {
                    UiEvent::LoadResult(res) => match res {
                        Ok(shows) => {
                            self.items = shows;
                            self.load_covers();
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
                            self.load_covers();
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

            if let Some(covers) = &mut self.covers {
                redraw |= covers.receive();
            }

            if redraw {
                terminal.draw(|frame| self.render(frame))?;
                redraw = false;
            }

            if ct_event::poll(Duration::from_millis(100))? {
                redraw = self.handle_crossterm_events()?;
            }
        }

        Ok(())
    }
}

impl App {
    pub(super) fn load_covers(&mut self) {
        if let Some(covers) = &mut self.covers {
            covers.load(&self.items);
        }
    }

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
    use crate::torrent::TorrentResult;
    use anilist_sdk::models::MediaStatus;
    use crossterm::event::{
        KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    };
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
            covers: None,
            grid_columns: 1,
            grid_offset: 0,
            click_areas: Vec::new(),
            last_scroll: None,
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
    fn grid_shows_and_navigates_rows_and_columns() {
        let items = (1..=5)
            .map(|i| sample_show(i, &format!("Show {i}")))
            .collect();
        let mut app = test_app(items, Some(0));
        app.covers = Some(Covers::new(ratatui_image::picker::Picker::halfblocks()));

        // Two rows of three.
        let screen = render_to_string(&mut app, 65, 41);
        assert!(screen.contains("Show 5"));
        assert!(screen.contains("Episodes 4 to 5 are out"));
        assert!(screen.contains("Ep 4  2 new!"));
        assert_eq!(app.grid_columns, 3);

        for (key, selected) in [
            (KeyCode::Right, 1),
            (KeyCode::Char('l'), 2),
            (KeyCode::Down, 4), // No show below, so the last one.
            (KeyCode::Down, 4),
            (KeyCode::Char('h'), 3),
            (KeyCode::Up, 0),
            (KeyCode::Up, 0),
        ] {
            app.on_key_event(KeyEvent::new(key, KeyModifiers::NONE));
            assert_eq!(app.list_state.selected(), Some(selected), "{key:?}");
        }

        // One row at a time: it scrolls to the selected show.
        app.list_state.select(Some(4));
        let screen = render_to_string(&mut app, 65, 21);
        assert!(screen.contains("Show 5") && !screen.contains("Show 1"));

        // The key hints fit in a standard terminal.
        let screen = render_to_string(&mut app, 80, 24);
        assert_eq!(app.grid_columns, 4);
        assert!(screen.contains("q: Quit"));

        // Too small for covers.
        let screen = render_to_string(&mut app, 65, 12);
        assert!(screen.contains("Show 1") && screen.contains("Show 5"));
        assert_eq!(app.grid_columns, 1);
    }

    fn mouse(app: &mut App, kind: MouseEventKind, column: u16, row: u16) -> bool {
        app.on_mouse_event(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    }

    fn torrent(title: &str) -> TorrentResult {
        TorrentResult {
            title: title.to_string(),
            link: String::new(),
            seeders: 1,
            downloads: 1,
            trusted: false,
            remake: false,
        }
    }

    #[tokio::test]
    async fn mouse_selects_opens_and_scrolls_the_grid() {
        const CLICK: MouseEventKind = MouseEventKind::Down(MouseButton::Left);
        let items = (1..=7)
            .map(|i| sample_show(i, &format!("Show {i}")))
            .collect();
        let mut app = test_app(items, Some(0));
        app.covers = Some(Covers::new(ratatui_image::picker::Picker::halfblocks()));

        // Two of the three rows are visible.
        let screen = render_to_string(&mut app, 65, 41);
        assert!(screen.contains("1-6 of 7"));

        assert!(!mouse(&mut app, MouseEventKind::Moved, 30, 10));
        assert!(!mouse(&mut app, CLICK, 0, 0));
        assert_eq!(app.list_state.selected(), Some(0));

        // The wheel moves one row, however many events it sends at once.
        assert!(mouse(&mut app, MouseEventKind::ScrollDown, 30, 10));
        assert!(!mouse(&mut app, MouseEventKind::ScrollDown, 30, 10));
        assert_eq!(app.list_state.selected(), Some(3));

        app.list_state.select(Some(6));
        let screen = render_to_string(&mut app, 65, 41);
        assert!(screen.contains("4-7 of 7"));
        app.last_scroll = None;
        assert!(!mouse(&mut app, MouseEventKind::ScrollDown, 30, 10));

        // The first click selects, also in a scrolled grid. The second one opens.
        assert!(mouse(&mut app, CLICK, 30, 10));
        assert_eq!(app.list_state.selected(), Some(4));
        assert!(matches!(app.state, AppState::Loaded));
        assert!(mouse(&mut app, CLICK, 30, 10));
        assert!(matches!(
            app.state,
            AppState::Status(StatusKind::FindingEpisode)
        ));
    }

    #[test]
    fn clicks_hit_wrapped_torrents() {
        let mut app = test_app(vec![sample_show(1, "Frieren")], Some(0));
        let results = vec![torrent(&"long ".repeat(20)), torrent("B"), torrent("C")];
        app.state = AppState::SelectingTorrent(sample_show(1, "Frieren"), results);
        let screen = render_to_string(&mut app, 80, 20);

        for (title, index) in [("B 1 seeders", 1), ("C 1 seeders", 2)] {
            let row = screen.lines().position(|l| l.contains(title)).unwrap();
            assert!(mouse(
                &mut app,
                MouseEventKind::Down(MouseButton::Left),
                20,
                row as u16
            ));
            assert_eq!(app.list_state.selected(), Some(index));
        }
        assert!(!mouse(&mut app, MouseEventKind::ScrollDown, 20, 10));
        assert!(mouse(&mut app, MouseEventKind::ScrollUp, 20, 10));
        assert_eq!(app.list_state.selected(), Some(1));
    }

    #[test]
    fn esc_goes_back_one_step() {
        let mut app = test_app(vec![sample_show(1, "A"), sample_show(2, "B")], Some(1));
        let show = sample_show(2, "B");
        for state in [
            AppState::Error("No torrents".to_string()),
            AppState::SelectingTorrent(show.clone(), vec![torrent("T")]),
            AppState::CustomLinkInput(show, "magnet".to_string()),
        ] {
            app.previous_main_selection = Some(1);
            app.list_state.select(Some(0));
            app.state = state;
            app.on_key_event(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
            assert!(matches!(app.state, AppState::Loaded));
            assert_eq!(app.list_state.selected(), Some(1));
            assert!(app.running);
        }

        // An error during playback doesn't hide that the episode still plays.
        app.playback_stop = Some(CancellationToken::new());
        app.state = AppState::Error("No progress update".to_string());
        app.on_key_event(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(matches!(
            app.state,
            AppState::Status(StatusKind::PlayingEpisode)
        ));

        app.playback_stop = None;
        app.state = AppState::Loaded;
        app.on_key_event(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(!app.running);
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
