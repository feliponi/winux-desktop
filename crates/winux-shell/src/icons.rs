//! Loads application icons as pictures of one size.

use iced::widget::image::Handle;
pub use winux_apps::icon_theme as theme;
pub use winux_ui::symbol;
use winux_ui::{SIZE, from_svg, handle};

/// Our own Start symbol: overlapping waves in the form of a W.
const START: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
<path d="M6 14 L22 52 L34 26" fill="none" stroke="#0a5fb4" stroke-width="11" stroke-linecap="round" stroke-linejoin="round"/>
<path d="M30 26 L42 52 L58 14" fill="none" stroke="#2e9be6" stroke-width="11" stroke-linecap="round" stroke-linejoin="round"/>
</svg>"##;

pub fn start_symbol() -> Handle {
    from_svg(START.as_bytes()).expect("the built-in symbol is valid")
}

/// The icon of our own settings application, until it is installed like others.
pub const SETTINGS: &str = "org.winux.Settings";

pub const GEAR: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
<path d="M32 5 V16 M32 48 V59 M5 32 H16 M48 32 H59 M13 13 L21 21 M43 43 L51 51 M13 51 L21 43 M43 21 L51 13" stroke="#4a5563" stroke-width="9" stroke-linecap="round"/>
<circle cx="32" cy="32" r="15" fill="#eef2f8" stroke="#4a5563" stroke-width="9"/></svg>"##;

/// Finds and decodes an icon. Slow, so not for the interface's own thread.
pub fn load(name: &str, theme: &str) -> Option<Handle> {
    let icon = winux_apps::load_icon(name, SIZE, theme).map(handle);
    if icon.is_none() && name == SETTINGS { symbol(GEAR) } else { icon }
}

/// From red, green, blue and opacity of each pixel.
pub fn from_pixels(width: u32, height: u32, pixels: Vec<u8>) -> Option<Handle> {
    winux_apps::from_pixels(width, height, pixels, SIZE).map(handle)
}
