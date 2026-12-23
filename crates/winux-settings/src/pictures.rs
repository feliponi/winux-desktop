//! Finds pictures for the wallpaper and makes small previews of them.

use std::{
    env, fs,
    path::{Path, PathBuf},
};

use iced::widget::image::Handle;
use image::{ImageReader, imageops::FilterType};

/// Size of a preview in pixels.
const SIZE: (u32, u32) = (264, 164);
/// More than this nobody wants to look through here; there is a field for the path.
const MOST: usize = 60;
/// How deep folders are searched.
const DEPTH: usize = 2;

/// Pictures of the user and those that came with the system.
pub fn find() -> Vec<PathBuf> {
    let mut found = Vec::new();
    let system = ["/usr/share/backgrounds", "/usr/share/wallpapers"].map(PathBuf::from);
    for dir in user_dir().into_iter().chain(system) {
        collect(&dir, DEPTH, &mut found);
    }
    found
}

/// Where the user keeps pictures. The folder has a different name in every language.
fn user_dir() -> Option<PathBuf> {
    let home = PathBuf::from(env::var_os("HOME")?);
    let config = env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), Into::into);
    let named = fs::read_to_string(config.join("user-dirs.dirs")).ok();
    let named = named.and_then(|text| pictures_dir(&text, &home));
    Some(named.unwrap_or_else(|| home.join("Pictures")))
}

fn pictures_dir(text: &str, home: &Path) -> Option<PathBuf> {
    let line = text.lines().find_map(|line| line.trim().strip_prefix("XDG_PICTURES_DIR="))?;
    let path = line.trim().trim_matches('"');
    match path.strip_prefix("$HOME") {
        // Only the home itself: it is not set up, and there is too much in it.
        Some(rest) if rest.trim_matches('/').is_empty() => None,
        Some(rest) => Some(home.join(rest.trim_start_matches('/'))),
        None => Some(path.into()),
    }
}

fn collect(dir: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut paths: Vec<_> = entries.filter_map(|entry| Some(entry.ok()?.path())).collect();
    paths.sort();
    for path in paths {
        if found.len() >= MOST {
            return;
        }
        if path.is_dir() {
            if depth > 0 {
                collect(&path, depth - 1, found);
            }
        } else if is_picture(&path) && path.is_file() {
            found.push(path);
        }
    }
}

fn is_picture(path: &Path) -> bool {
    let extension = path.extension().and_then(|extension| extension.to_str());
    extension.is_some_and(|extension| {
        ["jpg", "jpeg", "png", "webp"].iter().any(|known| extension.eq_ignore_ascii_case(known))
    })
}

/// Slow for large pictures, so not for the thread that draws.
pub fn preview(path: &Path) -> Option<Handle> {
    let picture = ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let pixels = picture.resize_to_fill(SIZE.0, SIZE.1, FilterType::Triangle).into_rgba8();
    Some(Handle::from_rgba(SIZE.0, SIZE.1, pixels.into_raw()))
}

/// Whether the wallpaper can be read from this file, as far as its beginning tells.
pub fn check(path: &Path) -> Result<(), String> {
    if !path.is_file() {
        return Err("there is no such file".into());
    }
    let reader = ImageReader::open(path).and_then(ImageReader::with_guessed_format);
    let size = reader.map_err(|err| err.to_string())?.into_dimensions();
    size.map(|_| ()).map_err(|_| "this is not a JPEG, PNG or WebP picture".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_may_have_another_name() {
        let home = Path::new("/home/a");
        let read = |text| pictures_dir(text, home);
        let text = "# comment\nXDG_MUSIC_DIR=\"$HOME/M\"\nXDG_PICTURES_DIR=\"$HOME/Imagens\"\n";
        assert_eq!(read(text), Some("/home/a/Imagens".into()));
        assert_eq!(read("XDG_PICTURES_DIR=\"/data/Fotos\""), Some("/data/Fotos".into()));
        assert_eq!(read("XDG_PICTURES_DIR=\"$HOME/\""), None);
        assert_eq!(read(""), None);
    }

    #[test]
    fn finds_and_checks_pictures() {
        let dir = env::temp_dir().join(format!("winux-pictures-{}", std::process::id()));
        fs::create_dir_all(dir.join("more")).unwrap();
        let picture = dir.join("more/a.PNG");
        image::RgbImage::new(4, 4).save_with_format(&picture, image::ImageFormat::Png).unwrap();
        fs::write(dir.join("b.jpg"), "no picture").unwrap();
        fs::write(dir.join("notes.txt"), "").unwrap();
        let mut found = Vec::new();
        collect(&dir, 1, &mut found);
        assert_eq!(found, [dir.join("b.jpg"), picture.clone()]);
        assert!(preview(&picture).is_some() && preview(&found[0]).is_none());
        assert!(check(&picture).is_ok() && check(&found[0]).is_err());
        assert!(check(&dir.join("gone.png")).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
