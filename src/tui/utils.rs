use ratatui::layout::{Constraint, Flex, Layout, Rect};
use ratatui::text::{Line, Span, Text};

pub(crate) fn center_horizontal(area: Rect, width: u16) -> Rect {
    let [area] = Layout::horizontal([Constraint::Length(width)])
        .flex(Flex::Center)
        .areas(area);
    area
}

pub(crate) fn center_vertical(area: Rect, height: u16) -> Rect {
    let [area] = Layout::vertical([Constraint::Length(height)])
        .flex(Flex::Center)
        .areas(area);
    area
}

pub(crate) fn wrap_line(line: &Line, max_width: usize) -> Text<'static> {
    if max_width == 0 {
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

            if current_line_len + word_len + space_len > max_width && current_line_len > 0 {
                lines.push(Line::from(current_line_spans.clone()));
                current_line_spans.clear();
                current_line_len = 0;
            }

            if current_line_len > 0 {
                current_line_spans.push(Span::raw(" "));
                current_line_len += 1;
            }

            current_line_spans.push(Span::styled(word.to_string(), span.style));
            current_line_len += word_len;
        }
    }

    if !current_line_spans.is_empty() {
        lines.push(Line::from(current_line_spans));
    }

    Text::from(lines)
}

pub(crate) fn calculate_wrapped_height(titles: &[&str], available_width: usize) -> u16 {
    titles
        .iter()
        .map(|title| {
            let line = Line::from(vec![Span::raw(*title)]);
            let wrapped_text = wrap_line(&line, available_width);
            wrapped_text.lines.len() as u16
        })
        .sum::<u16>()
}

/// Where a list with items of these heights draws each visible one, with its index.
pub(crate) fn list_item_areas(area: Rect, heights: &[u16], offset: usize) -> Vec<(Rect, usize)> {
    let mut y = area.y;
    let mut areas = Vec::new();
    for (index, &height) in heights.iter().enumerate().skip(offset) {
        if y + height > area.bottom() {
            break;
        }
        areas.push((Rect::new(area.x, y, area.width, height), index));
        y += height;
    }
    areas
}

pub(crate) fn is_valid_episode_input(input: &str) -> bool {
    if input.is_empty() {
        return true;
    }
    input.parse::<u32>().is_ok()
}
