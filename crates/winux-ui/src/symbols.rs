//! Draws symbols and icons.

use iced::widget::image::Handle;
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg::{Options, Tree},
};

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
    let tree = Tree::from_data(data, &Options::default()).ok()?;
    let size = tree.size();
    let scale = SIZE as f32 / size.width().max(size.height());
    let mut pixels = Pixmap::new(SIZE, SIZE)?;
    let (x, y) = (size.width() * scale, size.height() * scale);
    let transform = Transform::from_scale(scale, scale)
        .post_translate((SIZE as f32 - x) / 2.0, (SIZE as f32 - y) / 2.0);
    resvg::render(&tree, transform, &mut pixels.as_mut());
    let straight = pixels.pixels().iter().flat_map(|pixel| {
        let color = pixel.demultiply();
        [color.red(), color.green(), color.blue(), color.alpha()]
    });
    Some(Handle::from_rgba(SIZE, SIZE, straight.collect::<Vec<u8>>()))
}
