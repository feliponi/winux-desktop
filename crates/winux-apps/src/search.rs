//! Finds applications by what the user types, and by the windows they open.

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::App;

/// Lower case without accents, so that `configuracoes` finds `Configurações`.
fn fold(text: &str) -> String {
    text.nfd().filter(|char| !is_combining_mark(*char)).flat_map(char::to_lowercase).collect()
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|char: char| !char.is_alphanumeric()).filter(|word| !word.is_empty())
}

/// Visible applications in which every word of the query occurs, the best matches first. An empty
/// query gives all of them by name.
pub fn search<'a>(apps: &'a [App], query: &str) -> Vec<&'a App> {
    let query = fold(query);
    let mut found: Vec<_> = apps
        .iter()
        .filter(|app| app.visible)
        .filter_map(|app| {
            let name = fold(&app.name);
            let rank = words(&query)
                .map(|word| rank(app, &name, word))
                .try_fold(0, |sum, rank| rank.map(|rank| sum + rank))?;
            Some((rank, name, app))
        })
        .collect();
    found.sort_by(|a, b| (a.0, &a.1, &a.2.id).cmp(&(b.0, &b.1, &b.2.id)));
    found.into_iter().map(|(_, _, app)| app).collect()
}

/// How well a word fits an application; lower is better.
fn rank(app: &App, name: &str, word: &str) -> Option<u32> {
    let starts = |text: &str| words(&fold(text)).any(|other| other.starts_with(word));
    if name.starts_with(word) {
        Some(0)
    } else if starts(name) {
        Some(1)
    } else if name.contains(word) {
        Some(2)
    } else if app.generic_name.iter().chain(&app.keywords).any(|text| starts(text))
        || fold(program(app)).starts_with(word)
    {
        Some(3)
    } else {
        None
    }
}

fn program(app: &App) -> &str {
    let path = app.command.first().map_or("", String::as_str);
    path.rsplit('/').next().unwrap_or(path)
}

/// The application that a window belongs to, given the name the window has (`app_id`, or the class
/// of an X11 window). Programs do not follow one rule here, so this tries several, the most
/// reliable first.
pub fn find_for_window<'a>(apps: &'a [App], window: &str) -> Option<&'a App> {
    if window.is_empty() {
        return None;
    }
    let same = |other: &str| other.eq_ignore_ascii_case(window);
    // `Gimp-2.10` is the window of `gimp`.
    let base =
        window.trim_end_matches(|char: char| char.is_ascii_digit() || matches!(char, '.' | '-'));
    let rules: [&dyn Fn(&App) -> bool; 6] = [
        &|app| app.id == window,
        &|app| app.wm_class.as_deref().is_some_and(same),
        &|app| same(&app.id),
        // `nautilus` is the window of `org.gnome.Nautilus`, `firefox` that of the snap
        // `firefox_firefox`.
        &|app| app.id.rsplit(['.', '_']).next().is_some_and(same),
        &|app| same(program(app)),
        &|app| !base.is_empty() && app.id.eq_ignore_ascii_case(base),
    ];
    rules.iter().find_map(|rule| {
        // Hidden entries such as URL handlers often share the window name of the real one.
        let mut matching = apps.iter().filter(|app| rule(app));
        let first = matching.next()?;
        Some(std::iter::once(first).chain(matching).find(|app| app.visible).unwrap_or(first))
    })
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
