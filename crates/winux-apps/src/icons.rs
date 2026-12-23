use std::path::{Path, PathBuf};

/// Finds the picture file for an icon name, for a size in physical pixels. PNG is preferred, and
/// the result is remembered.
pub fn find_icon(name: &str, size: u16, theme: &str) -> Option<PathBuf> {
    if name.starts_with('/') {
        return Path::new(name).is_file().then(|| name.into());
    }
    // Some entries wrongly include the file extension.
    let name = [".png", ".svg", ".xpm"]
        .iter()
        .find_map(|extension| name.strip_suffix(extension))
        .unwrap_or(name);
    freedesktop_icons::lookup(name).with_size(size).with_theme(theme).with_cache().find()
}
