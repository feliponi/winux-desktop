//! User settings, kept in `~/.config/winux/config.toml`.

use std::{
    error::Error,
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Deserializer, de};
use toml_edit::{Array, DocumentMut, Item, Table, value};

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub wallpaper: Wallpaper,
    pub taskbar: Taskbar,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Wallpaper {
    /// Picture that fills the screen.
    pub image: Option<PathBuf>,
    /// Shown without a picture, or until it is loaded.
    pub color: Color,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Taskbar {
    pub alignment: Alignment,
    /// Application ids, which are the names of their `.desktop` files. Unknown ones are skipped.
    pub pinned: Vec<String>,
}

impl Default for Taskbar {
    fn default() -> Self {
        let pinned = [
            "firefox_firefox",
            "firefox",
            "google-chrome",
            "org.gnome.Nautilus",
            "org.gnome.Terminal",
            "com.microsoft.VSCode",
            "code",
        ];
        Self { alignment: Alignment::default(), pinned: pinned.map(Into::into).into() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Alignment {
    #[default]
    Center,
    Left,
}

/// Red, green and blue; written as `#rrggbb`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color(pub [u8; 3]);

impl Default for Color {
    fn default() -> Self {
        Self([0x1b, 0x3a, 0x5c])
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.strip_prefix('#')
            .filter(|digits| digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|digits| u32::from_str_radix(digits, 16).ok())
            .map(|number| {
                let [_, rgb @ ..] = number.to_be_bytes();
                Self(rgb)
            })
            .ok_or_else(|| de::Error::custom("expected a color such as \"#1b3a5c\""))
    }
}

/// Where the settings are, or `None` without a home directory.
pub fn default_path() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    let config = var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(Path::new(&var("HOME")?).join(".config")))?;
    Some(config.join("winux/config.toml"))
}

impl Config {
    /// Reads the settings. A missing file gives the defaults; a mistake in it is an error.
    pub fn load(path: &Path) -> Result<Self, Box<dyn Error>> {
        Ok(toml_edit::de::from_str(&read(path)?)?)
    }

    /// Like `load`, but falls back to the defaults and logs why.
    pub fn load_or_default(path: &Path) -> Self {
        Self::load(path).unwrap_or_else(|err| {
            tracing::warn!("using default settings, {} has a mistake: {err}", path.display());
            Self::default()
        })
    }
}

/// Pins or unpins one application, changes nothing else in the file, and returns the new list.
/// Without a list in the file, it starts from the default applications that are installed.
pub fn save_pin(
    path: &Path,
    id: &str,
    pinned: bool,
    is_installed: impl Fn(&str) -> bool,
) -> Result<Vec<String>, Box<dyn Error>> {
    let text = read(path)?;
    // With a mistake anywhere, the defaults are in use, and they must not replace the user's list.
    let mut list = toml_edit::de::from_str::<Config>(&text)?.taskbar.pinned;
    let mut document: DocumentMut = text.parse()?;
    let taskbar = document.entry("taskbar").or_insert(Item::Table(Table::new()));
    let taskbar = taskbar.as_table_like_mut().ok_or("`taskbar` is not a table")?;
    if !taskbar.contains_key("pinned") {
        list.retain(|id| is_installed(id));
    }
    list.retain(|other| other != id);
    if pinned {
        list.push(id.into());
    }
    taskbar.insert("pinned", value(list.iter().collect::<Array>()));

    // Replace the file in one step: an interruption must not leave half of it. If it is a link,
    // keep the link and replace what it points to.
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.into());
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let new = path.with_extension("toml.new");
    fs::write(&new, document.to_string())?;
    fs::rename(new, path)?;
    Ok(list)
}

fn read(path: &Path) -> io::Result<String> {
    match fs::read_to_string(path) {
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(String::new()),
        result => result,
    }
}

#[cfg(test)]
mod tests;
