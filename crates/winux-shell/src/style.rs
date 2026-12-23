//! Colors and shapes shared by all parts.

use iced::{
    Background, Border, Color, Shadow, Vector,
    widget::{button, container, slider, text_input},
};

pub const TEXT: Color = Color::from_rgb8(0x1b, 0x1b, 0x1b);
pub const ACCENT: Color = Color::from_rgb8(0x0a, 0x5f, 0xb4);
pub const FAINT: Color = Color::from_rgb8(0x8a, 0x8a, 0x8a);
const SURFACE: Color = Color::from_rgb8(0xee, 0xf2, 0xf8);
const LINE: Color = Color::from_rgb8(0xcf, 0xd5, 0xde);

pub fn bar(_: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(SURFACE)),
        text_color: Some(TEXT),
        ..container::Style::default()
    }
}

/// A menu that floats above the desktop.
pub fn menu(_: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(SURFACE)),
        text_color: Some(TEXT),
        border: Border { color: LINE, width: 1.0, radius: 8.0.into() },
        ..container::Style::default()
    }
}

pub fn filled(color: Color) -> impl Fn(&iced::Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(color)),
        border: Border { radius: 2.0.into(), ..Border::default() },
        ..container::Style::default()
    }
}

/// One of several things to choose from.
pub fn choice(selected: bool) -> impl Fn(&iced::Theme) -> container::Style {
    move |_| container::Style {
        background: selected.then_some(Background::Color(Color::WHITE)),
        border: Border {
            color: if selected { ACCENT } else { Color::TRANSPARENT },
            width: 2.0,
            radius: 6.0.into(),
        },
        ..container::Style::default()
    }
}

pub fn level(_: &iced::Theme, status: slider::Status) -> slider::Style {
    let radius = if status == slider::Status::Active { 7.0 } else { 8.0 };
    slider::Style {
        rail: slider::Rail {
            backgrounds: (Background::Color(ACCENT), Background::Color(LINE)),
            width: 4.0,
            border: Border { radius: 2.0.into(), ..Border::default() },
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Circle { radius },
            background: Background::Color(ACCENT),
            border_width: 3.0,
            border_color: Color::WHITE,
        },
    }
}

/// A field to type in.
pub fn field(_: &iced::Theme, _: text_input::Status) -> text_input::Style {
    text_input::Style {
        background: Background::Color(Color::WHITE),
        border: Border { color: LINE, width: 1.0, radius: 5.0.into() },
        icon: FAINT,
        placeholder: FAINT,
        value: TEXT,
        selection: Color { a: 0.3, ..ACCENT },
    }
}

/// A button that is only visible under the pointer, or while `selected`.
pub fn flat(selected: bool) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| {
        let light = match status {
            button::Status::Pressed => 0.45,
            button::Status::Hovered => 0.85,
            _ if selected => 0.65,
            _ => 0.0,
        };
        button::Style {
            background: Some(Background::Color(Color { a: light, ..Color::WHITE })),
            text_color: TEXT,
            border: Border { radius: 5.0.into(), ..Border::default() },
            shadow: Shadow { color: Color::TRANSPARENT, offset: Vector::ZERO, blur_radius: 0.0 },
            snap: true,
        }
    }
}
