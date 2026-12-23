//! Colors and shapes shared by all parts.

use iced::{
    Background, Border, Color, Shadow, Theme, Vector,
    theme::{Palette, palette::Extended},
    widget::{button, container, slider, text_input, toggler},
};

pub const TEXT: Color = Color::from_rgb8(0x1b, 0x1b, 0x1b);
pub const ACCENT: Color = Color::from_rgb8(0x0a, 0x5f, 0xb4);
pub const FAINT: Color = Color::from_rgb8(0x8a, 0x8a, 0x8a);
pub const SURFACE: Color = Color::from_rgb8(0xee, 0xf2, 0xf8);
/// The accent, thinned enough to write on.
const LIGHT: Color = Color::from_rgb8(0xcf, 0xe2, 0xf5);
const LINE: Color = Color::from_rgb8(0xcf, 0xd5, 0xde);

/// How much of a surface is left when what is behind it shines through. Behind menus there may be text.
const BAR: f32 = 0.72;
const MENU: f32 = 0.88;
/// The same as in the title bars of the compositor.
const TITLE: f32 = 0.84;

/// The theme says whether surfaces are transparent, so that every style can tell.
pub fn theme(transparent: bool) -> Theme {
    if !transparent {
        return Theme::Light;
    }
    let palette = Palette { background: Color::TRANSPARENT, ..Palette::LIGHT };
    Theme::custom_with_fn("Transparent", palette, |_| Extended::generate(Palette::LIGHT))
}

fn surface(theme: &Theme, opacity: f32) -> Background {
    let transparent = theme.palette().background.a < 1.0;
    Background::Color(if transparent { see_through(SURFACE, opacity) } else { SURFACE })
}

/// The toolkit multiplies a color by its opacity as light, the compositor expects that done with the plain
/// numbers. Without this the color comes out too bright, over white even brighter than white.
fn see_through(color: Color, opacity: f32) -> Color {
    let [red, green, blue, _] =
        Color { r: color.r * opacity, g: color.g * opacity, b: color.b * opacity, a: 1.0 }
            .into_linear();
    Color::from_linear_rgba(red / opacity, green / opacity, blue / opacity, opacity)
}

/// The title bar of our own programs.
pub fn title_bar(theme: &Theme) -> container::Style {
    container::Style { background: Some(surface(theme, TITLE)), ..bar(theme) }
}

pub fn bar(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(surface(theme, BAR)),
        text_color: Some(TEXT),
        ..container::Style::default()
    }
}

/// A menu that floats above the desktop.
pub fn menu(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(surface(theme, MENU)),
        text_color: Some(TEXT),
        border: Border { color: LINE, width: 1.0, radius: 8.0.into() },
        ..container::Style::default()
    }
}

/// Never transparent, for what has to be read at length.
pub fn page(_: &Theme) -> container::Style {
    container::Style { background: Some(Background::Color(SURFACE)), ..container::Style::default() }
}

pub fn filled(color: Color) -> impl Fn(&iced::Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(color)),
        border: Border { radius: 2.0.into(), ..Border::default() },
        ..container::Style::default()
    }
}

pub fn dot(_: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(ACCENT)),
        border: Border { radius: 4.0.into(), ..Border::default() },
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

pub fn switch(_: &iced::Theme, status: toggler::Status) -> toggler::Style {
    let on = matches!(
        status,
        toggler::Status::Active { is_toggled: true }
            | toggler::Status::Hovered { is_toggled: true }
    );
    toggler::Style {
        background: Background::Color(if on { ACCENT } else { Color::WHITE }),
        background_border_width: 1.0,
        background_border_color: if on { ACCENT } else { FAINT },
        foreground: Background::Color(if on { Color::WHITE } else { FAINT }),
        foreground_border_width: 0.0,
        foreground_border_color: Color::TRANSPARENT,
        text_color: None,
        border_radius: None,
        padding_ratio: 0.2,
    }
}

/// Something that is on or off.
pub fn tile(on: bool) -> impl Fn(&iced::Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(if on { LIGHT } else { Color::WHITE })),
        text_color: Some(TEXT),
        border: Border { color: if on { ACCENT } else { LINE }, width: 1.0, radius: 6.0.into() },
        ..container::Style::default()
    }
}

/// A button on something that has a shape already.
pub fn bare(_: &iced::Theme, status: button::Status) -> button::Style {
    let shade = match status {
        button::Status::Active | button::Status::Disabled => 0.0,
        button::Status::Hovered => 0.05,
        button::Status::Pressed => 0.12,
    };
    button::Style {
        background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, shade))),
        text_color: TEXT,
        border: Border { radius: 6.0.into(), ..Border::default() },
        ..button::Style::default()
    }
}

/// One of several answers.
pub fn choice_button(theme: &iced::Theme, status: button::Status) -> button::Style {
    button::Style {
        border: Border { color: LINE, width: 1.0, radius: 5.0.into() },
        ..bare(theme, status)
    }
}

/// A button that does something at once.
pub fn action(_: &iced::Theme, status: button::Status) -> button::Style {
    let light = match status {
        button::Status::Active => 1.0,
        button::Status::Hovered => 0.9,
        button::Status::Pressed => 0.75,
        button::Status::Disabled => 0.4,
    };
    button::Style {
        background: Some(Background::Color(Color { a: light, ..ACCENT })),
        text_color: Color::WHITE,
        border: Border { radius: 5.0.into(), ..Border::default() },
        ..button::Style::default()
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

/// A group on a page.
pub fn card(_: &iced::Theme) -> container::Style {
    container::Style {
        border: Border { color: LINE, width: 1.0, radius: 8.0.into() },
        ..container::Style::default()
    }
}

pub fn warning(_: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgb8(0xfd, 0xe7, 0xe4))),
        border: Border {
            color: Color::from_rgb8(0xc4, 0x2b, 0x1c),
            width: 1.0,
            radius: 6.0.into(),
        },
        ..container::Style::default()
    }
}

pub fn swatch([red, green, blue]: [u8; 3]) -> impl Fn(&iced::Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(Color::from_rgb8(red, green, blue))),
        border: Border { radius: 4.0.into(), ..Border::default() },
        ..container::Style::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transparent_surfaces_have_the_right_color_on_the_screen() {
        for opacity in [BAR, MENU, TITLE] {
            let Background::Color(color) = surface(&theme(true), opacity) else { panic!() };
            // What the toolkit writes into the picture.
            let [red, green, blue, alpha] = color.into_linear();
            let written = Color::from_linear_rgba(red * alpha, green * alpha, blue * alpha, 1.0);
            assert!((written.r - SURFACE.r * opacity).abs() < 0.004, "{written:?}");
            assert!((written.b - SURFACE.b * opacity).abs() < 0.004, "{written:?}");
            assert_eq!(alpha, opacity);
        }
        assert_eq!(surface(&theme(false), BAR), Background::Color(SURFACE));
    }
}
