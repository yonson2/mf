use color_eyre::Result;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style, Stylize},
    text::{Line, Text},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph},
};

fn main() -> color_eyre::Result<()> {
    color_eyre::install()?;
    let terminal = ratatui::init();
    let result = App::new().run(terminal);
    ratatui::restore();
    result
}

#[derive(Debug)]
pub struct App {
    running: bool,
    list_state: ListState,
    items: Vec<String>,
}

impl Default for App {
    fn default() -> Self {
        let mut list_state = ListState::default();
        list_state.select(Some(0));
        Self {
            running: false,
            list_state,
            items: vec![
                "Your Name".to_string(),
                "Spirited Away".to_string(),
                "Attack on Titan".to_string(),
                "Demon Slayer".to_string(),
                "One Piece".to_string(),
                "Princess Mononoke".to_string(),
                "Cowboy Bebop".to_string(),
                "My Hero Academia".to_string(),
                "Sailor Moon".to_string(),
                "Hunter x Hunter".to_string(),
            ],
        }
    }
}

impl App {
    pub fn new() -> Self {
        Self::default()
    }

    /// Run the application's main loop.
    pub fn run(mut self, mut terminal: DefaultTerminal) -> Result<()> {
        self.running = true;
        while self.running {
            terminal.draw(|frame| self.render(frame))?;
            self.handle_crossterm_events()?;
        }
        Ok(())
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

        // Determine layout based on terminal width
        // If width >= 80, use side-by-side layout
        // If width >= 40, use vertical layout
        // Otherwise, show only list
        let (list_area, image_area) = if area.width >= 80 {
            // Side-by-side layout: image on left, list on right
            let chunks = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
                .split(main_area);
            (chunks[1], Some(chunks[0]))
        } else if area.width >= 40 {
            // Vertical layout: image on top, list on bottom
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
                .split(main_area);
            (chunks[1], Some(chunks[0]))
        } else {
            // Just list, no image
            (main_area, None)
        };

        // Create list items
        let items: Vec<ListItem> = self
            .items
            .iter()
            .map(|item| {
                ListItem::new(Text::from(item.clone())).style(Style::default().fg(Color::White))
            })
            .collect();

        // Create the list
        let list = List::new(items)
            .block(
                Block::default()
                    .title(" Anime List ")
                    .title_alignment(Alignment::Center)
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::Magenta)),
            )
            .highlight_style(
                Style::default()
                    .bg(Color::Magenta)
                    .fg(Color::Black)
                    .add_modifier(Modifier::BOLD),
            )
            .highlight_symbol("▶ ")
            .style(Style::default().fg(Color::White));

        frame.render_stateful_widget(list, list_area, &mut self.list_state);

        // Render image placeholder if there's space
        if let Some(img_area) = image_area {
            let selected_item = self
                .list_state
                .selected()
                .and_then(|i| self.items.get(i))
                .cloned()
                .unwrap_or("Nothing selected".to_string());

            let image_placeholder = Paragraph::new(format!("Image for:\n{}", selected_item))
                .block(
                    Block::default()
                        .title(" Preview ")
                        .title_alignment(Alignment::Center)
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(Color::Cyan)),
                )
                .alignment(Alignment::Center)
                .style(Style::default().fg(Color::Gray));

            frame.render_widget(image_placeholder, img_area);
        }

        // Instructions at the bottom
        let instructions = Paragraph::new("↑/↓: Navigate • q/Esc: Quit")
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
}
