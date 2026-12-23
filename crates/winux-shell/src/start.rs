//! The Start menu: what it lists, how the keys move through it, and how it looks.

use iced::{
    Alignment, Element, Length, Padding,
    keyboard::key::Named,
    widget::{button, column, container, row, scrollable, space, text, text_input},
    window::Id,
};
use iced_exwlshell::reexport::{
    Anchor, KeyboardInteractivity, Layer, LayerSize, NewLayerShellSettings, OutputOption,
};
use winux_apps::App;

use winux_ui::style;

use crate::{
    app::{Bar, Message, Shell},
    assistant::Request,
    layout::BAR,
};

/// Names of widgets, for giving them the keyboard and scrolling them.
pub const SEARCH: &str = "start-search";
pub const LIST: &str = "start-list";

const SIZE: (f32, f32) = (640.0, 720.0);
/// Between the menu and the edges of the screen or the taskbar.
const GAP: f32 = 12.0;
const PADDING: f32 = 24.0;
const FIELD: f32 = 40.0;
const TITLE: f32 = 36.0;
const TILE: f32 = 92.0;
const LINE: f32 = 40.0;
const COLUMNS: usize = 6;

/// The open menu.
pub struct Start {
    pub id: Id,
    pub bar: Id,
    height: f32,
    pub query: String,
    /// What the query asks for, if it is more than a search.
    pub question: Option<Request>,
    /// Position in all sections together, chosen with the keys.
    pub selected: Option<usize>,
    /// How far the list is scrolled.
    pub scroll: f32,
}

/// Applications under one title.
pub struct Section<'a> {
    title: &'static str,
    columns: usize,
    pub apps: Vec<&'a App>,
}

/// What to show for a query. Applications can be in several sections.
pub fn sections<'a>(
    query: &str,
    apps: &'a [App],
    pinned: &[String],
    recent: &[String],
) -> Vec<Section<'a>> {
    let found = winux_apps::search(apps, query);
    if !query.trim().is_empty() {
        let title = if found.is_empty() { "No apps found" } else { "Apps" };
        return vec![Section { title, columns: 1, apps: found }];
    }
    let known = |ids: &[String]| {
        ids.iter().filter_map(|id| apps.iter().find(|app| app.id == *id)).collect::<Vec<_>>()
    };
    let mut recent = known(recent);
    recent.truncate(COLUMNS);
    [
        Section { title: "Pinned", columns: COLUMNS, apps: known(pinned) },
        Section { title: "Recent", columns: COLUMNS, apps: recent },
        Section { title: "All apps", columns: 1, apps: found },
    ]
    .into_iter()
    .filter(|section| !section.apps.is_empty())
    .collect()
}

/// Applications side by side.
#[derive(Debug, PartialEq)]
struct Row {
    first: usize,
    len: usize,
    /// Where it is in the list, including the title if it is the first of its section.
    top: f32,
    bottom: f32,
}

fn rows(sections: &[Section]) -> Vec<Row> {
    let (mut first, mut top) = (0, 0.0);
    let mut rows = Vec::new();
    for section in sections {
        let mut title = TITLE;
        let height = if section.columns == 1 { LINE } else { TILE };
        for apps in section.apps.chunks(section.columns) {
            let bottom = top + title + height;
            rows.push(Row { first, len: apps.len(), top, bottom });
            (first, top, title) = (first + apps.len(), bottom, 0.0);
        }
    }
    rows
}

/// The selection after an arrow key.
pub fn step(sections: &[Section], selected: Option<usize>, key: Named) -> Option<usize> {
    let rows = rows(sections);
    let last = rows.last().map(|row| row.first + row.len - 1)?;
    let Some(selected) = selected.map(|selected| selected.min(last)) else {
        return Some(0);
    };
    let index = rows.iter().rposition(|row| row.first <= selected)?;
    let column = selected - rows[index].first;
    let at = |row: &Row| row.first + column.min(row.len - 1);
    Some(match key {
        Named::ArrowLeft => selected.saturating_sub(1),
        Named::ArrowRight => (selected + 1).min(last),
        Named::ArrowUp => index.checked_sub(1).map_or(selected, |index| at(&rows[index])),
        Named::ArrowDown => rows.get(index + 1).map_or(selected, at),
        _ => selected,
    })
}

