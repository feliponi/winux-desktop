//! Which keyboard layout to use.

use std::fs;

use smithay::input::keyboard::XkbConfig;

/// Where systems keep the layout for graphical sessions: Debian and Ubuntu, then others with a recent systemd.
const FILES: [&str; 2] = ["/etc/default/keyboard", "/etc/vconsole.conf"];

#[derive(Debug, Default, PartialEq)]
pub struct Layout {
    model: String,
    layout: String,
    variant: String,
    options: String,
}

impl Layout {
    /// That of the system. Without one the keyboard library decides, which also reads `XKB_DEFAULT_LAYOUT`.
    pub fn of_system() -> Self {
        if std::env::var_os("XKB_DEFAULT_LAYOUT").is_some() {
            return Self::default();
        }
        let files = FILES.iter().filter_map(|path| fs::read_to_string(path).ok());
        files.map(|text| Self::parse(&text)).find(|it| !it.layout.is_empty()).unwrap_or_default()
    }

    fn parse(text: &str) -> Self {
        let mut found = Self::default();
        for (name, value) in text.lines().filter_map(|line| line.trim().split_once('=')) {
            let value = value.trim().trim_matches(['"', '\'']).to_string();
            match name {
                "XKBMODEL" => found.model = value,
                "XKBLAYOUT" => found.layout = value,
                "XKBVARIANT" => found.variant = value,
                "XKBOPTIONS" => found.options = value,
                _ => {}
            }
        }
        found
    }

    pub fn config(&self) -> XkbConfig<'_> {
        XkbConfig {
            rules: "",
            model: &self.model,
            layout: &self.layout,
            variant: &self.variant,
            options: (!self.options.is_empty()).then(|| self.options.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_layout_of_the_system() {
        let text = "# A comment = with a sign\nXKBMODEL=\"pc105\"\nXKBLAYOUT=us\nXKBVARIANT='intl'\nXKBOPTIONS=\"\"\nBACKSPACE=\"guess\"\n";
        let layout = Layout::parse(text);
        let wanted = ("pc105", "us", "intl", "");
        assert_eq!((&*layout.model, &*layout.layout, &*layout.variant, &*layout.options), wanted);
        assert_eq!(layout.config().options, None);
        assert_eq!(Layout::parse("KEYMAP=de\n"), Layout::default());
    }
}
