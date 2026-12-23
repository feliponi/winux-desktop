//! Reads `.desktop` files, as described in the freedesktop.org Desktop Entry Specification.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

/// Our name in `OnlyShowIn` and `XDG_CURRENT_DESKTOP`.
pub const DESKTOP_NAME: &str = "Winux";

/// An application that can be started.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct App {
    /// File name without `.desktop`.
    pub id: String,
    pub name: String,
    pub generic_name: Option<String>,
    pub keywords: Vec<String>,
    /// Icon name, or the path of a picture.
    pub icon: Option<String>,
    /// Program and arguments, without placeholders for files.
    pub command: Vec<String>,
    pub working_dir: Option<PathBuf>,
    pub terminal: bool,
    /// Whether it is a snap package.
    pub snap: bool,
    /// The name its windows have, if different from `id`.
    pub wm_class: Option<String>,
    /// Whether it belongs in menus. Hidden applications still identify windows.
    pub visible: bool,
}

/// Directories with application data, the most important first.
pub fn data_dirs() -> Vec<PathBuf> {
    let var = |name| std::env::var(name).ok().filter(|value| !value.is_empty());
    let user = var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(Path::new(&var("HOME")?).join(".local/share")));
    let system = var("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    user.into_iter().chain(system.split(':').map(PathBuf::from)).collect()
}

/// Loads all applications, in no particular order, with names in the user's language.
pub fn load() -> Vec<App> {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
        .unwrap_or_default();
    load_with(&data_dirs(), &languages(&locale))
}

fn load_with(dirs: &[PathBuf], languages: &[String]) -> Vec<App> {
    let mut seen = HashSet::new();
    let mut apps = Vec::new();
    for dir in dirs {
        let mut files = Vec::new();
        collect(&dir.join("applications"), String::new(), &mut files);
        files.sort();
        for (id, path) in files {
            // Also a deleted entry (`Hidden=true`) hides those of the same name further down.
            if seen.insert(id.clone())
                && let Ok(text) = fs::read_to_string(&path)
            {
                apps.extend(parse(&id, &path, &text, languages));
            }
        }
    }
    apps
}

fn collect(dir: &Path, prefix: String, files: &mut Vec<(String, PathBuf)>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        // Not following links to directories avoids endless loops.
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            collect(&path, format!("{prefix}{name}-"), files);
        } else if let Some(name) = name.strip_suffix(".desktop") {
            files.push((format!("{prefix}{name}"), path));
        }
    }
}

/// `pt_BR.UTF-8` gives `pt_BR` and `pt`.
fn languages(locale: &str) -> Vec<String> {
    let name = locale.split(['.', '@']).next().unwrap_or_default();
    if matches!(name, "" | "C" | "POSIX") {
        return Vec::new();
    }
    let mut languages = vec![name.to_string()];
    if let Some((language, _)) = name.split_once('_') {
        languages.push(language.to_string());
    }
    languages
}

fn parse(id: &str, path: &Path, text: &str, languages: &[String]) -> Option<App> {
    let entry = Entry::main_group(text);
    if entry.get("Type") != Some("Application") || entry.is("Hidden") {
        return None;
    }
    let name = unescape(entry.localized("Name", languages)?);
    let icon = entry.get("Icon").filter(|icon| !icon.is_empty()).map(unescape);
    let command = split_command(&unescape(entry.get("Exec")?), icon.as_deref(), &name, path)?;
    let shown_here = match entry.get("OnlyShowIn") {
        Some(desktops) => desktops.split(';').any(|desktop| desktop == DESKTOP_NAME),
        None => !entry
            .get("NotShowIn")
            .is_some_and(|desktops| desktops.split(';').any(|desktop| desktop == DESKTOP_NAME)),
    };
    let installed = entry.get("TryExec").is_none_or(is_program);
    Some(App {
        id: id.into(),
        generic_name: entry.localized("GenericName", languages).map(unescape),
        keywords: entry
            .localized("Keywords", languages)
            .map(|list| list.split(';').filter(|word| !word.is_empty()).map(unescape).collect())
            .unwrap_or_default(),
        working_dir: entry.get("Path").filter(|path| !path.is_empty()).map(PathBuf::from),
        terminal: entry.is("Terminal"),
        snap: entry.get("X-SnapInstanceName").is_some() || command[0].starts_with("/snap/bin/"),
        wm_class: entry.get("StartupWMClass").filter(|class| !class.is_empty()).map(unescape),
        visible: shown_here && installed && !entry.is("NoDisplay"),
        name,
        icon,
        command,
    })
}

/// The keys of the `[Desktop Entry]` group.
struct Entry<'a>(HashMap<&'a str, &'a str>);

impl<'a> Entry<'a> {
    fn main_group(text: &'a str) -> Self {
        let lines = text
            .lines()
            .skip_while(|line| line.trim_end() != "[Desktop Entry]")
            .skip(1)
            .take_while(|line| !line.starts_with('['))
            .filter(|line| !line.starts_with('#'));
        Self(
            lines
                .filter_map(|line| line.split_once('='))
                .map(|(key, value)| (key.trim(), value.trim()))
                .collect(),
        )
    }

    fn get(&self, key: &str) -> Option<&'a str> {
        self.0.get(key).copied()
    }

    fn is(&self, key: &str) -> bool {
        self.get(key) == Some("true")
    }

    fn localized(&self, key: &str, languages: &[String]) -> Option<&'a str> {
        languages
            .iter()
            .find_map(|language| self.get(&format!("{key}[{language}]")))
            .or_else(|| self.get(key))
    }
}

fn unescape(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(char) = chars.next() {
        if char != '\\' {
            result.push(char);
            continue;
        }
        match chars.next() {
            Some('s') => result.push(' '),
            Some('n') => result.push('\n'),
            Some('t') => result.push('\t'),
            Some('r') => result.push('\r'),
            Some('\\') => result.push('\\'),
            Some(other) => result.extend(['\\', other]),
            None => result.push('\\'),
        }
    }
    result
}

/// Splits an `Exec` value into words. Placeholders for files are dropped, since we open none.
fn split_command(exec: &str, icon: Option<&str>, name: &str, path: &Path) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut chars = exec.chars().peekable();
    loop {
        while chars.next_if(|char| char.is_whitespace()).is_some() {}
        if chars.peek().is_none() {
            break;
        }
        let (mut word, mut quoted, mut placeholder) = (String::new(), false, false);
        while let Some(char) = chars.next_if(|char| quoted || !char.is_whitespace()) {
            match char {
                '"' => quoted = !quoted,
                '\\' if quoted => word.push(chars.next()?),
                '%' => match chars.next()? {
                    '%' => word.push('%'),
                    'c' => word.push_str(name),
                    'k' => word.push_str(&path.to_string_lossy()),
                    'i' => {
                        placeholder = true;
                        words.extend(icon.iter().flat_map(|icon| ["--icon", icon]).map(Into::into));
                    }
                    _ => placeholder = true,
                },
                other => word.push(other),
            }
        }
        if quoted {
            return None;
        }
        if !(placeholder && word.is_empty()) {
            words.push(word);
        }
    }
    words.first().is_some_and(|program| !program.is_empty()).then_some(words)
}

fn is_program(name: &str) -> bool {
    if name.contains('/') {
        return Path::new(name).is_file();
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).any(|dir| dir.join(name).is_file())
}

#[cfg(test)]
#[path = "entry_tests.rs"]
mod tests;