/// How far to scroll a list of this height so that the selection can be seen.
pub fn reveal(sections: &[Section], selected: usize, scroll: f32, height: f32) -> f32 {
    let rows = rows(sections);
    let Some(row) = rows.iter().rfind(|row| row.first <= selected) else { return 0.0 };
    // The top wins if the row does not fit.
    scroll.max(row.bottom - height).min(row.top)
}

impl Start {
    pub fn new(bar: &Bar) -> Self {
        let free = bar.screen_height - BAR - 2.0 * GAP;
        Self {
            id: Id::unique(),
            bar: bar.id,
            height: SIZE.1.min(free).max(200.0),
            query: String::new(),
            question: None,
            selected: None,
            scroll: 0.0,
        }
    }

    pub fn settings(&self, bar: &Bar, left: bool) -> NewLayerShellSettings {
        NewLayerShellSettings {
            size: LayerSize::px(SIZE.0 as u32, self.height as u32),
            // Also in front of a fullscreen window.
            layer: Layer::Overlay,
            anchor: if left { Anchor::Bottom | Anchor::Left } else { Anchor::Bottom },
            // Stay clear of the taskbar without reserving space.
            exclusive_zone: Some(0),
            margin: Some((0, 0, GAP as i32, if left { GAP as i32 } else { 0 })),
            // The compositor gives it the keyboard when it appears. It closes when it loses it.
            keyboard_interactivity: KeyboardInteractivity::OnDemand,
            output_option: OutputOption::GlobalName(bar.screen),
            events_transparent: false,
            namespace: Some("winux-start".into()),
            blur_option: Default::default(),
        }
    }

    pub fn list_height(&self) -> f32 {
        let question = self.question.as_ref().map_or(0.0, |it| it.height() + PADDING / 2.0);
        self.height - 2.0 * PADDING - FIELD - PADDING / 2.0 - question
    }

    pub fn is_asking(&self) -> bool {
        self.question.as_ref().is_some_and(Request::is_asking)
    }

    /// Whether Enter is for the request and not for a program.
    pub fn asks_next(&self) -> bool {
        self.question.is_some() && (self.selected.is_none() || self.is_asking())
    }
}

