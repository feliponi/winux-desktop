//! Facts about this computer and this version.

use std::{env, fs};

/// Names and values, without those that could not be found out.
pub fn facts() -> Vec<(&'static str, String)> {
    let read = |path: &str| fs::read_to_string(path).ok();
    let system = read("/etc/os-release").and_then(|text| value(&text, "PRETTY_NAME=", '\n'));
    let kernel = read("/proc/sys/kernel/osrelease").map(|text| text.trim().to_string());
    let processor = read("/proc/cpuinfo").and_then(|text| value(&text, "model name\t: ", '\n'));
    let memory = read("/proc/meminfo").and_then(|text| {
        let kilobytes: f64 = value(&text, "MemTotal:", 'k')?.parse().ok()?;
        Some(format!("{:.1} GiB", kilobytes / 1024.0 / 1024.0))
    });
    let facts = [
        ("Winux", Some(env!("CARGO_PKG_VERSION").to_string())),
        ("License", Some("GPL 3.0 or later".into())),
        ("System", system),
        ("Kernel", kernel),
        ("Processor", processor),
        ("Memory", memory),
        ("Settings file", winux_config::default_path().map(|path| path.display().to_string())),
    ];
    facts.into_iter().filter_map(|(name, value)| Some((name, value?))).collect()
}

/// What follows a name, up to some character.
fn value(text: &str, name: &str, end: char) -> Option<String> {
    let start = if text.starts_with(name) { 0 } else { text.find(&format!("\n{name}"))? + 1 };
    let value = text[start + name.len()..].split(end).next()?;
    Some(value.trim().trim_matches('"').to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_found_by_their_whole_name() {
        let text = "NAME=\"Ubuntu\"\nPRETTY_NAME=\"Ubuntu 26.04 LTS\"\nID=ubuntu\n";
        assert_eq!(value(text, "NAME=", '\n').unwrap(), "Ubuntu");
        assert_eq!(value(text, "PRETTY_NAME=", '\n').unwrap(), "Ubuntu 26.04 LTS");
        assert_eq!(value(text, "TTY_NAME=", '\n'), None);
        assert_eq!(value("MemTotal:       16 kB\n", "MemTotal:", 'k').unwrap(), "16");
    }
}
