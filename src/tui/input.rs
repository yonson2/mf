use color_eyre::Result;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::{
    torrent::TorrentResult,
    tracker::{SearchResult, Show},
};

use super::App;
use super::actions::Actions;
use super::state::AppState;

pub trait HandleInput {
    fn handle_crossterm_events(&mut self) -> Result<()>;
    fn on_key_event(&mut self, key: KeyEvent);
}

impl HandleInput for App {
    fn handle_crossterm_events(&mut self) -> Result<()> {
        match event::read()? {
            Event::Key(key) if key.kind == KeyEventKind::Press => self.on_key_event(key),
            Event::Mouse(_) => {}
            Event::Resize(_, _) => {
                if let Some(covers) = &mut self.covers {
                    covers.update_font_size();
                    self.load_covers();
                }
            }
            _ => {}
        }
        Ok(())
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
            _ => {
                if handle_quit_keys(key) {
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
    matches!(
        (key.modifiers, key.code),
        (_, KeyCode::Esc | KeyCode::Char('q'))
            | (
                KeyModifiers::CONTROL,
                KeyCode::Char('c') | KeyCode::Char('C')
            )
    )
}

/// Quit keys for text input modes - excludes 'q' so it can be typed
fn handle_input_quit_keys(key: KeyEvent) -> bool {
    matches!(
        (key.modifiers, key.code),
        (_, KeyCode::Esc)
            | (
                KeyModifiers::CONTROL,
                KeyCode::Char('c') | KeyCode::Char('C')
            )
    )
}

fn handle_search_input_keys(app: &mut App, key: KeyEvent, input: &str) {
    if handle_input_quit_keys(key) {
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
        KeyCode::Backspace => {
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
        KeyCode::Backspace | KeyCode::Char('h') => {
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
}
