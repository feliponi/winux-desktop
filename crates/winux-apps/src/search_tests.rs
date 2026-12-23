use super::*;

fn app(id: &str, name: &str, keywords: &[&str]) -> App {
    App {
        id: id.into(),
        name: name.into(),
        keywords: keywords.iter().map(ToString::to_string).collect(),
        command: vec![format!("/usr/bin/{}", id.rsplit('.').next().unwrap().to_lowercase())],
        visible: true,
        ..App::default()
    }
}

fn names(apps: &[App], query: &str) -> Vec<String> {
    search(apps, query).into_iter().map(|app| app.name.clone()).collect()
}

#[test]
fn best_matches_come_first() {
    let apps = [
        app("a", "LibreOffice Writer", &[]),
        app("b", "Rewriter", &[]),
        app("c", "Writer", &[]),
        app("d", "Notes", &["writer"]),
    ];
    assert_eq!(names(&apps, "writ"), ["Writer", "LibreOffice Writer", "Rewriter", "Notes"]);
}

#[test]
fn ignores_case_and_accents() {
    let apps = [app("a", "Configurações", &[]), app("b", "Música", &[])];
    assert_eq!(names(&apps, "CONFIGURACOES"), ["Configurações"]);
    assert_eq!(names(&apps, "músi"), ["Música"]);
}

#[test]
fn every_word_has_to_match() {
    let apps = [app("a", "Visual Studio Code", &["editor"]), app("b", "Visual Paint", &[])];
    assert_eq!(names(&apps, "code visual"), ["Visual Studio Code"]);
    assert_eq!(names(&apps, "visual editor"), ["Visual Studio Code"]);
    assert!(names(&apps, "visual zebra").is_empty());
}

#[test]
fn finds_programs_by_command_name() {
    assert_eq!(names(&[app("org.gnome.Nautilus", "Files", &[])], "nautilus"), ["Files"]);
}

#[test]
fn an_empty_query_lists_everything_by_name() {
    let mut hidden = app("h", "Hidden", &[]);
    hidden.visible = false;
    let apps = [app("b", "beta", &[]), hidden, app("a", "Álpha", &[]), app("c", "Gamma", &[])];
    assert_eq!(names(&apps, " "), ["Álpha", "beta", "Gamma"]);
    assert!(names(&apps, "hidden").is_empty());
}

#[test]
fn windows_are_matched_to_their_application() {
    let mut code = app("code", "Visual Studio Code", &[]);
    code.wm_class = Some("Code".into());
    let mut helper = app("code-url-handler", "Code URL Handler", &[]);
    helper.wm_class = Some("Code".into());
    helper.visible = false;
    let apps = [
        helper,
        code,
        app("org.gnome.Nautilus", "Files", &[]),
        app("firefox_firefox", "Firefox", &[]),
        app("libreoffice-writer", "Writer", &[]),
        app("gimp", "GIMP", &[]),
    ];
    let id = |window: &str| find_for_window(&apps, window).map(|app| app.id.as_str());
    assert_eq!(id("firefox_firefox"), Some("firefox_firefox"));
    assert_eq!(id("Code"), Some("code"));
    assert_eq!(id("org.gnome.nautilus"), Some("org.gnome.Nautilus"));
    assert_eq!(id("nautilus"), Some("org.gnome.Nautilus"));
    assert_eq!(id("firefox"), Some("firefox_firefox"));
    assert_eq!(id("Gimp-2.10"), Some("gimp"));
    assert_eq!(id("unknown"), None);
    assert_eq!(id(""), None);
}
