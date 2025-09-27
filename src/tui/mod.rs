use crate::{
    config::Config,
    player, torrent,
    tracker::{Show, TrackerClient},
};
use color_eyre::Result;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Alignment, Constraint, Direction, Flex, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph},
};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

fn center_horizontal(area: Rect, width: u16) -> Rect {
    let [area] = Layout::horizontal([Constraint::Length(width)])
        .flex(Flex::Center)
        .areas(area);
    area
}

fn center_vertical(area: Rect, height: u16) -> Rect {
    let [area] = Layout::vertical([Constraint::Length(height)])
        .flex(Flex::Center)
        .areas(area);
    area
}

fn wrap_line(line: &Line, max_width: usize) -> Text<'static> {
    if max_width == 0 {
        // Clone the line to make it owned
        let owned_line = Line::from(
            line.spans
                .iter()
                .map(|span| Span::styled(span.content.to_string(), span.style))
                .collect::<Vec<_>>(),
        );
        return Text::from(vec![owned_line]);
    }

    let mut lines = Vec::new();
    let mut current_line_spans = Vec::new();
    let mut current_line_len = 0;

    for span in &line.spans {
        let span_text = span.content.as_ref();
        let words: Vec<&str> = span_text.split_whitespace().collect();

        for (i, word) in words.iter().enumerate() {
            let word_len = word.chars().count();
            let needs_space = i > 0 || current_line_len > 0;
            let space_len = if needs_space { 1 } else { 0 };

            // If adding this word would exceed the line length
            if current_line_len + word_len + space_len > max_width && current_line_len > 0 {
                // Finish current line
                lines.push(Line::from(current_line_spans.clone()));
                current_line_spans.clear();
                current_line_len = 0;
            }

            // Add space if needed
            if current_line_len > 0 {
                current_line_spans.push(Span::raw(" "));
                current_line_len += 1;
            }

            // Add the word with the same style as the original span
            current_line_spans.push(Span::styled(word.to_string(), span.style));
            current_line_len += word_len;
        }
    }

    // Add the final line if it has content
    if !current_line_spans.is_empty() {
        lines.push(Line::from(current_line_spans));
    }

    Text::from(lines)
}

#[derive(Debug, Clone, Copy)]
pub enum StatusKind {
    FindingEpisode,
    PlayingEpisode,
}

#[derive(Debug)]
enum AppState {
    Loading,
    Loaded,
    Status(StatusKind),
    Error(String),
}

#[derive(Debug)]
pub enum UiEvent {
    LoadResult(std::result::Result<Vec<Show>, String>),
    DataUpdated(std::result::Result<Vec<Show>, String>),
    SetStatus(StatusKind),
    PlaybackDone,
    ProgressUpdated,
    Error(String),
}

#[derive(Debug)]
pub struct App {
    running: bool,
    list_state: ListState,
    items: Vec<Show>,
    state: AppState,
    event_tx: Option<mpsc::Sender<UiEvent>>,
}

impl Default for App {
    fn default() -> Self {
        Self {
            running: false,
            list_state: ListState::default(),
            items: vec![],
            state: AppState::Loading,
            event_tx: None,
        }
    }
}

impl App {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn run(mut self, mut terminal: DefaultTerminal) -> Result<()> {
        self.running = true;

        // Channel for receiving UI events
        let (tx, rx) = mpsc::channel::<UiEvent>();
        self.event_tx = Some(tx.clone());

        // Start loading anime data in background thread
        let loading_handle = Self::spawn_load_anime_data(tx.clone(), true);

        // Main event loop
        while self.running {
            // Process any UI events
            if let Ok(evt) = rx.try_recv() {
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
                    UiEvent::SetStatus(st) => self.state = AppState::Status(st),
                    UiEvent::PlaybackDone => {
                        self.state = AppState::Loaded;
                    }
                    UiEvent::ProgressUpdated => {
                        self.reload_anime_data();
                    }
                    UiEvent::Error(e) => self.state = AppState::Error(e),
                }
            }

            terminal.draw(|frame| self.render(frame))?;

            // Check for events with timeout to allow for periodic updates
            if crossterm::event::poll(Duration::from_millis(100))? {
                self.handle_crossterm_events()?;
            }
        }

