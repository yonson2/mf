use color_eyre::Result;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::tracker::SearchResult;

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
            Event::Resize(_, _) => {}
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
            _ => {
                if handle_quit_keys(key) {
                    self.quit();
                    return;
                }

                match key.code {
                    KeyCode::Up | KeyCode::Char('k') => self.previous_item(),
                    KeyCode::Down | KeyCode::Char('j') => self.next_item(),
                    KeyCode::Enter => self.play_selected(),
                    KeyCode::Char('+') => self.increase_watch_count(),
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

fn handle_search_input_keys(app: &mut App, key: KeyEvent, input: &str) {
    if handle_quit_keys(key) {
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
    if handle_quit_keys(key) {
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

// small helper for state mutation to keep private field encapsulation sensible
impl App {
    fn set_state(&mut self, state: AppState) {
        self.state = state;
    }
}
