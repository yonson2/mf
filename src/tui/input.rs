use std::{
    io::stdout,
    time::{Duration, Instant},
};

use color_eyre::Result;
use crossterm::{
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
        KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    },
    execute,
};
use ratatui::layout::Position;

use crate::{
    torrent::TorrentResult,
    tracker::{SearchResult, Show},
};

use super::App;
use super::actions::Actions;
use super::state::AppState;

/// A trackpad sends many scroll events at once, and each one moves a full row of covers.
const SCROLL_INTERVAL: Duration = Duration::from_millis(100);

/// Sends mouse events to the app until it is dropped, also after a panic.
pub struct MouseCapture;

impl MouseCapture {
    pub fn enable() -> Result<Self> {
        execute!(stdout(), EnableMouseCapture)?;
        Ok(Self)
    }
}

impl Drop for MouseCapture {
    fn drop(&mut self) {
        let _ = execute!(stdout(), DisableMouseCapture);
    }
}

pub trait HandleInput {
    /// Returns `true` if the screen needs a redraw.
    fn handle_crossterm_events(&mut self) -> Result<bool>;
    fn on_key_event(&mut self, key: KeyEvent);
    /// Returns `true` if the screen needs a redraw.
    fn on_mouse_event(&mut self, mouse: MouseEvent) -> bool;
}

