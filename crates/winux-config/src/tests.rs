use std::{fs, path::PathBuf};

use super::*;

/// A path in a fresh directory of its own.
fn file(name: &str, text: Option<&str>) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("winux-config-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    if let Some(text) = text {
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("config.toml"), text).unwrap();
    }
    dir.join("config.toml")
}

#[test]
fn a_missing_file_means_defaults() {
    assert_eq!(Config::load(&file("missing", None)).unwrap(), Config::default());
}

#[test]
fn reads_values_and_keeps_defaults_for_the_rest() {
    let path = file(
        "values",
        Some(
            "[taskbar]\nalignment = \"left\"\npinned = [\"code\"]\n[wallpaper]\ncolor = \"#102030\"\n",
        ),
    );
    let config = Config::load(&path).unwrap();
    assert_eq!(config.taskbar.alignment, Alignment::Left);
    assert_eq!(config.taskbar.pinned, ["code"]);
    assert_eq!(config.wallpaper.color, Color([0x10, 0x20, 0x30]));
    assert_eq!(config.wallpaper.image, None);
}

#[test]
fn mistakes_are_reported_with_their_place() {
    for text in ["[taskbar\n", "[taskbar]\nalignment = \"middle\"\n", "[taskbar]\npined = []\n"] {
        let message = Config::load(&file("mistake", Some(text))).unwrap_err().to_string();
        assert!(message.contains("line"), "{message}");
    }
    assert!(Config::load(&file("color", Some("[wallpaper]\ncolor = \"#12é45\"\n"))).is_err());
}

/// Every program is installed except `gone`.
fn installed(id: &str) -> bool {
    id != "gone"
}

#[test]
fn pinning_keeps_the_rest_of_the_file() {
    let text =
        "# mine\n[taskbar]\nalignment = \"left\" # not centered\npinned = [\"gone\", \"a\"]\n";
    let path = file("pinning", Some(text));
    assert_eq!(save_pin(&path, "b", true, installed).unwrap(), ["gone", "a", "b"]);
    let saved = fs::read_to_string(&path).unwrap();
    assert!(
        saved.starts_with("# mine\n[taskbar]\nalignment = \"left\" # not centered\n"),
        "{saved}"
    );
    assert_eq!(save_pin(&path, "a", false, installed).unwrap(), ["gone", "b"]);
    assert_eq!(Config::load(&path).unwrap().taskbar.pinned, ["gone", "b"]);
}

#[test]
fn pinning_starts_from_the_installed_defaults() {
    let path = file("create", None);
    let pinned = save_pin(&path, "a", true, |id| id == "firefox" || id == "a").unwrap();
    assert_eq!(pinned, ["firefox", "a"]);
    assert_eq!(Config::load(&path).unwrap().taskbar.pinned, pinned);
}

#[test]
fn pinning_does_not_overwrite_a_file_with_a_mistake() {
    for text in ["[taskbar\n", "[taskbar]\npinned = [\"mine\"]\nalignment = \"middle\"\n"] {
        let path = file("broken", Some(text));
        assert!(save_pin(&path, "a", true, installed).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }
}

#[test]
fn changes_keep_comments_and_other_values() {
    let text = "# mine\n[taskbar]\nalignment = \"left\" # not centered\npinned = [\"a\"]\n";
    let path = file("changes", Some(text));
    save_alignment(&path, Alignment::Center).unwrap();
    let image = Some("/a b/\"c\".png".into());
    let wallpaper = Wallpaper { image, color: Color([1, 2, 255]) };
    save_wallpaper(&path, &wallpaper).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.starts_with(&text.replace("\"left\"", "\"center\"")), "{saved}");
    assert_eq!(Config::load(&path).unwrap().wallpaper, wallpaper);
    save_wallpaper(&path, &Wallpaper::default()).unwrap();
    assert_eq!(Config::load(&path).unwrap().wallpaper, Wallpaper::default());
}

