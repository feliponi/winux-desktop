//! Reads icons as pictures of one size.

use std::{fs, path::Path, process::Command};

use image::{DynamicImage, ImageReader, Limits, RgbaImage, imageops::FilterType};
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg::{Options, Tree},
};

use crate::find_icon;

/// Red, green, blue and opacity of each pixel.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// In bytes.
const LARGEST: u64 = 16 << 20;

/// The icon theme chosen for the other applications of this user.
pub fn icon_theme() -> String {
    Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "icon-theme"])
        .output()
        .ok()
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|name| name.trim().trim_matches('\'').to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "hicolor".into())
}

/// Finds and decodes an icon. Slow, so not for a thread that has to answer quickly.
pub fn load_icon(name: &str, size: u32, theme: &str) -> Option<Picture> {
    let path = find_icon(name, size as u16, theme)?;
    // Programs may name any file for their notifications.
    let usable = fs::metadata(&path).is_ok_and(|it| it.is_file() && it.len() <= LARGEST);
    let icon = if !usable {
        None
    } else if path.extension().is_some_and(|extension| extension == "svg") {
        fs::read(&path).ok().and_then(|data| from_svg(&data, size))
    } else {
        from_file(&path, size)
    };
    if icon.is_none() {
        tracing::debug!("could not read icon {}", path.display());
    }
    icon
}

/// Draws an SVG in the middle of a square.
pub fn from_svg(data: &[u8], size: u32) -> Option<Picture> {
    let tree = Tree::from_data(data, &Options::default()).ok()?;
    let drawn = tree.size();
    let scale = size as f32 / drawn.width().max(drawn.height());
    let mut pixels = Pixmap::new(size, size)?;
    let (x, y) = (drawn.width() * scale, drawn.height() * scale);
    let transform = Transform::from_scale(scale, scale)
        .post_translate((size as f32 - x) / 2.0, (size as f32 - y) / 2.0);
    resvg::render(&tree, transform, &mut pixels.as_mut());
    let straight = pixels.pixels().iter().flat_map(|pixel| {
        let color = pixel.demultiply();
        [color.red(), color.green(), color.blue(), color.alpha()]
    });
    Some(Picture { width: size, height: size, pixels: straight.collect() })
}

fn from_file(path: &Path, size: u32) -> Option<Picture> {
    let mut picture = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(128 << 20);
    picture.limits(limits);
    Some(shrink(&picture.decode().ok()?, size))
}

/// Brings a picture that a program supplied to the size.
pub fn from_pixels(width: u32, height: u32, pixels: Vec<u8>, size: u32) -> Option<Picture> {
    Some(shrink(&RgbaImage::from_raw(width, height, pixels)?.into(), size))
}

fn shrink(picture: &DynamicImage, size: u32) -> Picture {
    let pixels = picture.resize(size, size, FilterType::CatmullRom).into_rgba8();
    Picture { width: pixels.width(), height: pixels.height(), pixels: pixels.into_raw() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawings_and_pictures_get_the_same_size() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="#ff0000" fill-opacity="0.5"/></svg>"##;
        let icon = from_svg(svg, 48).unwrap();
        assert_eq!((icon.width, icon.height, icon.pixels.len()), (48, 48, 48 * 48 * 4));
        assert!(matches!(icon.pixels[..4], [254..=255, 0, 0, 127..=128]));

        let path = std::env::temp_dir().join(format!("winux-icon-{}.png", std::process::id()));
        RgbaImage::from_pixel(256, 256, image::Rgba([0, 0, 255, 255])).save(&path).unwrap();
        let icon = from_file(&path, 48);
        fs::remove_file(path).unwrap();
        let icon = icon.unwrap();
        assert_eq!((icon.width, icon.height), (48, 48));
        assert_eq!(icon.pixels[..4], [0, 0, 255, 255]);
    }

    #[test]
    fn unreadable_icons_are_skipped() {
        assert!(from_svg(b"not a drawing", 48).is_none());
        assert!(from_file(Path::new("/no/such/file"), 48).is_none());
        assert!(from_pixels(2, 2, vec![0; 3], 48).is_none());
    }
}
