//! Remembers the programs started last, one id per line, the latest first.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

const LIMIT: usize = 12;

/// Where the list is, or `None` without a home directory.
pub fn default_path() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    let state = var("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(Path::new(&var("HOME")?).join(".local/state")))?;
    Some(state.join("winux/recent"))
}

pub fn load(path: &Path) -> Vec<String> {
    match fs::read_to_string(path) {
        Ok(text) => text.lines().take(LIMIT).map(Into::into).collect(),
        Err(err) => {
            if err.kind() != io::ErrorKind::NotFound {
                tracing::warn!("could not read {}: {err}", path.display());
            }
            Vec::new()
        }
    }
}

/// Puts a program at the front.
pub fn add(list: &mut Vec<String>, id: &str) {
    list.retain(|other| other != id);
    list.insert(0, id.into());
    list.truncate(LIMIT);
}

pub fn save(path: &Path, list: &[String]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    // Replace the file in one step: an interruption must not leave half of it.
    let new = path.with_extension("new");
    fs::write(&new, list.join("\n"))?;
    fs::rename(new, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latest_first_without_repeats_and_limited() {
        let mut list = Vec::new();
        for id in ["a", "b", "a"] {
            add(&mut list, id);
        }
        assert_eq!(list, ["a", "b"]);
        (0..20).for_each(|number| add(&mut list, &number.to_string()));
        assert_eq!((list.len(), list[0].as_str()), (LIMIT, "19"));
    }

    #[test]
    fn survives_a_restart() {
        let dir = std::env::temp_dir().join(format!("winux-recent-{}", std::process::id()));
        let path = dir.join("winux/recent");
        assert!(load(&path).is_empty());
        save(&path, &["b".into(), "a".into()]).unwrap();
        assert_eq!(load(&path), ["b", "a"]);
        fs::remove_dir_all(dir).unwrap();
    }
}
