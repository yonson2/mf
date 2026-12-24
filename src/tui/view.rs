use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Margin, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, Paragraph, Wrap},
};

use crate::{
    torrent::TorrentResult,
    tracker::{SearchResult, Show},
};

use super::App;
use super::state::{AppState, StatusKind};
use super::utils::{
    calculate_wrapped_height, center_horizontal, center_vertical, is_valid_episode_input,
    list_item_areas, wrap_line,
};

pub trait RenderView {
    fn render(&mut self, frame: &mut Frame);
}

impl RenderView for App {
    fn render(&mut self, frame: &mut Frame) {
        self.click_areas.clear();
        let area = frame.area();

        let main_chunks = ratatui::layout::Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Fill(1), Constraint::Length(1)])
            .split(area);

        let main_area = main_chunks[0];
        let instruction_area = main_chunks[1];

        if matches!(self.state, AppState::Loaded) && self.render_grid(frame, main_area) {
            let instructions = Paragraph::new(
                "\u{f177}/\u{f175}/\u{f176}/\u{f178} or hjkl: Move  Enter: Watch  +: Watched  c: Custom link  d: Drop  q: Quit",
            )
            .style(Style::default().fg(Color::Gray))
            .alignment(Alignment::Center);
            frame.render_widget(instructions, instruction_area);
            return;
        }

        let content_width = 80.min(main_area.width);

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
                calculate_wrapped_height(&title_refs, available_width) + 2
            }
            AppState::AddingSearchInput(_) => 3,
            AppState::AddingEpisodeInput(_, _) => 3,
            AppState::CustomLinkInput(_, _) => 3,
            AppState::ConfirmDrop(show) => {
                let available_width = content_width.saturating_sub(2) as usize;
                let prompt = format!("Drop '{}'?", show.title);
                calculate_wrapped_height(&[prompt.as_str()], available_width).max(1) + 2
            }
            AppState::SelectingTorrent(_, results) => {
                let available_width = content_width.saturating_sub(2) as usize;
                let summaries: Vec<String> = results.iter().map(format_torrent_summary).collect();
                let summary_refs: Vec<&str> = summaries.iter().map(|s| s.as_str()).collect();
                calculate_wrapped_height(&summary_refs, available_width) + 2
            }
            AppState::Loading => 1,
            AppState::Status(_) => 1,
            AppState::Error(_) => 5,
        };
        let content_height = height.min(main_area.height);

        let horizontal_centered = center_horizontal(main_area, content_width);
        let list_area = center_vertical(horizontal_centered, content_height);

        match &self.state {
            AppState::AddingSearchInput(input) => {
                render_search_input(frame, list_area, instruction_area, input);
                return;
            }
            AppState::AddingSearchResults(query, results) => {
                let results_clone = results.clone();
                let query_clone = query.clone();
                self.click_areas = render_search_results(
                    &mut self.list_state,
                    frame,
                    list_area,
                    instruction_area,
                    &results_clone,
                    &query_clone,
                );
                return;
            }
            AppState::AddingEpisodeInput(show, input) => {
                render_episode_input(frame, list_area, instruction_area, show, input);
                return;
            }
            AppState::CustomLinkInput(show, input) => {
                render_custom_link_input(frame, list_area, instruction_area, show, input);
                return;
            }
            AppState::ConfirmDrop(show) => {
                render_drop_confirmation(frame, list_area, instruction_area, show);
                return;
            }
            AppState::SelectingTorrent(show, results) => {
                let show_clone = show.clone();
                let results_clone = results.clone();
                self.click_areas = render_torrent_selection(
                    &mut self.list_state,
                    frame,
                    list_area,
                    instruction_area,
                    &show_clone,
                    &results_clone,
                );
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
                    StatusKind::UpdatingList => ("Updating list...", Color::LightBlue),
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

                let instructions = Paragraph::new("Enter/Esc: Back • q: Quit")
                    .style(Style::default().fg(Color::Gray))
                    .alignment(Alignment::Center);
                frame.render_widget(instructions, instruction_area);
                return;
            }
            AppState::Loaded => {}
        }

        let available_width = list_area.width.saturating_sub(2) as usize;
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

        let heights: Vec<u16> = items.iter().map(|item| item.height() as u16).collect();
        let list = List::new(items)
            .block(Block::default().borders(Borders::NONE))
            .highlight_style(Style::default().add_modifier(Modifier::BOLD))
            .highlight_symbol("\u{f178}  ")
            .style(Style::default().fg(Color::White));

        frame.render_stateful_widget(list, list_area, &mut self.list_state);
        self.click_areas = list_item_areas(list_area, &heights, self.list_state.offset());

        let instructions = Paragraph::new(
            "\u{f176}/\u{f175} or k/j: Move  Enter: Watch  +: Watched  c: Custom link  d: Drop  q: Quit",
        )
        .style(Style::default().fg(Color::Gray))
        .alignment(Alignment::Center);

        frame.render_widget(instructions, instruction_area);
    }
}

fn render_search_input(frame: &mut Frame, list_area: Rect, instruction_area: Rect, input: &str) {
    let search_block = Block::default()
        .title(" Search for anime ")
        .title_alignment(Alignment::Center)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Blue));

    let search_input = Paragraph::new(format!("> {}", input))
        .block(search_block)
        .style(Style::default().fg(Color::White));

    frame.render_widget(search_input, list_area);

    let instructions = Paragraph::new("Type to search • Enter: Search • Esc: Quit")
        .style(Style::default().fg(Color::Gray))
        .alignment(Alignment::Center);
    frame.render_widget(instructions, instruction_area);
}