#[test]
fn transparency_can_be_switched() {
    let path = file("transparency", Some("# mine\ntaskbar.pinned = []\n"));
    assert!(Config::load(&path).unwrap().appearance.transparency);
    for on in [false, true] {
        save_transparency(&path, on).unwrap();
        assert_eq!(Config::load(&path).unwrap().appearance.transparency, on);
    }
    assert!(fs::read_to_string(&path).unwrap().starts_with("# mine"));
}

#[test]
fn a_city_can_be_saved_and_removed() {
    let path = file("city", Some("# mine\n[weather]\ncity = \"Porto\" # home\n"));
    save_city(&path, " São Paulo ").unwrap();
    assert_eq!(Config::load(&path).unwrap().weather.city.as_deref(), Some("São Paulo"));
    assert!(fs::read_to_string(&path).unwrap().ends_with("\"São Paulo\" # home\n"));
    save_city(&path, " ").unwrap();
    assert_eq!(Config::load(&path).unwrap(), Config::default());
    assert!(fs::read_to_string(&path).unwrap().starts_with("# mine"));
}

#[test]
fn changes_of_the_file_are_reported() {
    use std::{sync::mpsc, time::Duration};
    let path = file("watch", None);
    let (send, changes) = mpsc::channel();
    watch(path.clone(), Config::default(), move |config| {
        send.send(config.taskbar.alignment).unwrap()
    })
    .unwrap();
    save_alignment(&path, Alignment::Left).unwrap();
    let wait = Duration::from_secs(5);
    assert_eq!(changes.recv_timeout(wait), Ok(Alignment::Left));
    // A mistake changes nothing, and neither does another file.
    fs::write(&path, "[taskbar").unwrap();
    fs::write(path.with_extension("other"), "").unwrap();
    assert!(changes.recv_timeout(Duration::from_millis(400)).is_err());
    fs::remove_file(&path).unwrap();
    assert_eq!(changes.recv_timeout(wait), Ok(Alignment::Center));
}

#[test]
fn changes_of_folders_and_links_are_noticed() {
    use std::{os::unix::fs::symlink, sync::mpsc, time::Duration};
    let path = file("links", None);
    let dir = path.with_extension("dir");
    let _ = fs::remove_dir_all(&dir);
    let link = dir.join("config.toml");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "taskbar.alignment = \"left\"").unwrap();
    let (send, changes) = mpsc::channel();
    watch(link.clone(), Config::default(), move |config| {
        send.send(config.taskbar.alignment).unwrap();
    })
    .unwrap();
    let wait = Duration::from_secs(5);
    let next = || changes.recv_timeout(wait).unwrap();
    symlink(&path, &link).unwrap();
    assert_eq!(next(), Alignment::Left);
    save_alignment(&path, Alignment::Center).unwrap();
    assert_eq!(next(), Alignment::Center);
    fs::remove_dir_all(&dir).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    save_alignment(&link, Alignment::Left).unwrap();
    assert_eq!(next(), Alignment::Left);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn links_and_permissions_stay() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let path = file("target", None);
    let link = path.with_extension("link");
    let _ = fs::remove_file(&link);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    symlink(path.file_name().unwrap(), &link).unwrap();
    save_alignment(&link, Alignment::Left).unwrap();
    assert!(link.is_symlink());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    save_alignment(&link, Alignment::Center).unwrap();
    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(Config::load(&path).unwrap().taskbar.alignment, Alignment::Center);
    fs::remove_file(link).unwrap();
}

#[test]
fn writers_do_not_undo_each_other() {
    let path = file("together", None);
    let pin = |name: &'static str| {
        let path = path.clone();
        std::thread::spawn(move || {
            for number in 0..20 {
                save_pin(&path, &format!("{name}{number}"), true, installed).unwrap();
            }
        })
    };
    for thread in [pin("a"), pin("b")] {
        thread.join().unwrap();
    }
    let pinned = Config::load(&path).unwrap().taskbar.pinned;
    let ours = pinned.iter().filter(|id| id.starts_with(['a', 'b']) && id.len() <= 3);
    assert_eq!(ours.count(), 40);
}
