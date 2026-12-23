//! Draws symbols and icons.

use iced::widget::image::Handle;
use winux_apps::Picture;

/// In pixels: sharp at the sizes we show on screens with a scale of up to two.
pub const SIZE: u32 = 64;

/// Marks a symbol as turned off.
pub const CROSS: &str = r##"<path d="M44 24 L60 40 M60 24 L44 40" stroke="#c42b1c" stroke-width="5" stroke-linecap="round"/>"##;

/// Draws one of our own symbols.
pub fn symbol(svg: &str) -> Option<Handle> {
    from_svg(svg.as_bytes())
}

/// Draws an icon in the size that we keep them in.
pub fn from_svg(data: &[u8]) -> Option<Handle> {
    winux_apps::from_svg(data, SIZE).map(handle)
}

pub fn handle(picture: Picture) -> Handle {
    Handle::from_rgba(picture.width, picture.height, picture.pixels)
}
