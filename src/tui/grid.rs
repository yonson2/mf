//! The show list as a grid of covers, for terminals that can display images.

use std::{collections::HashMap, str::FromStr, sync::mpsc};

use color_eyre::Result;
use image::{RgbaImage, imageops::FilterType};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style, Stylize},
    symbols::border,
    text::{Line, Span},
    widgets::{Block, Paragraph},
};
use ratatui_image::{
    Image, Resize,
    picker::{Picker, ProtocolType},
    protocol::Protocol,
};
use tracing::warn;

use super::App;
use super::utils::{center_horizontal, center_vertical, wrap_line};
use crate::tracker::Show;

const COVER_WIDTH: u16 = 18;
const BORDER: u16 = 1;
const CELL_WIDTH: u16 = COVER_WIDTH + 2 * BORDER;
const HEADER_HEIGHT: u16 = 2;
const POSITION_HEIGHT: u16 = 1;
/// Stands in for the drawn frame. Looks equally thick on all sides because cells are tall.
const FRAME: border::Set = border::Set {
    top_left: "▄",
    top_right: "▄",
    bottom_left: "▀",
    bottom_right: "▀",
    vertical_left: "█",
    vertical_right: "█",
    horizontal_top: "▄",
    horizontal_bottom: "▀",
};

const FRAME_COLOR: [u8; 3] = [0x3b, 0x82, 0xf6];

struct Cover {
    plain: Protocol,
    /// With a frame around it. `None` for Sixel, which has no transparency for the corners.
    selected: Option<Protocol>,
}

pub struct Covers {
    picker: Picker,
    /// By media ID. `None` while a cover loads, or if it can't be loaded.
    images: HashMap<i32, Option<Cover>>,
    tx: mpsc::Sender<(i32, Cover)>,
    rx: mpsc::Receiver<(i32, Cover)>,
}

impl Covers {
    /// Returns `None` if the terminal can't display images. Must run before anything reads input.
    pub fn detect() -> Option<Self> {
        let picker = Picker::from_query_stdio().ok()?;
        (picker.protocol_type() != ProtocolType::Halfblocks).then(|| Self::new(picker))
    }

    pub fn new(picker: Picker) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            picker,
            images: HashMap::new(),
            tx,
            rx,
        }
    }

    /// Drops the covers if they were made for another font size, for example before a zoom.
    pub fn update_font_size(&mut self) {
        let Ok(window) = crossterm::terminal::window_size() else {
            return;
        };
        let (Some(width), Some(height)) = (
            window.width.checked_div(window.columns),
            window.height.checked_div(window.rows),
        ) else {
            return;
        };
        if width == 0 || height == 0 || (width, height) == self.picker.font_size() {
            return;
        }
        // Deprecated in favor of a new query, which would compete with the event loop for the input.
        #[allow(deprecated)]
        let mut picker = Picker::from_fontsize((width, height));
        picker.set_protocol_type(self.picker.protocol_type());
        *self = Self::new(picker);
    }

    /// Loads the covers that aren't there yet in the background.
    pub fn load(&mut self, shows: &[Show]) {
        for show in shows {
            let Some(url) = show.cover_url.clone() else {
                continue;
            };
            if self.images.contains_key(&show.media_id) {
                continue;
            }
            self.images.insert(show.media_id, None);

            let id = show.media_id;
            let picker = self.picker.clone();
            let height = self.cover_height();
            let tx = self.tx.clone();
            tokio::spawn(async move {
                match load_cover(&url, picker, height).await {
                    Ok(image) => {
                        let _ = tx.send((id, image));
                    }
                    Err(e) => warn!("Failed to load cover {url}: {e}"),
                }
            });
        }
    }

    /// Takes the covers that finished loading. Returns `true` if there are any.
    pub fn receive(&mut self) -> bool {
        let mut received = false;
        for (id, image) in self.rx.try_iter() {
            self.images.insert(id, Some(image));
            received = true;
        }
        received
    }

    /// The rows that a 2:3 cover needs at the font size of the terminal.
    fn cover_height(&self) -> u16 {
        let (width, height) = self.picker.font_size();
        let pixels = u32::from(COVER_WIDTH) * u32::from(width) * 3 / 2;
        (pixels as f32 / f32::from(height)).round() as u16
    }
}

