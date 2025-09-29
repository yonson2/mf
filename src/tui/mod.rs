use crate::{
    config::Config,
    player, torrent,
    tracker::{SearchResult, Show, TrackerClient},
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

fn calculate_wrapped_height(titles: &[&str], available_width: usize) -> u16 {
    titles
        .iter()
        .map(|title| {
            let line = Line::from(vec![Span::raw(*title)]);
            let wrapped_text = wrap_line(&line, available_width);
            wrapped_text.lines.len() as u16
        })
        .sum::<u16>()
}

#[derive(Debug, Clone, Copy)]
pub enum StatusKind {
    FindingEpisode,
    PlayingEpisode,
}

#[derive(Debug, Clone)]
pub enum AppState {
    AddingSearchInput(String),
    AddingSearchResults(String, Vec<SearchResult>), //original query, results
    AddingEpisodeInput(SearchResult, String),       // selected show, current input
    Loading,
    Loaded,
    Status(StatusKind),
    Error(String),
}

#[derive(Debug)]
pub enum UiEvent {
    LoadResult(std::result::Result<Vec<Show>, String>),
    LoadSearchResult(std::result::Result<(String, Vec<SearchResult>), String>),
    DataUpdated(std::result::Result<Vec<Show>, String>),
    SetStatus(StatusKind),
    PlaybackDone,
    ProgressUpdated,
    Error(String),
}

pub struct App {
    running: bool,
    list_state: ListState,
    items: Vec<Show>,
    state: AppState,
    client: TrackerClient,
    event_ch: (mpsc::Sender<UiEvent>, mpsc::Receiver<UiEvent>),
}

impl Default for App {
    fn default() -> Self {
        //NOTE: I'm doing a check_auth in main, I'm gonna try
        // unwrapping here and having a default of a client instead
        // of an `Option<TrackerClient>`
        let cfg = Config::load().unwrap();

        Self {
            running: false,
            list_state: ListState::default(),
            items: vec![],
            state: AppState::Loading,
            event_ch: mpsc::channel::<UiEvent>(),
            client: TrackerClient::new(cfg.anilist_api_key),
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

        // Start loading anime data in background thread
        if matches!(self.state, AppState::Loading) {
            self.spawn_load_anime_data(self.event_ch.0.clone(), true);
        }

        // Main event loop
        while self.running {
            // Process any UI events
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
                    UiEvent::LoadSearchResult(res) => match res {
                        Ok((query, results)) => {
                            if !results.is_empty() {
                                self.list_state.select(Some(0));
                            }
                            self.state = AppState::AddingSearchResults(query, results);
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
                        self.spawn_load_anime_data(self.event_ch.0.clone(), false);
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
        // let _ = loading_handle.join();
        Ok(())
    }

    fn spawn_load_anime_data(
        &self,
        tx: mpsc::Sender<UiEvent>,
        repaint: bool,
    ) -> thread::JoinHandle<()> {
        let client = self.client.clone();
        thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async {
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

        // Calculate content height based on current state
        let height = match &self.state {
            AppState::Loaded => {
                let available_width = content_width.saturating_sub(2) as usize;
                let titles: Vec<String> = self
                    .items
                    .iter()
                    .map(|show| {
                        if show.latest > show.progress {
                            let new_count = show.latest - show.progress;
                            format!(
                                "{} {} - ({} new!)",
                                show.title,
                                show.progress + 1,
                                new_count
                            )
                        } else {
                            format!("{} {}/{}", show.title, show.progress, show.latest)
                        }
                    })
                    .collect();
                let title_refs: Vec<&str> = titles.iter().map(|s| s.as_str()).collect();
                calculate_wrapped_height(&title_refs, available_width)
            }
            AppState::AddingSearchResults(_, results) => {
                let available_width = content_width.saturating_sub(2) as usize;
                let titles: Vec<String> = results
                    .iter()
                    .map(|result| {
                        if let Some(year) = result.year {
                            format!("{} ({})", result.title, year)
                        } else {
                            result.title.clone()
                        }
                    })
                    .collect();
                let title_refs: Vec<&str> = titles.iter().map(|s| s.as_str()).collect();
                calculate_wrapped_height(&title_refs, available_width) + 2 // +2 for borders
            }
            AppState::AddingSearchInput(_) => 3, // 1 for text, 2 for borders
            AppState::AddingEpisodeInput(_, _) => 3, // 1 for text, 2 for borders
            AppState::Loading => 1,
            AppState::Status(_) => 1,
            AppState::Error(_) => 5, // Keep a fixed height to avoid truncating multi-line errors
        };
        let content_height = height.min(main_area.height);

        let horizontal_centered = center_horizontal(main_area, content_width);
        let list_area = center_vertical(horizontal_centered, content_height);

        // Handle different app states
        match &self.state {
            AppState::AddingSearchInput(input) => {
                self.render_search_input(frame, list_area, instruction_area, input);
                return;
            }
            AppState::AddingSearchResults(query, results) => {
                let results_clone = results.clone();
                let query_clone = query.clone();
                self.render_search_results(
                    frame,
                    list_area,
                    instruction_area,
                    &results_clone,
                    &query_clone,
                );
                return;
            }
            AppState::AddingEpisodeInput(show, input) => {
                self.render_episode_input(frame, list_area, instruction_area, show, input);
                return;
            }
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
        match self.state.clone() {
            AppState::AddingSearchInput(input) => {
                self.handle_search_input_keys(key, &input);
            }
            AppState::AddingSearchResults(query, results) => {
                self.handle_search_results_keys(key, &results, &query);
            }
            AppState::AddingEpisodeInput(show, input) => {
                self.handle_episode_input_keys(key, &show, &input);
            }
            _ => {
                if self.handle_quit_keys(key) {
                    self.quit();
                    return;
                }

                match key.code {
                    KeyCode::Up | KeyCode::Char('k') => self.previous_item(),
                    KeyCode::Down | KeyCode::Char('j') => self.next_item(),
                    KeyCode::Enter => self.play_selected(),
                    _ => {}
                }
            }
        }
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

    fn can_interact_with_list(&self) -> bool {
        !self.items.is_empty() && matches!(self.state, AppState::Loaded)
    }

    fn quit(&mut self) {
        self.running = false;
    }

    fn play_selected(&mut self) {
        if !self.can_interact_with_list() {
            return;
        }

        let selected = self.list_state.selected().unwrap_or(0);
        let show = match self.items.get(selected) {
            Some(s) => s.clone(),
            None => return,
        };

        // Switch to status view: finding
        self.state = AppState::Status(StatusKind::FindingEpisode);
        let tx = self.event_ch.0.clone();

        thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async move {
                let torrent_url = match torrent::find_torrent(&show) {
                    Ok(u) => u,
                    Err(e) => {
                        let _ = tx.send(UiEvent::Error(format!("Failed to find torrent: {}", e)));
                        return;
                    }
                };

                let _ = tx.send(UiEvent::SetStatus(StatusKind::PlayingEpisode));
                match player::play_torrent_with_mpv(&show, &torrent_url, tx.clone()).await {
                    Ok(_) => {
                        let _ = tx.send(UiEvent::PlaybackDone);
                    }
                    Err(e) => {
                        let _ = tx.send(UiEvent::Error(format!("Playback failed: {}", e)));
                    }
                }
            })
        });
    }

    fn render_search_input(
        &self,
        frame: &mut Frame,
        list_area: Rect,
        instruction_area: Rect,
        input: &str,
    ) {
        let search_block = Block::default()
            .title(" Search for anime ")
            .title_alignment(Alignment::Center)
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Blue));

        let search_input = Paragraph::new(format!("> {}", input))
            .block(search_block)
            .style(Style::default().fg(Color::White));

        frame.render_widget(search_input, list_area);

        let instructions = Paragraph::new("Type to search • Enter: Search • q/Esc: Quit")
            .style(Style::default().fg(Color::Gray))
            .alignment(Alignment::Center);
        frame.render_widget(instructions, instruction_area);
    }

    fn render_search_results(
        &mut self,
        frame: &mut Frame,
        list_area: Rect,
        instruction_area: Rect,
        results: &[SearchResult],
        query: &str,
    ) {
        let items: Vec<ListItem> = results
            .iter()
            .map(|result| {
                let mut spans = vec![Span::styled(result.title.clone(), Style::default())];
                if let Some(year) = result.year {
                    spans.push(Span::styled(
                        format!(" ({})", year),
                        Style::default().fg(Color::Gray),
                    ));
                }
                ListItem::new(Line::from(spans))
            })
            .collect();

        let list = List::new(items)
            .block(
                Block::default()
                    .title(format!(" Search results for '{}' ", query))
                    .title_alignment(Alignment::Center)
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::Blue)),
            )
            .highlight_style(Style::default().add_modifier(Modifier::BOLD))
            .highlight_symbol("\u{f178}  ")
            .style(Style::default().fg(Color::White));

        frame.render_stateful_widget(list, list_area, &mut self.list_state);

        let instructions = Paragraph::new("\u{f176} / \u{f175} or k / j: Navigate • Enter: Select • Backspace: Back • q/Esc: Quit")
            .style(Style::default().fg(Color::Gray))
            .alignment(Alignment::Center);
        frame.render_widget(instructions, instruction_area);
    }

    fn render_episode_input(
        &self,
        frame: &mut Frame,
        list_area: Rect,
        instruction_area: Rect,
        show: &SearchResult,
        input: &str,
    ) {
        let is_valid = Self::is_valid_episode_input(input);
        let border_color = if is_valid { Color::Blue } else { Color::Red };

        let episode_block = Block::default()
            .title(format!(" Current episode for '{}' ", show.title))
            .title_alignment(Alignment::Center)
            .borders(Borders::ALL)
            .border_style(Style::default().fg(border_color));

        let episode_input = Paragraph::new(format!("Episode: {}", input))
            .block(episode_block)
            .style(Style::default().fg(Color::White));

        frame.render_widget(episode_input, list_area);

        let instructions = if is_valid {
            "Enter episode number • Enter: Confirm • Backspace: Back • q/Esc: Quit"
        } else {
            "Enter a valid episode number • Backspace: Back • q/Esc: Quit"
        };

        let instruction_widget = Paragraph::new(instructions)
            .style(Style::default().fg(Color::Gray))
            .alignment(Alignment::Center);
        frame.render_widget(instruction_widget, instruction_area);
    }

    fn handle_search_input_keys(&mut self, key: KeyEvent, input: &str) {
        if self.handle_quit_keys(key) {
            self.quit();
            return;
        }

        match key.code {
            KeyCode::Enter => {
                if !input.is_empty() {
                    self.perform_search(input);
                }
            }
            KeyCode::Backspace => {
                let mut new_input = input.to_string();
                new_input.pop();
                self.state = AppState::AddingSearchInput(new_input);
            }
            KeyCode::Char(c) => {
                let mut new_input = input.to_string();
                new_input.push(c);
                self.state = AppState::AddingSearchInput(new_input);
            }
            _ => {}
        }
    }

    fn handle_search_results_keys(&mut self, key: KeyEvent, results: &[SearchResult], query: &str) {
        if self.handle_quit_keys(key) {
            self.quit();
            return;
        }

        match key.code {
            KeyCode::Backspace => {
                self.state = AppState::AddingSearchInput(query.to_string());
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.navigate_list_up(results.len());
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.navigate_list_down(results.len());
            }
            KeyCode::Enter => {
                self.select_search_result(results);
            }
            _ => {}
        }
    }

    fn handle_episode_input_keys(&mut self, key: KeyEvent, show: &SearchResult, input: &str) {
        if self.handle_quit_keys(key) {
            self.quit();
            return;
        }

        match key.code {
            KeyCode::Char('h') | KeyCode::Backspace => {
                if input.is_empty() {
                    // Go back to search results - we need to re-search
                    self.state = AppState::AddingSearchInput(String::new());
                } else {
                    let mut new_input = input.to_string();
                    new_input.pop();
                    self.state = AppState::AddingEpisodeInput(show.clone(), new_input);
                }
            }
            KeyCode::Enter => {
                if let Ok(episode) = input.parse::<u32>() {
                    self.add_show_to_list(show, episode);
                }
            }
            KeyCode::Char(c) if c.is_ascii_digit() => {
                let mut new_input = input.to_string();
                new_input.push(c);
                self.state = AppState::AddingEpisodeInput(show.clone(), new_input);
            }
            _ => {}
        }
    }

    fn perform_search(&mut self, query: &str) -> std::thread::JoinHandle<()> {
        let client = self.client.clone();
        let tx = self.event_ch.0.clone();
        let query = query.to_string();
        thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async {
                let msg = match client.search_shows(query.clone()).await {
                    Ok(res) => UiEvent::LoadSearchResult(Ok((query, res))),
                    Err(e) => UiEvent::LoadSearchResult(Err(e.to_string())),
                };
                let _ = tx.send(msg);
            })
        })
    }

    fn add_show_to_list(&mut self, _show: &SearchResult, _episode: u32) {
        // For now, just transition to loading state to reload the list
        self.state = AppState::Loading;
        self.spawn_load_anime_data(self.event_ch.0.clone(), true);
    }

    // Helper methods for common operations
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

    fn is_valid_episode_input(input: &str) -> bool {
        if input.is_empty() {
            return true;
        }
        input.parse::<u32>().is_ok()
    }

    fn handle_quit_keys(&mut self, key: KeyEvent) -> bool {
        matches!(
            (key.modifiers, key.code),
            (_, KeyCode::Esc | KeyCode::Char('q'))
                | (
                    KeyModifiers::CONTROL,
                    KeyCode::Char('c') | KeyCode::Char('C')
                )
        )
    }
}
