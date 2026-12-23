//! User settings, kept in `~/.config/winux/config.toml`.

use std::{
    collections::BTreeMap,
    error::Error,
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

use rustix::fs::FlockOperation;
use serde::{Deserialize, Deserializer, de};
use toml_edit::{Array, DocumentMut, Item, Table, TableLike, Value};

mod watch;

pub use watch::watch;

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub appearance: Appearance,
    pub wallpaper: Wallpaper,
    pub taskbar: Taskbar,
    pub weather: Weather,
    /// By the name of the monitor, which the log of the compositor tells.
    pub screens: BTreeMap<String, Screen>,
}

/// What is not set is up to Winux.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Screen {
    /// Of the top left corner on the desktop that all screens share.
    pub position: Option<(i32, i32)>,
    pub scale: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Appearance {
    /// Lets what is behind the taskbar, menus and title bars shine through.
    pub transparency: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self { transparency: true }
    }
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

#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Weather {
    /// For forecasts when no other city is named, such as `Lisboa` or `Lisbon, Portugal`.
    pub city: Option<String>,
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
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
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
    pub fn load(path: &Path) -> Result<Self> {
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
) -> Result<Vec<String>> {
    edit(path, "taskbar", |taskbar, config| {
        let mut list = config.taskbar.pinned;
        if !taskbar.contains_key("pinned") {
            list.retain(|id| is_installed(id));
        }
        list.retain(|other| other != id);
        if pinned {
            list.push(id.into());
        }
        set(taskbar, "pinned", list.iter().collect::<Array>());
        list
    })
}

pub fn save_alignment(path: &Path, alignment: Alignment) -> Result<()> {
    let name = match alignment {
        Alignment::Center => "center",
        Alignment::Left => "left",
    };
    edit(path, "taskbar", |taskbar, _| set(taskbar, "alignment", name))
}

pub fn save_wallpaper(path: &Path, wallpaper: &Wallpaper) -> Result<()> {
    let image = match &wallpaper.image {
        Some(image) => Some(image.to_str().ok_or("the path is not valid text")?),
        None => None,
    };
    let Color([red, green, blue]) = wallpaper.color;
    edit(path, "wallpaper", |table, _| {
        match image {
            Some(image) => set(table, "image", image),
            None => {
                table.remove("image");
            }
        }
        set(table, "color", format!("#{red:02x}{green:02x}{blue:02x}"));
    })
}

pub fn save_transparency(path: &Path, on: bool) -> Result<()> {
    edit(path, "appearance", |appearance, _| set(appearance, "transparency", on))
}

/// An empty name removes it.
pub fn save_city(path: &Path, city: &str) -> Result<()> {
    edit(path, "weather", |weather, _| match city.trim() {
        "" => drop(weather.remove("city")),
        city => set(weather, "city", city),
    })
}

/// Changes one table of the file and keeps the rest as the user wrote it.
fn edit<T>(
    path: &Path,
    table: &str,
    change: impl FnOnce(&mut dyn TableLike, Config) -> T,
) -> Result<T> {
    // Replace the file in one step: an interruption must not leave half of it. If it is a link,
    // keep the link and replace what it points to.
    let path = &resolve(path);
    let dir = path.parent().unwrap_or(Path::new("/"));
    fs::create_dir_all(dir)?;
    // The interface and the settings application must not undo each other's changes. Not every
    // file system can do this.
    let lock = File::open(dir)?;
    if let Err(err) = rustix::fs::flock(&lock, FlockOperation::LockExclusive) {
        tracing::debug!("cannot lock {}: {err}", dir.display());
    }
    let text = read(path)?;
    // With a mistake anywhere, the defaults are in use, and they must not replace what is there.
    let config = toml_edit::de::from_str(&text)?;
    let mut document: DocumentMut = text.parse()?;
    let item = document.entry(table).or_insert(Item::Table(Table::new()));
    let item = item.as_table_like_mut().ok_or_else(|| format!("`{table}` is not a table"))?;
    let result = change(item, config);

    let new = path.with_extension(format!("toml.{}", std::process::id()));
    let _ = fs::remove_file(&new);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    let old = fs::metadata(path).ok();
    if old.is_some() {
        options.mode(0o600);
    }
    let mut file = options.open(&new)?;
    file.write_all(document.to_string().as_bytes())?;
    if let Some(old) = old {
        file.set_permissions(old.permissions())?;
    }
    fs::rename(new, path)?;
    Ok(result)
}

/// Where a link leads, even if there is nothing yet.
fn resolve(path: &Path) -> PathBuf {
    let mut path = path.to_path_buf();
    // Links may go in circles.
    for _ in 0..8 {
        let Ok(target) = fs::read_link(&path) else { break };
        path = path.parent().unwrap_or(Path::new("/")).join(target);
    }
    path
}

/// Keeps a comment behind the old value.
fn set(table: &mut dyn TableLike, key: &str, new: impl Into<Value>) {
    let mut new = new.into();
    if let Some(old) = table.get(key).and_then(Item::as_value) {
        *new.decor_mut() = old.decor().clone();
    }
    table.insert(key, Item::Value(new));
}

fn read(path: &Path) -> io::Result<String> {
    match fs::read_to_string(path) {
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(String::new()),
        result => result,
    }
}

#[cfg(test)]
mod tests;
