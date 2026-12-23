//! Shows the windows to choose from while the user switches with the keyboard.

use iced::{
    Alignment, Element, Length,
    widget::{column, container, row, text},
    window::Id,
};
use iced_exwlshell::reexport::{
    Anchor, KeyboardInteractivity, Layer, LayerSize, NewLayerShellSettings, OutputOption,
};
use winux_apps::find_for_window;
use winux_ipc::SwitcherWindow;

use winux_ui::style;

use crate::app::{Bar, Message, Shell};

const TILE: (f32, f32) = (150.0, 116.0);
const PADDING: f32 = 16.0;

pub struct Switcher {
    pub id: Id,
    pub bar: Id,
    pub windows: Vec<SwitcherWindow>,
    pub selected: usize,
    grid: Grid,
}

/// How many windows fit.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Grid {
    columns: usize,
    rows: usize,
}

impl Grid {
    fn new(count: usize, (width, height): (f32, f32)) -> Self {
        // Leave some of the screen visible around it.
        let fit = |space: f32, tile: f32| (((space * 0.9 - 2.0 * PADDING) / tile) as usize).max(1);
        let columns = count.clamp(1, fit(width, TILE.0));
        Self { columns, rows: count.div_ceil(columns).clamp(1, fit(height, TILE.1)) }
    }

    /// The first window to show, so that the selected one is among those that fit.
    fn first(self, selected: usize) -> usize {
        (selected / self.columns + 1).saturating_sub(self.rows) * self.columns
    }
}

impl Switcher {
    pub fn new(windows: Vec<SwitcherWindow>, selected: usize, bar: &Bar) -> Self {
        let grid = Grid::new(windows.len(), (bar.width, bar.screen_height));
        Self { id: Id::unique(), bar: bar.id, windows, selected, grid }
    }

    pub fn settings(&self, bar: &Bar) -> NewLayerShellSettings {
        let size = |count: usize, tile: f32| (count as f32 * tile + 2.0 * PADDING) as u32;
        NewLayerShellSettings {
            size: LayerSize::px(size(self.grid.columns, TILE.0), size(self.grid.rows, TILE.1)),
            layer: Layer::Overlay,
            // In the middle of the screen.
            anchor: Anchor::empty(),
            exclusive_zone: Some(-1),
            margin: None,
            // The compositor handles the keys.
            keyboard_interactivity: KeyboardInteractivity::None,
            output_option: OutputOption::GlobalName(bar.screen),
            events_transparent: false,
            namespace: Some("winux-switcher".into()),
            blur_option: Default::default(),
        }
    }
}

impl Shell {
    pub fn view_switcher(&self, switcher: &Switcher) -> Element<'_, Message> {
        let Grid { columns, rows } = switcher.grid;
        let first = switcher.grid.first(switcher.selected);
        let tiles: Vec<_> =
            switcher.windows.iter().enumerate().skip(first).take(columns * rows).collect();
        let lines = tiles.chunks(columns).map(|line| {
            row(line.iter().map(|(index, window)| {
                let app = find_for_window(&self.apps, &window.app_id);
                let id = app.map_or(&window.app_id, |app| &app.id);
                let title = match (&window.title, app) {
                    (title, Some(app)) if title.is_empty() => &app.name,
                    (title, _) => title,
                };
                let title = text(title.clone()).size(12).center().width(Length::Fill);
                let face = column![self.icon(id, 48.0), container(title).height(32).clip(true)]
                    .spacing(8)
                    .align_x(Alignment::Center);
                container(face)
                    .padding(6)
                    .center_x(TILE.0)
                    .center_y(TILE.1)
                    .style(style::choice(*index == switcher.selected))
                    .into()
            }))
            .into()
        });
        container(column(lines))
            .padding(PADDING)
            .style(style::menu)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_fits_the_screen_and_shows_the_selection() {
        let screen = (1280.0, 800.0);
        assert_eq!(Grid::new(1, screen), Grid { columns: 1, rows: 1 });
        assert_eq!(Grid::new(9, screen), Grid { columns: 7, rows: 2 });
        let full = Grid::new(100, screen);
        assert_eq!(full, Grid { columns: 7, rows: 5 });
        assert_eq!([full.first(0), full.first(34), full.first(35), full.first(99)], [0, 0, 7, 70]);
        assert_eq!(Grid::new(3, (0.0, 0.0)), Grid { columns: 1, rows: 1 }, "size not known yet");
    }
}