impl Shell {
    pub fn start_sections(&self, query: &str) -> Vec<Section<'_>> {
        sections(query, &self.apps, &self.config.taskbar.pinned, &self.recent)
    }

    pub fn view_start<'a>(&'a self, start: &'a Start) -> Element<'a, Message> {
        let search = container(
            text_input("Search for apps", &start.query)
                .id(SEARCH)
                .on_input(Message::Search)
                .on_submit(Message::Key(start.id, Named::Enter))
                .padding(Padding::ZERO.horizontal(12.0).vertical((FIELD - 20.0) / 2.0))
                .line_height(iced::Pixels(20.0))
                .style(style::field),
        )
        .height(FIELD);

        let mut next = 0;
        let mut list = column![];
        for section in self.start_sections(&start.query) {
            // Below an answer, it is of no interest that no program was found.
            if start.question.is_some() && section.apps.is_empty() {
                continue;
            }
            let title = text(section.title).size(14);
            list = list.push(container(title).height(TITLE).center_y(TITLE));
            for apps in section.apps.chunks(section.columns) {
                let first = next;
                next += apps.len();
                let entries = apps.iter().enumerate().map(|(index, app)| {
                    let selected = start.selected == Some(first + index);
                    self.view_app(app, section.columns == 1, selected)
                });
                // Empty places keep an incomplete row as wide as the others.
                let empty = (apps.len()..section.columns)
                    .map(|_| space().width(Length::FillPortion(1)).into());
                list = list.push(row(entries.chain(empty)));
            }
        }
        let list = scrollable(list.width(Length::Fill).padding(Padding::ZERO.right(14.0)))
            .id(LIST)
            .on_scroll(|viewport| Message::Scrolled(viewport.absolute_offset().y))
            .width(Length::Fill)
            .height(Length::Fill);
        let question =
            start.question.as_ref().map(|question| question.view(&self.skies, start.asks_next()));
        container(column![search].push(question).push(list).spacing(PADDING / 2.0))
            .padding(PADDING)
            .style(style::menu)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    /// An application as a line of the list or as a tile of a grid.
    fn view_app(&self, app: &App, line: bool, selected: bool) -> Element<'_, Message> {
        let name = text(app.name.clone());
        let face: Element<'_, Message> = if line {
            let name = container(name.size(13).wrapping(text::Wrapping::None)).clip(true);
            row![self.icon(&app.id, 24.0), name].spacing(12).align_y(Alignment::Center).into()
        } else {
            let name = container(name.size(12).center().width(Length::Fill)).height(32).clip(true);
            column![self.icon(&app.id, 36.0), name].spacing(6).align_x(Alignment::Center).into()
        };
        let face = container(face).center_y(Length::Fill).width(Length::Fill);
        button(if line { face } else { face.center_x(Length::Fill) })
            .padding(if line { Padding::ZERO.horizontal(10.0) } else { Padding::new(4.0) })
            .width(Length::FillPortion(1))
            .height(if line { LINE } else { TILE })
            .style(style::flat(selected))
            .on_press(Message::Launch(app.id.clone()))
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apps(count: usize) -> Vec<App> {
        (0..count)
            .map(|number| {
                let id = format!("app{number:02}");
                App { name: id.clone(), id, visible: true, ..App::default() }
            })
            .collect()
    }

    fn ids(range: std::ops::Range<usize>) -> Vec<String> {
        range.map(|number| format!("app{number:02}")).collect()
    }

    #[test]
    fn sections_without_applications_are_left_out() {
        let apps = apps(3);
        let titles = |query: &str, pinned: &[String], recent: &[String]| {
            sections(query, &apps, pinned, recent)
                .iter()
                .map(|section| (section.title, section.apps.len()))
                .collect::<Vec<_>>()
        };
        assert_eq!(titles("", &["gone".into()], &[]), [("All apps", 3)]);
        assert_eq!(
            titles(" ", &ids(0..2), &ids(1..2)),
            [("Pinned", 2), ("Recent", 1), ("All apps", 3)]
        );
        assert_eq!(titles("app01", &ids(0..2), &[]), [("Apps", 1)]);
        assert_eq!(titles("nothing", &ids(0..2), &[]), [("No apps found", 0)]);
    }

    #[test]
    fn arrows_follow_rows_and_columns() {
        use Named::{ArrowDown as Down, ArrowLeft as Left, ArrowRight as Right, ArrowUp as Up};
        // Pinned: 0-5 and 6-7. Recent: 8. All apps: 9-18.
        let apps = apps(10);
        let sections = sections("", &apps, &ids(0..8), &ids(0..1));
        let go = |from, key| step(&sections, Some(from), key).unwrap();
        assert_eq!(step(&sections, None, Down), Some(0));
        assert_eq!([go(1, Down), go(4, Down), go(7, Down), go(8, Down)], [7, 7, 8, 9]);
        assert_eq!([go(9, Up), go(8, Up), go(7, Up), go(3, Up)], [8, 6, 1, 3]);
        assert_eq!([go(0, Left), go(6, Left), go(5, Right), go(18, Right)], [0, 5, 6, 18]);
        assert_eq!(go(18, Down), 18);
        // The list became shorter while it was open.
        assert_eq!(go(50, Up), 17);
    }

    #[test]
    fn nothing_to_select_in_an_empty_result() {
        assert_eq!(step(&sections("x", &[], &[], &[]), None, Named::ArrowDown), None);
    }

    #[test]
    fn scrolls_only_as_far_as_needed() {
        let apps = apps(30);
        let sections = sections("", &apps, &[], &[]);
        // One title and lines of 40.
        assert_eq!(reveal(&sections, 0, 0.0, 400.0), 0.0);
        assert_eq!(reveal(&sections, 8, 0.0, 400.0), 0.0);
        assert_eq!(reveal(&sections, 9, 0.0, 400.0), 36.0);
        assert_eq!(reveal(&sections, 5, 36.0, 400.0), 36.0);
        assert_eq!(reveal(&sections, 5, 500.0, 400.0), 236.0);
        assert_eq!(reveal(&sections, 0, 500.0, 400.0), 0.0, "shows the title again");
    }
}
