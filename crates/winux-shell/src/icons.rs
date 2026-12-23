//! Loads application icons as pictures of one size.

use std::{fs, path::Path, process::Command};

use iced::widget::image::Handle;
use image::{DynamicImage, ImageReader, Limits, RgbaImage, imageops::FilterType};
pub use winux_ui::symbol;
use winux_ui::{SIZE, from_svg};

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

/// The icon of our own settings application, until it is installed like others.
pub const SETTINGS: &str = "org.winux.Settings";

pub const GEAR: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
<path d="M32 5 V16 M32 48 V59 M5 32 H16 M48 32 H59 M13 13 L21 21 M43 43 L51 51 M13 51 L21 43 M43 21 L51 13" stroke="#4a5563" stroke-width="9" stroke-linecap="round"/>
<circle cx="32" cy="32" r="15" fill="#eef2f8" stroke="#4a5563" stroke-width="9"/></svg>"##;

/// In bytes.
const LARGEST: u64 = 16 << 20;

/// Finds and decodes an icon. Slow, so not for the interface's own thread.
pub fn load(name: &str, theme: &str) -> Option<Handle> {
    let Some(path) = winux_apps::find_icon(name, SIZE as u16, theme) else {
        return if name == SETTINGS { symbol(GEAR) } else { None };
    };
    // Programs may name any file for their notifications.
    let usable = fs::metadata(&path).is_ok_and(|it| it.is_file() && it.len() <= LARGEST);
    let icon = if !usable {
        None
    } else if path.extension().is_some_and(|extension| extension == "svg") {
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
    let mut picture = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(128 << 20);
    picture.limits(limits);
    Some(shrink(&picture.decode().ok()?))
}

/// From red, green, blue and opacity of each pixel.
pub fn from_pixels(width: u32, height: u32, pixels: Vec<u8>) -> Option<Handle> {
    Some(shrink(&RgbaImage::from_raw(width, height, pixels)?.into()))
}

fn shrink(picture: &DynamicImage) -> Handle {
    let pixels = picture.resize(SIZE, SIZE, FilterType::CatmullRom).into_rgba8();
    Handle::from_rgba(pixels.width(), pixels.height(), pixels.into_raw())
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
