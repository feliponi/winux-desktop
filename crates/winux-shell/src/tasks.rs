//! What the taskbar shows and what a click does, without any drawing.

use winux_apps::{App, find_for_window};

/// An open window.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Window {
    /// Increases with every new window.
    pub id: u64,
    pub app_id: String,
    pub title: String,
    pub active: bool,
    pub minimized: bool,
}

/// One button: an application that is pinned, has windows, or both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// The application's id, or the name its windows have if it is unknown.
    pub id: String,
    pub known: bool,
    pub pinned: bool,
    /// In the order they were opened.
    pub windows: Vec<Window>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    Launch,
    Activate(u64),
    Minimize(u64),
    /// Several windows: let the user choose.
    List,
}

/// Pinned applications in their order, then other open ones in the order they were opened.
pub fn items(pinned: &[String], apps: &[App], windows: &[Window]) -> Vec<Item> {
    let mut items: Vec<Item> = Vec::new();
    for id in pinned {
        if apps.iter().any(|app| app.id == *id) && !items.iter().any(|item| item.id == *id) {
            items.push(Item { id: id.clone(), known: true, pinned: true, windows: Vec::new() });
        }
    }
    for window in windows {
        let app = find_for_window(apps, &window.app_id);
        let id = app.map_or(&window.app_id, |app| &app.id);
        let index = items.iter().position(|item| item.id == *id).unwrap_or_else(|| {
            items.push(Item {
                id: id.clone(),
                known: app.is_some(),
                pinned: false,
                windows: Vec::new(),
            });
            items.len() - 1
        });
        items[index].windows.push(window.clone());
    }
    items
}

impl Item {
    pub fn active(&self) -> bool {
        self.windows.iter().any(|window| window.active)
    }

    pub fn click(&self) -> Click {
        match self.windows.as_slice() {
            [] => Click::Launch,
            [window] if window.active => Click::Minimize(window.id),
            [window] => Click::Activate(window.id),
            _ => Click::List,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str) -> App {
        App { id: id.into(), name: id.into(), visible: true, ..App::default() }
    }

    fn window(id: u64, app_id: &str) -> Window {
        Window { id, app_id: app_id.into(), ..Window::default() }
    }

    fn summary(items: &[Item]) -> Vec<(&str, bool, Vec<u64>)> {
        items
            .iter()
            .map(|item| {
                let windows = item.windows.iter().map(|window| window.id).collect();
                (item.id.as_str(), item.pinned, windows)
            })
            .collect()
    }

    #[test]
    fn pinned_and_open_applications_are_merged() {
        let apps = [app("org.x.Files"), app("firefox"), app("gimp"), app("mail")];
        let pinned = ["firefox".into(), "org.x.Files".into()];
        let windows = [window(1, "gimp"), window(2, "files"), window(3, "gimp"), window(4, "odd")];
        assert_eq!(
            summary(&items(&pinned, &apps, &windows)),
            [
                ("firefox", true, vec![]),
                ("org.x.Files", true, vec![2]),
                ("gimp", false, vec![1, 3]),
                ("odd", false, vec![4]),
            ]
        );
    }

    #[test]
    fn pinned_applications_that_are_not_installed_are_skipped() {
        let found = items(&["gone".into(), "a".into(), "a".into()], &[app("a")], &[]);
        assert_eq!(summary(&found), [("a", true, vec![])]);
    }

    #[test]
    fn windows_without_a_name_get_one_button() {
        let found = items(&[], &[app("a")], &[window(1, ""), window(2, "")]);
        assert_eq!(summary(&found), [("", false, vec![1, 2])]);
        assert!(!found[0].known);
    }

    #[test]
    fn click_depends_on_the_windows() {
        let click = |windows: &[Window]| {
            Item { id: "a".into(), known: true, pinned: true, windows: windows.to_vec() }.click()
        };
        let active = Window { active: true, ..window(1, "a") };
        let minimized = Window { minimized: true, ..window(1, "a") };
        assert_eq!(click(&[]), Click::Launch);
        assert_eq!(click(&[window(1, "a")]), Click::Activate(1));
        assert_eq!(click(&[minimized]), Click::Activate(1));
        assert_eq!(click(std::slice::from_ref(&active)), Click::Minimize(1));
        assert_eq!(click(&[active, window(2, "a")]), Click::List);
    }
}