impl HandleInput for App {
    fn handle_crossterm_events(&mut self) -> Result<bool> {
        match event::read()? {
            Event::Key(key) if key.kind == KeyEventKind::Press => self.on_key_event(key),
            Event::Mouse(mouse) => return Ok(self.on_mouse_event(mouse)),
            Event::Resize(_, _) => {
                if let Some(covers) = &mut self.covers {
                    covers.update_font_size();
                    self.load_covers();
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn on_mouse_event(&mut self, mouse: MouseEvent) -> bool {
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let position = Position::new(mouse.column, mouse.row);
                let clicked = self
                    .click_areas
                    .iter()
                    .find(|(area, _)| area.contains(position));
                let Some(&(_, index)) = clicked else {
                    return false;
                };
                if self.list_state.selected() == Some(index) {
                    self.on_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
                } else {
                    self.list_state.select(Some(index));
                }
                true
            }
            MouseEventKind::ScrollDown => self.scroll(true),
            MouseEventKind::ScrollUp => self.scroll(false),
            _ => false,
        }
    }

    fn on_key_event(&mut self, key: KeyEvent) {
        match self.state.clone() {
            AppState::AddingSearchInput(input) => {
                handle_search_input_keys(self, key, &input);
            }
            AppState::AddingSearchResults(query, results) => {
                handle_search_results_keys(self, key, &results, &query);
            }
            AppState::AddingEpisodeInput(show, input) => {
                handle_episode_input_keys(self, key, &show, &input);
            }
            AppState::SelectingTorrent(show, results) => {
                handle_torrent_selection_keys(self, key, &show, &results);
            }
            AppState::CustomLinkInput(show, input) => {
                handle_custom_link_input_keys(self, key, &show, &input);
            }
            AppState::ConfirmDrop(show) => {
                handle_confirm_drop_keys(self, key, &show);
            }
            AppState::Error(_) => {
                if handle_quit_keys(key) {
                    self.quit();
                } else if matches!(key.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Backspace) {
                    self.dismiss_error();
                }
            }
            _ => {
                if handle_quit_keys(key) || key.code == KeyCode::Esc {
                    self.quit();
                    return;
                }

                match key.code {
                    KeyCode::Up | KeyCode::Char('k') => self.previous_row(),
                    KeyCode::Down | KeyCode::Char('j') => self.next_row(),
                    KeyCode::Left | KeyCode::Char('h') if self.grid_columns > 1 => {
                        self.previous_item()
                    }
                    KeyCode::Right | KeyCode::Char('l') if self.grid_columns > 1 => {
                        self.next_item()
                    }
                    KeyCode::Enter => self.play_selected(),
                    KeyCode::Char('+') => self.increase_watch_count(),
                    KeyCode::Char('c') => self.start_custom_link_input(),
                    KeyCode::Char('d') => self.start_drop_confirmation(),
                    _ => {}
                }
            }
        }
    }
}

fn handle_quit_keys(key: KeyEvent) -> bool {
    key.code == KeyCode::Char('q') || handle_input_quit_keys(key)
}

/// Quit keys for text input modes - excludes 'q' so it can be typed
fn handle_input_quit_keys(key: KeyEvent) -> bool {
    matches!(
        (key.modifiers, key.code),
        (
            KeyModifiers::CONTROL,
            KeyCode::Char('c') | KeyCode::Char('C')
        )
    )
}

fn handle_search_input_keys(app: &mut App, key: KeyEvent, input: &str) {
    if handle_input_quit_keys(key) || key.code == KeyCode::Esc {
        app.quit();
        return;
    }

    match key.code {
        KeyCode::Enter => {
            if !input.is_empty() {
                app.perform_search(input);
            }
        }
        KeyCode::Backspace => {
            let mut new_input = input.to_string();
            new_input.pop();
            app.set_state(AppState::AddingSearchInput(new_input));
        }
        KeyCode::Char(c) => {
            let mut new_input = input.to_string();
            new_input.push(c);
            app.set_state(AppState::AddingSearchInput(new_input));
        }
        _ => {}
    }
}

fn handle_search_results_keys(app: &mut App, key: KeyEvent, results: &[SearchResult], query: &str) {
    if handle_quit_keys(key) {
        app.quit();
        return;
    }

    match key.code {
        KeyCode::Backspace | KeyCode::Esc => {
            app.set_state(AppState::AddingSearchInput(query.to_string()));
        }
        KeyCode::Up | KeyCode::Char('k') => {
            app.navigate_list_up(results.len());
        }
        KeyCode::Down | KeyCode::Char('j') => {
            app.navigate_list_down(results.len());
        }
        KeyCode::Enter => {
            app.select_search_result(results);
        }
        _ => {}
    }
}

fn handle_episode_input_keys(app: &mut App, key: KeyEvent, show: &SearchResult, input: &str) {
    if handle_input_quit_keys(key) {
        app.quit();
        return;
    }

    match key.code {
        KeyCode::Esc => app.set_state(AppState::AddingSearchInput(String::new())),
        KeyCode::Char('h') | KeyCode::Backspace => {
            if input.is_empty() {
                app.set_state(AppState::AddingSearchInput(String::new()));
            } else {
                let mut new_input = input.to_string();
                new_input.pop();
                app.set_state(AppState::AddingEpisodeInput(show.clone(), new_input));
            }
        }
        KeyCode::Enter => {
            if let Ok(episode) = input.parse::<u32>() {
                app.add_show_to_list(show, episode);
            }
        }
        KeyCode::Char(c) if c.is_ascii_digit() => {
            let mut new_input = input.to_string();
            new_input.push(c);
            app.set_state(AppState::AddingEpisodeInput(show.clone(), new_input));
        }
        _ => {}
    }
}

fn handle_torrent_selection_keys(
    app: &mut App,
    key: KeyEvent,
    show: &Show,
    results: &[TorrentResult],
) {
    if handle_quit_keys(key) {
        app.quit();
        return;
    }

    match key.code {
        KeyCode::Backspace | KeyCode::Esc | KeyCode::Char('h') => {
            app.cancel_torrent_selection();
        }
        KeyCode::Up | KeyCode::Char('k') => {
            app.navigate_list_up(results.len());
        }
        KeyCode::Down | KeyCode::Char('j') => {
            app.navigate_list_down(results.len());
        }
        KeyCode::Enter => {
            if results.is_empty() {
                return;
            }
            let selected = app.list_state.selected().unwrap_or(0);
            if let Some(torrent) = results.get(selected) {
                app.play_torrent_choice(show.clone(), torrent.clone());
            }
        }
        _ => {}
    }
}

fn handle_custom_link_input_keys(app: &mut App, key: KeyEvent, show: &Show, input: &str) {
    if handle_input_quit_keys(key) {
        app.quit();
        return;
    }

    match key.code {
        KeyCode::Enter => {
            if !input.is_empty() {
                app.play_with_custom_link(show.clone(), input.to_string());
            }
        }
        KeyCode::Esc => app.cancel_custom_link_input(),
        KeyCode::Backspace => {
            let mut new_input = input.to_string();
            if new_input.pop().is_none() {
                app.cancel_custom_link_input();
            } else {
                app.set_state(AppState::CustomLinkInput(show.clone(), new_input));
            }
        }
        KeyCode::Char(c) => {
            let mut new_input = input.to_string();
            new_input.push(c);
            app.set_state(AppState::CustomLinkInput(show.clone(), new_input));
        }
        _ => {}
    }
}

fn handle_confirm_drop_keys(app: &mut App, key: KeyEvent, show: &Show) {
    if matches!(
        (key.modifiers, key.code),
        (
            KeyModifiers::CONTROL,
            KeyCode::Char('c') | KeyCode::Char('C')
        )
    ) {
        app.quit();
        return;
    }

    match key.code {
        KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
            app.confirm_drop_show(show.clone());
        }
        KeyCode::Char('n')
        | KeyCode::Char('N')
        | KeyCode::Esc
        | KeyCode::Backspace
        | KeyCode::Char('h') => {
            app.cancel_drop_confirmation();
        }
        _ => {}
    }
}

// small helper for state mutation to keep private field encapsulation sensible
impl App {
    fn set_state(&mut self, state: AppState) {
        self.state = state;
    }

    /// Moves the selection by one row, without wrapping around like the keys do.
    fn scroll(&mut self, down: bool) -> bool {
        let (len, columns) = match &self.state {
            AppState::Loaded => (self.items.len(), self.grid_columns),
            AppState::SelectingTorrent(_, results) => (results.len(), 1),
            AppState::AddingSearchResults(_, results) => (results.len(), 1),
            _ => return false,
        };
        let Some(selected) = self.list_state.selected().filter(|_| len > 0) else {
            return false;
        };
        let last = len - 1;
        let target = if !down {
            selected.checked_sub(columns)
        } else if selected / columns < last / columns {
            Some((selected + columns).min(last))
        } else {
            None
        };
        let Some(target) = target else {
            return false;
        };
        if columns > 1 {
            if self
                .last_scroll
                .is_some_and(|t| t.elapsed() < SCROLL_INTERVAL)
            {
                return false;
            }
            self.last_scroll = Some(Instant::now());
        }
        self.list_state.select(Some(target));
        true
    }
}