fn render_search_results(
    list_state: &mut ratatui::widgets::ListState,
    frame: &mut Frame,
    list_area: Rect,
    instruction_area: Rect,
    results: &[SearchResult],
    query: &str,
) -> Vec<(Rect, usize)> {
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

    let heights: Vec<u16> = items.iter().map(|item| item.height() as u16).collect();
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

    frame.render_stateful_widget(list, list_area, list_state);

    let instructions = Paragraph::new(
        "\u{f176} / \u{f175} or k / j: Navigate • Enter: Select • Esc: Back • q: Quit",
    )
    .style(Style::default().fg(Color::Gray))
    .alignment(Alignment::Center);
    frame.render_widget(instructions, instruction_area);

    let inner = list_area.inner(Margin::new(1, 1));
    list_item_areas(inner, &heights, list_state.offset())
}

fn render_torrent_selection(
    list_state: &mut ratatui::widgets::ListState,
    frame: &mut Frame,
    list_area: Rect,
    instruction_area: Rect,
    show: &Show,
    results: &[TorrentResult],
) -> Vec<(Rect, usize)> {
    let available_width = list_area.width.saturating_sub(2) as usize;
    let items: Vec<ListItem> = results
        .iter()
        .map(|result| {
            let mut spans = Vec::new();
            if result.trusted {
                spans.push(Span::styled(
                    "[Trusted] ",
                    Style::default()
                        .fg(Color::Green)
                        .add_modifier(Modifier::BOLD),
                ));
            }
            if result.remake {
                spans.push(Span::styled(
                    "[Remake] ",
                    Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
                ));
            }

            spans.push(Span::styled(result.title.clone(), Style::default()));
            spans.push(Span::raw("  "));
            spans.push(Span::styled(
                format!("{} seeders", result.seeders),
                Style::default().fg(Color::Yellow),
            ));
            spans.push(Span::raw("  "));
            spans.push(Span::styled(
                format!("{} downloads", result.downloads),
                Style::default().fg(Color::Gray),
            ));

            let line = Line::from(spans);
            let wrapped_text = wrap_line(&line, available_width);
            ListItem::new(wrapped_text)
        })
        .collect();

    let heights: Vec<u16> = items.iter().map(|item| item.height() as u16).collect();
    let list = List::new(items)
        .block(
            Block::default()
                .title(format!(" Torrents for '{}' ", show.title))
                .title_alignment(Alignment::Center)
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Blue)),
        )
        .highlight_style(Style::default().add_modifier(Modifier::BOLD))
        .highlight_symbol("\u{f178}  ")
        .style(Style::default().fg(Color::White));

    frame.render_stateful_widget(list, list_area, list_state);

    let instructions = Paragraph::new(
        "\u{f176} / \u{f175} or k / j: Navigate • Enter: Watch • Esc: Back • q: Quit",
    )
    .style(Style::default().fg(Color::Gray))
    .alignment(Alignment::Center);
    frame.render_widget(instructions, instruction_area);

    let inner = list_area.inner(Margin::new(1, 1));
    list_item_areas(inner, &heights, list_state.offset())
}

fn render_episode_input(
    frame: &mut Frame,
    list_area: Rect,
    instruction_area: Rect,
    show: &SearchResult,
    input: &str,
) {
    let is_valid = is_valid_episode_input(input);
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
        "Enter episode number • Enter: Confirm • Esc: Back"
    } else {
        "Enter a valid episode number • Esc: Back"
    };

    let instruction_widget = Paragraph::new(instructions)
        .style(Style::default().fg(Color::Gray))
        .alignment(Alignment::Center);
    frame.render_widget(instruction_widget, instruction_area);
}

fn render_custom_link_input(
    frame: &mut Frame,
    list_area: Rect,
    instruction_area: Rect,
    show: &Show,
    input: &str,
) {
    let link_block = Block::default()
        .title(format!(
            " Torrent/magnet link for '{}' ep {} ",
            show.title,
            show.progress + 1
        ))
        .title_alignment(Alignment::Center)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Blue));

    let link_input = Paragraph::new(format!("> {}", input))
        .block(link_block)
        .style(Style::default().fg(Color::White));

    frame.render_widget(link_input, list_area);

    let instructions = Paragraph::new("Paste torrent/magnet link • Enter: Play • Esc: Back")
        .style(Style::default().fg(Color::Gray))
        .alignment(Alignment::Center);
    frame.render_widget(instructions, instruction_area);
}

fn render_drop_confirmation(
    frame: &mut Frame,
    list_area: Rect,
    instruction_area: Rect,
    show: &Show,
) {
    let prompt_line = Line::from(vec![
        Span::raw("Drop '"),
        Span::styled(
            show.title.clone(),
            Style::default().add_modifier(Modifier::BOLD),
        ),
        Span::raw("'?"),
    ]);

    let confirm_block = Block::default()
        .title(" Drop series ")
        .title_alignment(Alignment::Center)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Red));

    let confirm_msg = Paragraph::new(prompt_line)
        .block(confirm_block)
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true })
        .style(Style::default().fg(Color::White));

    frame.render_widget(confirm_msg, list_area);

    let instructions = Paragraph::new("y / Enter: Drop • n / Esc: Cancel")
        .style(Style::default().fg(Color::Gray))
        .alignment(Alignment::Center);
    frame.render_widget(instructions, instruction_area);
}

fn format_torrent_summary(result: &TorrentResult) -> String {
    let mut sections = Vec::new();
    if result.trusted {
        sections.push("Trusted".to_string());
    }
    if result.remake {
        sections.push("Remake".to_string());
    }
    sections.push(result.title.clone());
    sections.push(format!("{} seeders", result.seeders));
    sections.push(format!("{} downloads", result.downloads));
    sections.join(" ")
}
