//! Tells when the settings file changes.

use std::{
    collections::HashSet,
    ffi::OsString,
    fs, io,
    mem::MaybeUninit,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use rustix::fs::inotify::{self, CreateFlags, WatchFlags};

use crate::Config;

/// Editors change a file in several steps. Wait for this long until they are done.
const SETTLED: Duration = Duration::from_millis(100);

/// Reports the settings after each change of the file, from a thread of its own. A file with a
/// mistake is not reported, so that what was there before stays in use.
pub fn watch(path: PathBuf, report: impl Fn(Config) + Send + 'static) -> io::Result<()> {
    let changes = inotify::init(CreateFlags::CLOEXEC)?;
    let mut names = HashSet::<OsString>::new();
    // Most programs replace a file instead of writing into it, so watch the folder. If the file is
    // a link, there are two that matter.
    let target = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
    for path in [&path, &target] {
        let dir = path.parent().unwrap_or(Path::new("/"));
        fs::create_dir_all(dir)?;
        let kinds = WatchFlags::CLOSE_WRITE
            | WatchFlags::MOVED_TO
            | WatchFlags::MOVED_FROM
            | WatchFlags::DELETE;
        inotify::add_watch(&changes, dir, kinds)?;
        names.extend(path.file_name().map(Into::into));
    }
    let mut last = Config::load(&path).ok();
    thread::Builder::new().name("settings".into()).spawn(move || {
        let mut buffer = [MaybeUninit::uninit(); 4096];
        let mut reader = inotify::Reader::new(changes, &mut buffer);
        loop {
            let ours = match reader.next() {
                Ok(event) => event.file_name().is_some_and(|name| {
                    use std::os::unix::ffi::OsStrExt;
                    names.contains(std::ffi::OsStr::from_bytes(name.to_bytes()))
                }),
                Err(rustix::io::Errno::INTR) => false,
                Err(err) => {
                    tracing::warn!("cannot follow {} any more: {err}", path.display());
                    return;
                }
            };
            if !ours {
                continue;
            }
            thread::sleep(SETTLED);
            match Config::load(&path) {
                Ok(config) if last.as_ref() != Some(&config) => {
                    last = Some(config.clone());
                    report(config);
                }
                Ok(_) => {}
                Err(err) => {
                    tracing::warn!("ignoring {}, it has a mistake: {err}", path.display());
                }
            }
        }
    })?;
    Ok(())
}
