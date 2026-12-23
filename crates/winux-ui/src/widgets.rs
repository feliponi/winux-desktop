//! Controls that are used in several places.

use iced::{
    Alignment, Element, Length, Padding,
    widget::{button, container, row, space, text, toggler},
};

use crate::style;

/// Height of an entry.
pub const ROW: f32 = 34.0;

/// A title with a switch at the other end.
pub fn switch<'a, M: 'a>(
    title: &'a str,
    on: bool,
    message: impl Fn(bool) -> M + 'a,
) -> Element<'a, M> {
    let switch = toggler(on).on_toggle(message).style(style::switch);
    row![text(title).size(15), space().width(Length::Fill), switch]
        .align_y(Alignment::Center)
        .padding(Padding::ZERO.horizontal(10.0))
        .into()
}

pub fn hint<'a, M: 'a>(note: &'a str) -> Element<'a, M> {
    container(text(note)).padding(10).into()
}

/// A button that does something at once.
pub fn action<'a, M: Clone + 'a>(label: &'a str, message: Option<M>) -> Element<'a, M> {
    button(text(label))
        .padding(Padding::from([7, 14]))
        .style(style::action)
        .on_press_maybe(message)
        .into()
}

/// A line of a menu or a list.
pub fn entry<'a, M: Clone + 'a>(label: String, message: M, selected: bool) -> Element<'a, M> {
    let label = text(label).size(13).wrapping(text::Wrapping::None);
    button(container(label).center_y(Length::Fill).clip(true))
        .padding(Padding::ZERO.horizontal(12.0))
        .width(Length::Fill)
        .height(ROW)
        .style(style::flat(selected))
        .on_press(message)
        .into()
}