        // Wait for loading task to complete
        let _ = loading_handle.join();
        Ok(())
    }

    async fn load_anime_data() -> anyhow::Result<Vec<Show>> {
        // Load config and create tracker client
        let cfg = Config::load()?;
        let tracker = TrackerClient::new(cfg.anilist_api_key);

        // Get current user's anime list
        let anime_list = tracker
            .client
            .user()
            .get_current_user_anime_list(Some("CURRENT"))
            .await?;

        // Filter for shows with new episodes only
        let mut shows_with_new_episodes = Vec::new();
        for anime in anime_list {
            let show: Show = anime.into();
            if show.latest > show.progress {
                shows_with_new_episodes.push(show);
            }
        }

        Ok(shows_with_new_episodes)
    }

    fn reload_anime_data(&mut self) {
        if let Some(tx) = self.event_tx.clone() {
            Self::spawn_load_anime_data(tx, false);
        }
    }

    fn spawn_load_anime_data(tx: mpsc::Sender<UiEvent>, repaint: bool) -> thread::JoinHandle<()> {
        thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async {
                let msg = match Self::load_anime_data().await {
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
            });
        })
    }

    fn render(&mut self, frame: &mut Frame) {
        let area = frame.area();

        // Reserve space for instructions at bottom
        let main_chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Fill(1),
                Constraint::Length(1), // Instructions
            ])
            .split(area);

        let main_area = main_chunks[0];
        let instruction_area = main_chunks[1];

        // Center content both horizontally and vertically
        let content_width = 80.min(main_area.width);
        let content_height = (self.items.len() as u16 + 5).min(main_area.height);

        let horizontal_centered = center_horizontal(main_area, content_width);
        let list_area = center_vertical(horizontal_centered, content_height);

        // Handle different app states
        match &self.state {
            AppState::Loading => {
                let loading_msg = Paragraph::new("Fetching user data...")
                    .block(Block::default().borders(Borders::NONE))
                    .alignment(Alignment::Center)
                    .style(Style::default().fg(Color::Yellow));
                frame.render_widget(loading_msg, list_area);

                let instructions = Paragraph::new("Loading data... q/Esc: Quit")
                    .style(Style::default().fg(Color::Gray))
                    .alignment(Alignment::Center);
                frame.render_widget(instructions, instruction_area);
                return;
            }
            AppState::Status(kind) => {
                let (text, color) = match kind {
                    StatusKind::FindingEpisode => ("Finding episode...", Color::Blue),
                    StatusKind::PlayingEpisode => ("Playing episode...", Color::Green),
                };
                let msg = Paragraph::new(text)
                    .block(Block::default().borders(Borders::NONE))
                    .alignment(Alignment::Center)
                    .style(Style::default().fg(color));
                frame.render_widget(msg, list_area);

                let instructions = Paragraph::new("Working... q/Esc: Quit")
                    .style(Style::default().fg(Color::Gray))
                    .alignment(Alignment::Center);
                frame.render_widget(instructions, instruction_area);
                return;
            }
            AppState::Error(err) => {
                let error_msg = Paragraph::new(format!("Error: {}", err))
                    .block(
                        Block::default()
                            .title(" Error ")
                            .title_alignment(Alignment::Center)
                            .borders(Borders::ALL)
                            .border_style(Style::default().fg(Color::Red)),
                    )
                    .alignment(Alignment::Center)
                    .style(Style::default().fg(Color::Red));
                frame.render_widget(error_msg, list_area);

                let instructions = Paragraph::new("Error occurred. q/Esc: Quit")
                    .style(Style::default().fg(Color::Gray))
                    .alignment(Alignment::Center);
                frame.render_widget(instructions, instruction_area);
                return;
            }
            AppState::Loaded => {
                // fall through to list rendering
            }
        }

        // Create list items with styled text and wrapping
        let available_width = list_area.width.saturating_sub(2) as usize; // Account for potential borders/padding
        let items: Vec<ListItem> = self
            .items
            .iter()
            .map(|show| {
                let mut spans = vec![Span::styled(show.title.clone(), Style::default())];

                if show.latest > show.progress {
                    let new_count = show.latest - show.progress;
                    spans.push(Span::raw(format!(" {} - (", show.progress + 1)));
                    spans.push(Span::styled(
                        format!("{} new!", new_count),
                        Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
                    ));
                    spans.push(Span::raw(")"));
                }

                let line = Line::from(spans);
                let wrapped_text = wrap_line(&line, available_width);
                ListItem::new(wrapped_text)
            })
            .collect();

        // Create the list
        let list = List::new(items)
            .block(Block::default().borders(Borders::NONE))
            .highlight_style(Style::default().add_modifier(Modifier::BOLD))
            .highlight_symbol("\u{f178}  ")
            .style(Style::default().fg(Color::White));

        frame.render_stateful_widget(list, list_area, &mut self.list_state);

        // Instructions at the bottom
        let instructions =
            Paragraph::new("\u{f176} / \u{f175} or k / j: Navigate  Enter: Play  q/Esc: Quit")
                .style(Style::default().fg(Color::Gray))
                .alignment(Alignment::Center);

        frame.render_widget(instructions, instruction_area);
    }

    /// Reads the crossterm events and updates the state of [`App`].
    ///
    /// If your application needs to perform work in between handling events, you can use the
    /// [`event::poll`] function to check if there are any events available with a timeout.
    fn handle_crossterm_events(&mut self) -> Result<()> {
        match event::read()? {
            // it's important to check KeyEventKind::Press to avoid handling key release events
            Event::Key(key) if key.kind == KeyEventKind::Press => self.on_key_event(key),
            Event::Mouse(_) => {}
            Event::Resize(_, _) => {}
            _ => {}
        }
        Ok(())
    }

    /// Handles the key events and updates the state of [`App`].
    fn on_key_event(&mut self, key: KeyEvent) {
        match (key.modifiers, key.code) {
            (_, KeyCode::Esc | KeyCode::Char('q'))
            | (KeyModifiers::CONTROL, KeyCode::Char('c') | KeyCode::Char('C')) => self.quit(),
            (_, KeyCode::Up | KeyCode::Char('k')) => self.previous_item(),
            (_, KeyCode::Down | KeyCode::Char('j')) => self.next_item(),
            (_, KeyCode::Enter) => self.play_selected(),
            _ => {}
        }
    }

    fn previous_item(&mut self) {
        let selected = self.list_state.selected().unwrap_or(0);
        if selected > 0 {
            self.list_state.select(Some(selected - 1));
        } else {
            self.list_state.select(Some(self.items.len() - 1));
        }
    }

    fn next_item(&mut self) {
        let selected = self.list_state.selected().unwrap_or(0);
        if selected < self.items.len() - 1 {
            self.list_state.select(Some(selected + 1));
        } else {
            self.list_state.select(Some(0));
        }
    }

    fn quit(&mut self) {
        self.running = false;
    }

    fn play_selected(&mut self) {
        if self.items.is_empty() {
            return;
        }
        // Only act when list is visible
        if !matches!(self.state, AppState::Loaded) {
            return;
        }

        let selected = self.list_state.selected().unwrap_or(0);
        let show = match self.items.get(selected) {
            Some(s) => s.clone(),
            None => return,
        };

        // Switch to status view: finding
        self.state = AppState::Status(StatusKind::FindingEpisode);
        let tx = self.event_tx.clone();

        thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async move {
                let torrent_url = match torrent::find_torrent(&show) {
                    Ok(u) => u,
                    Err(e) => {
                        if let Some(tx) = tx.as_ref() {
                            let _ =
                                tx.send(UiEvent::Error(format!("Failed to find torrent: {}", e)));
                        }
                        return;
                    }
                };

                if let Some(tx) = tx.as_ref() {
                    let _ = tx.send(UiEvent::SetStatus(StatusKind::PlayingEpisode));
                }
                match player::play_torrent_with_mpv(&show, &torrent_url, tx.clone()).await {
                    Ok(_) => {
                        if let Some(tx) = tx.as_ref() {
                            let _ = tx.send(UiEvent::PlaybackDone);
                        }
                    }
                    Err(e) => {
                        if let Some(tx) = tx.as_ref() {
                            let _ = tx.send(UiEvent::Error(format!("Playback failed: {}", e)));
                        }
                    }
                }
            })
        });
    }
}