async fn load_cover(url: &str, picker: Picker, height: u16) -> Result<Cover> {
    let bytes = reqwest::get(url).await?.error_for_status()?.bytes().await?;
    tokio::task::spawn_blocking(move || {
        let (font_width, font_height) = picker.font_size();
        let image = image::load_from_memory(&bytes)?.resize_to_fill(
            u32::from(COVER_WIDTH) * u32::from(font_width),
            u32::from(height) * u32::from(font_height),
            FilterType::Lanczos3,
        );
        let encode = |image, width, height| {
            picker.new_protocol(image, Rect::new(0, 0, width, height), Resize::Fit(None))
        };
        if picker.protocol_type() == ProtocolType::Sixel {
            let plain = encode(image, COVER_WIDTH, height)?;
            return Ok(Cover {
                plain,
                selected: None,
            });
        }
        let image = image.to_rgba8();
        let radius = font_width.min(font_height).into();
        let plain = round_corners(&image, radius, 0.0, (0, 0));
        let margin = (font_width.into(), font_height.into());
        let selected = round_corners(&image, radius, radius, margin);
        Ok(Cover {
            plain: encode(plain.into(), COVER_WIDTH, height)?,
            selected: Some(encode(selected.into(), CELL_WIDTH, height + 2 * BORDER)?),
        })
    })
    .await?
}

/// Rounds the corners of a cover and draws a frame around it, inside of a transparent margin.
fn round_corners(cover: &RgbaImage, radius: f32, frame: f32, margin: (u32, u32)) -> RgbaImage {
    let half_width = cover.width() as f32 / 2.0;
    let half_height = cover.height() as f32 / 2.0;
    // How much of a pixel is inside the cover's edge, moved out by `grow`.
    let coverage = |x: f32, y: f32, grow: f32| {
        let dx = (x.abs() - half_width + radius).max(0.0);
        let dy = (y.abs() - half_height + radius).max(0.0);
        (radius + grow - dx.hypot(dy) + 0.5).clamp(0.0, 1.0)
    };

    let width = cover.width() + 2 * margin.0;
    let height = cover.height() + 2 * margin.1;
    RgbaImage::from_fn(width, height, |x, y| {
        let from_center_x = x as f32 + 0.5 - width as f32 / 2.0;
        let from_center_y = y as f32 + 0.5 - height as f32 / 2.0;
        let alpha = coverage(from_center_x, from_center_y, frame);
        if alpha == 0.0 {
            return image::Rgba([0; 4]);
        }
        let inside = coverage(from_center_x, from_center_y, 0.0) / alpha;

        let art = x
            .checked_sub(margin.0)
            .zip(y.checked_sub(margin.1))
            .and_then(|(x, y)| cover.get_pixel_checked(x, y));
        let mut pixel = image::Rgba([0, 0, 0, (alpha * 255.0) as u8]);
        for (channel, frame) in FRAME_COLOR.into_iter().enumerate() {
            let art = art.map_or(frame, |art| art[channel]);
            pixel[channel] = (f32::from(art) * inside + f32::from(frame) * (1.0 - inside)) as u8;
        }
        pixel
    })
}

impl App {
    /// Draws the shows as a grid. Returns `false` if it can't, and the caller draws a list.
    pub(super) fn render_grid(&mut self, frame: &mut Frame, area: Rect) -> bool {
        self.grid_columns = 1;
        let Some(covers) = &self.covers else {
            return false;
        };

        let cover_height = covers.cover_height();
        let grid_height = area.height.saturating_sub(HEADER_HEIGHT + POSITION_HEIGHT);
        let cell_height = cover_height + 2 * BORDER + 1;
        let fitting_columns = area.width / CELL_WIDTH;
        let fitting_rows = grid_height / cell_height;
        if self.items.is_empty() || fitting_columns < 2 || fitting_rows == 0 {
            return false;
        }

        let columns = usize::from(fitting_columns).min(self.items.len());
        self.grid_columns = columns;
        let rows = usize::from(fitting_rows).min(self.items.len().div_ceil(columns));
        let selected = self.list_state.selected().unwrap_or(0);
        let selected_row = selected / columns;
        let first_row = self
            .grid_offset
            .clamp((selected_row + 1).saturating_sub(rows), selected_row);
        self.grid_offset = first_row;

        let content = center_vertical(
            area,
            HEADER_HEIGHT + rows as u16 * cell_height + POSITION_HEIGHT,
        );
        let [header, grid, position] = Layout::vertical([
            Constraint::Length(HEADER_HEIGHT),
            Constraint::Fill(1),
            Constraint::Length(POSITION_HEIGHT),
        ])
        .areas(content);
        if let Some(show) = self.items.get(selected) {
            let lines = vec![
                Line::from(show.title.as_str()).bold(),
                Line::from(availability(show)).fg(Color::Gray),
            ];
            frame.render_widget(Paragraph::new(lines).centered(), header);
        }

        let total = self.items.len();
        if total > rows * columns {
            let first = first_row * columns;
            let last = (first + rows * columns).min(total);
            let text = Line::from(format!("{}-{last} of {total}", first + 1));
            frame.render_widget(text.fg(Color::Gray).centered(), position);
        }

        let grid = center_horizontal(grid, columns as u16 * CELL_WIDTH);
        let shows = self.items.iter().enumerate();
        for (index, show) in shows.skip(first_row * columns).take(rows * columns) {
            let cell = Rect::new(
                grid.x + (index % columns) as u16 * CELL_WIDTH,
                grid.y + (index / columns - first_row) as u16 * cell_height,
                CELL_WIDTH,
                cell_height,
            );
            let image = covers.images.get(&show.media_id).and_then(Option::as_ref);
            render_show(frame, cell, show, image, index == selected);
            self.click_areas.push((cell, index));
        }
        true
    }
}

