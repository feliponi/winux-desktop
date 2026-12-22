//! Draws the picture behind everything.

use std::path::Path;

use image::{ImageReader, imageops::FilterType};
use winux_config::{Color, Wallpaper};

/// The wallpaper for a screen, four bytes per pixel in the order blue, green, red, unused.
pub fn draw(wallpaper: &Wallpaper, width: u32, height: u32) -> Vec<u8> {
    let picture = wallpaper.image.as_deref().and_then(|path| {
        fit(path, width, height)
            .inspect_err(|err| {
                tracing::warn!("could not load wallpaper {}: {err}", path.display());
            })
            .ok()
    });
    picture.unwrap_or_else(|| pattern(wallpaper.color, width, height))
}

/// Fills the screen with a picture, cutting off what has a different shape.
fn fit(path: &Path, width: u32, height: u32) -> image::ImageResult<Vec<u8>> {
    let picture = ImageReader::open(path)?.with_guessed_format()?.decode()?;
    let mut pixels = picture.resize_to_fill(width, height, FilterType::Triangle).into_rgba8();
    for pixel in pixels.pixels_mut() {
        let [red, green, blue, _] = pixel.0;
        pixel.0 = [blue, green, red, 255];
    }
    Ok(pixels.into_raw())
}

/// Our own default: wide waves in shades of one color.
fn pattern(Color(color): Color, width: u32, height: u32) -> Vec<u8> {
    // Bottom edge of each wave at the left, how far it swings, and its brightness.
    const WAVES: [(f32, f32, f32); 4] =
        [(0.30, 0.10, 1.45), (0.50, -0.14, 1.25), (0.72, 0.12, 1.05), (0.90, -0.08, 0.85)];
    let (w, h) = (width.max(1) as f32, height.max(1) as f32);
    let edges: Vec<[f32; WAVES.len()]> = (0..width)
        .map(|x| {
            let x = x as f32 / w;
            WAVES.map(|(edge, swing, _)| {
                (edge + swing * (x * 4.2 + edge * 9.0).sin() - 0.18 * (x - 0.5)) * h
            })
        })
        .collect();
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        let y = y as f32;
        let sky = 1.7 - 0.2 * y / h;
        for edges in &edges {
            let mut light = sky;
            for (edge, (_, _, wave)) in edges.iter().zip(WAVES) {
                // One pixel of blending avoids jagged edges.
                let cover = (y - edge + 0.5).clamp(0.0, 1.0);
                light += (wave - 0.35 * (y - edge) / h - light) * cover;
            }
            let shade = color.map(|part| (f32::from(part) * light.max(0.2)).min(255.0) as u8);
            pixels.extend([shade[2], shade[1], shade[0], 255]);
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picture_fills_the_screen_and_is_cut_at_the_sides() {
        let path = std::env::temp_dir().join(format!("winux-wallpaper-{}.png", std::process::id()));
        // Red, green and blue thirds; a square screen shows only the middle.
        image::RgbImage::from_fn(300, 100, |x, _| {
            image::Rgb([[255, 0, 0], [0, 255, 0], [0, 0, 255]][x as usize / 100])
        })
        .save(&path)
        .unwrap();
        let wallpaper = Wallpaper { image: Some(path.clone()), ..Wallpaper::default() };
        let square = draw(&wallpaper, 50, 50);
        let wide = draw(&wallpaper, 300, 100);
        std::fs::remove_file(path).unwrap();
        assert_eq!(square.len(), 50 * 50 * 4);
        assert_eq!(&square[25 * 50 * 4 + 25 * 4..][..4], [0, 255, 0, 255]);
        assert_eq!(&wide[..4], [0, 0, 255, 255], "red is the third byte");
    }

    #[test]
    fn a_missing_picture_falls_back_to_the_color() {
        let missing = Wallpaper { image: Some("/no/such/file".into()), ..Wallpaper::default() };
        assert_eq!(draw(&missing, 40, 30), draw(&Wallpaper::default(), 40, 30));
        assert_eq!(draw(&missing, 40, 30).len(), 40 * 30 * 4);
    }
}
