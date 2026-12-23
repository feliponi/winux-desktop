use std::{fs, path::Path};

use super::*;

fn parse_app(text: &str) -> Option<App> {
    parse("test", Path::new("/x/test.desktop"), text, &["pt_BR".into(), "pt".into()])
}

fn entry(lines: &str) -> String {
    format!("[Desktop Entry]\nType=Application\nName=Test\nExec=test\n{lines}")
}

#[test]
fn reads_the_main_group_only() {
    let text = "# comment\n[Desktop Entry]\nType=Application\nName=Files\nExec=files %U\n\
                Icon=folder\nKeywords=disk;folder;\n\n[Desktop Action new]\nName=New\nExec=other\n";
    let app = parse_app(text).unwrap();
    assert_eq!((app.name.as_str(), app.icon.as_deref()), ("Files", Some("folder")));
    assert_eq!(app.command, ["files"]);
    assert_eq!(app.keywords, ["disk", "folder"]);
    assert!(app.visible);
}

#[test]
fn prefers_the_most_specific_language() {
    assert_eq!(parse_app(&entry("Name[pt]=Teste\n")).unwrap().name, "Teste");
    let both = entry("Name[pt_BR]=Teste BR\nName[pt]=Teste\nName[de]=Prüfung\n");
    assert_eq!(parse_app(&both).unwrap().name, "Teste BR");
}

#[test]
fn hides_what_is_not_for_this_desktop() {
    for line in ["NoDisplay=true", "OnlyShowIn=GNOME;Unity;", "NotShowIn=KDE;Winux;"] {
        assert!(!parse_app(&entry(line)).unwrap().visible, "{line}");
    }
    for line in ["OnlyShowIn=GNOME;Winux;", "NotShowIn=KDE;", "NoDisplay=false"] {
        assert!(parse_app(&entry(line)).unwrap().visible, "{line}");
    }
    assert!(!parse_app(&entry("TryExec=/no/such/program")).unwrap().visible);
    assert!(parse_app(&entry("TryExec=sh")).unwrap().visible);
}

#[test]
fn ignores_what_cannot_be_started() {
    assert_eq!(parse_app("[Desktop Entry]\nType=Link\nName=A\nExec=a\n"), None);
    assert_eq!(parse_app("[Desktop Entry]\nType=Application\nName=A\n"), None);
    assert_eq!(parse_app("[Desktop Entry]\nType=Application\nExec=a\n"), None);
    assert_eq!(parse_app("not a desktop file"), None);
    assert_eq!(parse_app(""), None);
}

#[test]
fn splits_commands_with_quotes_and_field_codes() {
    let command = |exec: &str| {
        parse_app(&format!("[Desktop Entry]\nType=Application\nName=My App\nIcon=ico\nExec={exec}"))
            .map(|app| app.command)
    };
    let words = |words: &[&str]| Some(words.iter().map(ToString::to_string).collect::<Vec<_>>());
    assert_eq!(command("app --new %u --end"), words(&["app", "--new", "--end"]));
    assert_eq!(command(r#""/opt/My App/run" -x"#), words(&["/opt/My App/run", "-x"]));
    assert_eq!(
        command(r#"sh -c "echo \\"hi\\" \\$HOME""#),
        words(&["sh", "-c", "echo \"hi\" $HOME"])
    );
    assert_eq!(command("app %i %c 100%%"), words(&["app", "--icon", "ico", "My App", "100%"]));
    assert_eq!(command("app --file=%f"), words(&["app", "--file="]));
    assert_eq!(command("%U"), None);
    assert_eq!(command("app \"unclosed"), None);
}

#[test]
fn earlier_directories_override_later_ones() {
    let root = std::env::temp_dir().join(format!("winux-apps-{}", std::process::id()));
    let (user, system) = (root.join("user"), root.join("system"));
    let write = |dir: &Path, name: &str, text: &str| {
        let path = dir.join("applications").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write(&system, "a.desktop", &entry(""));
    write(&system, "b.desktop", &entry(""));
    write(&system, "kde/c.desktop", &entry(""));
    write(&system, "notes.txt", "x");
    write(&user, "a.desktop", &entry("Name[pt]=Mine"));
    write(&user, "b.desktop", "[Desktop Entry]\nHidden=true\n");
    let apps = load_with(&[user, system, root.join("missing")], &["pt".into()]);
    fs::remove_dir_all(&root).unwrap();
    let found: Vec<_> = apps.iter().map(|app| (app.id.as_str(), app.name.as_str())).collect();
    assert_eq!(found, [("a", "Mine"), ("kde-c", "Test")]);
}

#[test]
fn languages_from_the_environment_value() {
    assert_eq!(languages("pt_BR.UTF-8"), ["pt_BR", "pt"]);
    assert_eq!(languages("sr_RS@latin"), ["sr_RS", "sr"]);
    assert_eq!(languages("de"), ["de"]);
    assert!(languages("C.UTF-8").is_empty() && languages("").is_empty());
}

#[test]
fn recognizes_snaps() {
    assert!(parse_app(&entry("X-SnapInstanceName=test")).unwrap().snap);
    assert!(parse_app(&entry("").replace("Exec=test", "Exec=/snap/bin/test %u")).unwrap().snap);
    assert!(!parse_app(&entry("")).unwrap().snap);
}