fn availability(show: &Show) -> String {
    let next = show.progress + 1;
    if next == show.latest {
        format!("Episode {next} is out")
    } else {
        format!("Episodes {next} to {} are out", show.latest)
    }
}

fn render_show(frame: &mut Frame, area: Rect, show: &Show, image: Option<&Cover>, selected: bool) {
    let [cover, text] = Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(area);

    let border = Block::bordered().border_set(FRAME);
    let inner = border.inner(cover);
    let framed = image
        .and_then(|image| image.selected.as_ref())
        .filter(|_| selected);
    if selected && framed.is_none() {
        frame.render_widget(border.fg(Color::Blue), cover);
    }
    match (framed, image) {
        (Some(framed), _) => frame.render_widget(Image::new(framed), cover),
        (None, Some(image)) => frame.render_widget(Image::new(&image.plain), inner),
        (None, None) => {
            let color = show.cover_color.as_deref().map(Color::from_str);
            let color = color.and_then(|c| c.ok()).unwrap_or(Color::DarkGray);
            frame.render_widget(Block::new().bg(color), inner);
            // Without its art, only the title tells which show it is.
            let title = wrap_line(&Line::from(show.title.as_str()), inner.width.into());
            let area = center_vertical(inner, title.height() as u16);
            frame.render_widget(Paragraph::new(title).centered().bg(Color::Reset), area);
        }
    }

    let style = if selected {
        Style::new().add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(Color::Gray)
    };
    let episodes = Line::from(vec![
        Span::styled(format!("Ep {}  ", show.progress + 1), style),
        Span::from(format!("{} new!", show.latest - show.progress))
            .fg(Color::Red)
            .bold(),
    ]);
    let text = Rect::new(text.x + BORDER, text.y, COVER_WIDTH, text.height);
    frame.render_widget(episodes, text);
}

#[cfg(test)]
mod tests {
    use anilist_sdk::models::MediaStatus;
    use ratatui::{Terminal, backend::TestBackend};

    use super::*;

    #[test]
    fn title_is_only_on_the_placeholder() {
        let show = Show {
            title: "Shuiro no Kamen".to_string(),
            alt_titles: Vec::new(),
            media_id: 1,
            entry_id: 1,
            progress: 3,
            latest: 5,
            status: MediaStatus::Releasing,
            cover_url: None,
            cover_color: None,
        };
        let plain = Picker::halfblocks()
            .new_protocol(
                RgbaImage::new(180, 280).into(),
                Rect::new(0, 0, COVER_WIDTH, 14),
                Resize::Fit(None),
            )
            .unwrap();
        let cover = Cover {
            plain,
            selected: None,
        };

        for (image, has_title) in [(None, true), (Some(&cover), false)] {
            let mut terminal = Terminal::new(TestBackend::new(CELL_WIDTH, 17)).unwrap();
            terminal
                .draw(|frame| render_show(frame, frame.area(), &show, image, false))
                .unwrap();
            let screen = terminal.backend().to_string();
            assert_eq!(screen.contains("Shuiro no Kamen"), has_title);
            assert!(screen.contains("Ep 4  2 new!"));
        }
    }
}
