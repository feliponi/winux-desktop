//! Loads application icons as pictures of one size.

use std::{fs, path::Path, process::Command};

use iced::widget::image::Handle;
use image::{DynamicImage, ImageReader, RgbaImage, imageops::FilterType};
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg::{Options, Tree},
};

/// In pixels: sharp at the sizes we show on screens with a scale of up to two.
const SIZE: u32 = 64;

/// Our own Start symbol: overlapping waves in the form of a W.
const START: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
<path d="M6 14 L22 52 L34 26" fill="none" stroke="#0a5fb4" stroke-width="11" stroke-linecap="round" stroke-linejoin="round"/>
<path d="M30 26 L42 52 L58 14" fill="none" stroke="#2e9be6" stroke-width="11" stroke-linecap="round" stroke-linejoin="round"/>
</svg>"##;

pub fn start_symbol() -> Handle {
    from_svg(START.as_bytes()).expect("the built-in symbol is valid")
}

/// The icon theme chosen for the other applications of this user.
pub fn theme() -> String {
    Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "icon-theme"])
        .output()
        .ok()
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|name| name.trim().trim_matches('\'').to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "hicolor".into())
}

/// Finds and decodes an icon. Slow, so not for the interface's own thread.
pub fn load(name: &str, theme: &str) -> Option<Handle> {
    let path = winux_apps::find_icon(name, SIZE as u16, theme)?;
    let icon = if path.extension().is_some_and(|extension| extension == "svg") {
        fs::read(&path).ok().and_then(|data| from_svg(&data))
    } else {
        from_picture(&path)
    };
    if icon.is_none() {
        tracing::debug!("could not read icon {}", path.display());
    }
    icon
}

fn from_picture(path: &Path) -> Option<Handle> {
    let picture = ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    Some(shrink(&picture))
}

/// From red, green, blue and opacity of each pixel.
pub fn from_pixels(width: u32, height: u32, pixels: Vec<u8>) -> Option<Handle> {
    Some(shrink(&RgbaImage::from_raw(width, height, pixels)?.into()))
}

fn shrink(picture: &DynamicImage) -> Handle {
    let pixels = picture.resize(SIZE, SIZE, FilterType::CatmullRom).into_rgba8();
    Handle::from_rgba(pixels.width(), pixels.height(), pixels.into_raw())
}

/// Draws one of our own symbols.
pub fn symbol(svg: &str) -> Option<Handle> {
    from_svg(svg.as_bytes())
}

fn from_svg(data: &[u8]) -> Option<Handle> {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn pixels(icon: &Handle) -> &[u8] {
        let Handle::Rgba { width: SIZE, height: SIZE, pixels, .. } = icon else {
            panic!("wrong size or kind")
        };
        pixels
    }

    #[test]
    fn drawings_and_pictures_get_the_same_size() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="#ff0000" fill-opacity="0.5"/></svg>"##;
        let icon = from_svg(svg).unwrap();
        assert_eq!(pixels(&icon).len(), (SIZE * SIZE * 4) as usize);
        assert!(matches!(pixels(&icon)[..4], [254..=255, 0, 0, 127..=128]));

        let path = std::env::temp_dir().join(format!("winux-icon-{}.png", std::process::id()));
        image::RgbaImage::from_pixel(256, 256, image::Rgba([0, 0, 255, 255])).save(&path).unwrap();
        let icon = from_picture(&path);
        fs::remove_file(path).unwrap();
        assert_eq!(pixels(&icon.unwrap())[..4], [0, 0, 255, 255]);
    }

    #[test]
    fn unreadable_icons_are_skipped() {
        assert!(from_svg(b"not a drawing").is_none());
        assert!(from_picture(Path::new("/no/such/file")).is_none());
        start_symbol();
    }
}
