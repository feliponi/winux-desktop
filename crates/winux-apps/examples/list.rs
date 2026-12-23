//! Prints the applications found on this computer that match the given words, with their icons.

use std::time::Instant;

fn main() {
    let query = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    let start = Instant::now();
    let apps = winux_apps::load();
    let loaded = start.elapsed();
    let found = winux_apps::search(&apps, &query);
    for app in &found {
        let icon = app.icon.as_deref().and_then(|name| winux_apps::find_icon(name, 48, "Yaru"));
        let icon = icon.map_or("NO ICON".into(), |path| path.display().to_string());
        println!("{}\t{}\t{icon}\t{:?}", app.id, app.name, app.command);
    }
    println!(
        "{} of {}, loaded in {loaded:?}, total {:?}",
        found.len(),
        apps.len(),
        start.elapsed()
    );
}
