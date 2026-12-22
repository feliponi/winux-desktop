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

#[test]
fn pinning_keeps_the_rest_of_the_file() {
    let text = "# mine\n[taskbar]\nalignment = \"left\" # not centered\n";
    let path = file("pinning", Some(text));
    save_pinned(&path, &["a".into(), "b".into()]).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.starts_with(text), "{saved}");
    assert_eq!(Config::load(&path).unwrap().taskbar.pinned, ["a", "b"]);
}

#[test]
fn pinning_creates_the_file() {
    let path = file("create", None);
    save_pinned(&path, &["a".into()]).unwrap();
    assert_eq!(Config::load(&path).unwrap().taskbar.pinned, ["a"]);
}

#[test]
fn pinning_does_not_overwrite_a_broken_file() {
    let path = file("broken", Some("[taskbar\n"));
    assert!(save_pinned(&path, &["a".into()]).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "[taskbar\n");
}
