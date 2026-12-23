//! Tells when the settings file changes.

use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    fs, io,
    mem::MaybeUninit,
    os::{fd::OwnedFd, unix::ffi::OsStrExt},
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use rustix::fs::inotify::{self, CreateFlags, ReadFlags, WatchFlags};

use crate::{Config, resolve};

/// Editors change a file in several steps. Wait for this long until they are done.
const SETTLED: Duration = Duration::from_millis(100);

/// Reports the settings after each change of the file, from a thread of its own. A file with a
/// mistake is not reported, so that what was there before stays in use. `known` are the settings
/// in use now: if the file already has others, they are reported at once.
pub fn watch(
    path: PathBuf,
    known: Config,
    report: impl Fn(Config) + Send + 'static,
) -> io::Result<()> {
    let mut watched = Watched::new(&path)?;
    let mut last = known;
    thread::Builder::new().name("settings".into()).spawn(move || {
        loop {
            match Config::load(&path) {
                Ok(config) if config != last => {
                    last = config.clone();
                    report(config);
                }
                Ok(_) => {}
                Err(err) => {
                    tracing::warn!("ignoring {}, it has a mistake: {err}", path.display());
                }
            }
            // Folders and links may have changed too, so start over after each change.
            let next = watched.wait().and_then(|()| {
                thread::sleep(SETTLED);
                Watched::new(&path)
            });
            match next {
                Ok(next) => watched = next,
                Err(err) => {
                    tracing::warn!("cannot follow {} any more: {err}", path.display());
                    return;
                }
            }
        }
    })?;
    Ok(())
}

struct Watched {
    changes: OwnedFd,
    names: HashSet<OsString>,
}

impl Watched {
    fn new(path: &Path) -> io::Result<Self> {
        let changes = inotify::init(CreateFlags::CLOEXEC)?;
        let mut names = HashSet::new();
        // Most programs replace a file instead of writing into it, so watch the folder. If the
        // file is a link, there are two that matter.
        for path in [path, &resolve(path)] {
            let dir = path.parent().unwrap_or(Path::new("/"));
            fs::create_dir_all(dir)?;
            let kinds = WatchFlags::CLOSE_WRITE
                | WatchFlags::CREATE
                | WatchFlags::MOVED_TO
                | WatchFlags::MOVED_FROM
                | WatchFlags::DELETE
                | WatchFlags::MOVE_SELF;
            inotify::add_watch(&changes, dir, kinds)?;
            names.extend(path.file_name().map(Into::into));
        }
        Ok(Self { changes, names })
    }

    /// Returns when the file may have changed.
    fn wait(&self) -> io::Result<()> {
        // The folder is gone, or there was more news than fits.
        let lost = ReadFlags::IGNORED | ReadFlags::QUEUE_OVERFLOW | ReadFlags::MOVE_SELF;
        let mut buffer = [MaybeUninit::uninit(); 4096];
        let mut reader = inotify::Reader::new(&self.changes, &mut buffer);
        loop {
            match reader.next() {
                Ok(event) => {
                    let name = event.file_name().map(|name| OsStr::from_bytes(name.to_bytes()));
                    let ours = name.is_some_and(|name| self.names.contains(name));
                    if ours || event.events().intersects(lost) {
                        return Ok(());
                    }
                }
                Err(rustix::io::Errno::INTR) => {}
                Err(err) => return Err(err.into()),
            }
        }
    }
}
