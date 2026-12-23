//! Brightness of the built-in screen. The kernel shows it in files that only root may write, so
//! logind makes the changes.

use std::{
    ffi::OsString,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

use tokio::{
    io::{Interest, unix::AsyncFd},
    sync::{Mutex, mpsc::UnboundedReceiver},
};
use zbus::{Connection, proxy};

use crate::service;

#[proxy(
    interface = "org.freedesktop.login1.Session",
    default_service = "org.freedesktop.login1",
    default_path = "/org/freedesktop/login1/session/auto"
)]
trait Session {
    fn set_brightness(&self, subsystem: &str, name: &str, value: u32) -> zbus::Result<()>;
}

/// Where the kernel lists screens. `WINUX_BACKLIGHT` chooses another folder, for tests.
pub fn default_dir() -> PathBuf {
    std::env::var_os("WINUX_BACKLIGHT").map_or("/sys/class/backlight".into(), PathBuf::from)
}

/// In percent.
#[derive(Debug, Clone, Copy)]
pub enum Change {
    By(i8),
    To(u8),
}

pub async fn follow(
    bus: &Connection,
    dir: &Path,
    changes: &mut UnboundedReceiver<Change>,
    report: impl Fn(Option<u8>),
) -> zbus::Result<()> {
    let changes = Mutex::new(changes);
    let watch = async |bus: &Connection, report: &dyn Fn(u8)| {
        let mut changes = changes.lock().await;
        let Some(screen) = Screen::find(dir) else {
            // Nothing to control on this computer.
            while changes.recv().await.is_some() {}
            return std::future::pending().await;
        };
        // Nobody waits for the effect of keys that were pressed before.
        while changes.try_recv().is_ok() {}
        let session = SessionProxy::new(bus).await?;
        let mut outside = Changes::new(&screen.dir.join("actual_brightness"));
        let mut last = None;
        loop {
            let level = screen.level()?;
            let percent = screen.percent(level);
            if last.replace(percent) != Some(percent) {
                report(percent);
            }
            tokio::select! {
                change = changes.recv() => {
                    let Some(mut change) = change else { return std::future::pending().await };
                    let mut wanted = level;
                    // Moving a slider makes many changes, and only the last one counts.
                    loop {
                        wanted = match change {
                            Change::By(by) => screen.step(wanted, by),
                            Change::To(percent) => screen.at(percent),
                        };
                        let Ok(next) = changes.try_recv() else { break };
                        change = next;
                    }
                    let name = screen.dir.file_name().unwrap_or_default().to_string_lossy();
                    let result = session.set_brightness("backlight", &name, wanted).await;
                    if let Err(err) = result {
                        tracing::warn!("logind did not change the brightness: {err}");
                        // The slider was moved already.
                        last = None;
                    }
                }
                () = outside.next() => {}
            }
        }
    };
    service::follow(bus, "org.freedesktop.login1", report, watch).await
}

struct Screen {
    dir: PathBuf,
    max: u32,
}

impl Screen {
    /// The kernel may offer several ways to control the same screen. Its documentation says to
    /// prefer those of the firmware, then of the platform.
    fn find(dir: &Path) -> Option<Self> {
        let rank = |dir: &Path| match fs::read_to_string(dir.join("type")).as_deref().map(str::trim)
        {
            Ok("firmware") => 0,
            Ok("platform") => 1,
            _ => 2,
        };
        let mut found: Vec<(u32, OsString, Self)> = fs::read_dir(dir)
            .ok()?
            .filter_map(|entry| {
                let entry = entry.ok()?;
                let dir = entry.path();
                let max = number(&dir.join("max_brightness")).ok().filter(|&max| max > 0)?;
                Some((rank(&dir), entry.file_name(), Self { dir, max }))
            })
            .collect();
        found.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        found.into_iter().next().map(|(.., screen)| screen)
    }

    fn level(&self) -> io::Result<u32> {
        number(&self.dir.join("brightness"))
    }

    fn percent(&self, level: u32) -> u8 {
        (f64::from(level) * 100.0 / f64::from(self.max)).round().clamp(0.0, 100.0) as u8
    }

    /// Never zero, which turns many screens off.
    fn at(&self, percent: u8) -> u32 {
        let level = f64::from(percent) / 100.0 * f64::from(self.max);
        (level.round() as u32).clamp(1, self.max)
    }

    /// The level some percent above or below. It always moves, as some screens have few levels, but
    /// never to zero, which turns many screens off.
    fn step(&self, level: u32, by: i8) -> u32 {
        let wanted = f64::from(self.percent(level)) + f64::from(by);
        let new = (wanted / 100.0 * f64::from(self.max)).round().max(0.0) as u32;
        let new = match by {
            1.. => new.max(level.saturating_add(1)),
            0 => level,
            ..0 => new.min(level.saturating_sub(1)),
        };
        new.clamp(1, self.max)
    }
}

fn number(path: &Path) -> io::Result<u32> {
    let text = fs::read_to_string(path)?;
    text.trim().parse().map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
}

/// Tells when the kernel changes a file in `/sys`, for example because of a key.
struct Changes(Option<AsyncFd<File>>);

impl Changes {
    fn new(path: &Path) -> Self {
        let file = File::open(path)
            // SAFETY: a `File` keeps its descriptor open, and `AsyncFd` owns the only one here.
            .and_then(|file| unsafe {
                Ok(AsyncFd::register_with_interest(file, Interest::PRIORITY)?)
            })
            .inspect_err(|err| tracing::debug!("cannot watch {}: {err}", path.display()));
        let mut changes = Self(file.ok());
        changes.read();
        changes
    }

    /// The kernel announces the next change only after the file was read.
    fn read(&mut self) {
        if let Some(file) = &mut self.0 {
            let file = file.get_mut();
            let _ = file.seek(SeekFrom::Start(0)).and_then(|_| file.read(&mut [0; 32]));
        }
    }

    async fn next(&mut self) {
        let Some(file) = &self.0 else { return std::future::pending().await };
        match file.ready(Interest::PRIORITY).await {
            Ok(mut ready) => {
                ready.clear_ready();
                drop(ready);
                self.read();
            }
            Err(err) => {
                tracing::warn!("cannot watch the brightness any more: {err}");
                self.0 = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::sync::mpsc::unbounded_channel;
    use zbus::interface;

    use super::*;
    use crate::testing::{Bus, States, beside};

    struct Logind(PathBuf);

    struct Refusing;

    #[interface(name = "org.freedesktop.login1.Session")]
    impl Refusing {
        fn set_brightness(
            &self,
            _subsystem: &str,
            _name: &str,
            _value: u32,
        ) -> zbus::fdo::Result<()> {
            Err(zbus::fdo::Error::AccessDenied("no".into()))
        }
    }

    #[tokio::test]
    async fn a_refused_change_leaves_the_control() {
        let dir = screens("refused", &[("screen", "firmware", 100, 200)]);
        let bus = Bus::new();
        let connection = bus.connect().await;
        let (send, mut changes) = unbounded_channel();
        let changes = Mutex::new(&mut changes);
        let follow = async |report: &dyn Fn(Option<u8>)| {
            follow(&connection, &dir, *changes.lock().await, report).await
        };
        beside(follow, async |mut states: States<u8>| {
            let path = "/org/freedesktop/login1/session/auto";
            let _logind = bus.serve("org.freedesktop.login1", path, Refusing).await;
            states.expect(Some(50)).await;
            for _ in 0..2 {
                send.send(Change::By(5)).unwrap();
                // The service may be announced only now, which starts everything again.
                states.expect(Some(50)).await;
            }
        })
        .await;
        fs::remove_dir_all(dir).unwrap();
    }

    #[interface(name = "org.freedesktop.login1.Session")]
    impl Logind {
        fn set_brightness(&self, subsystem: &str, name: &str, value: u32) {
            assert_eq!(subsystem, "backlight");
            fs::write(self.0.join(name).join("brightness"), value.to_string()).unwrap();
        }
    }

    fn screens(name: &str, screens: &[(&str, &str, u32, u32)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("winux-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for (name, kind, level, max) in screens {
            let dir = dir.join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("type"), format!("{kind}\n")).unwrap();
            fs::write(dir.join("brightness"), format!("{level}\n")).unwrap();
            fs::write(dir.join("max_brightness"), format!("{max}\n")).unwrap();
        }
        dir
    }

    #[tokio::test]
    async fn changes_go_through_logind() {
        let dir = screens("changes", &[("a_raw", "raw", 5, 10), ("b_fw", "firmware", 100, 200)]);
        let bus = Bus::new();
        let connection = bus.connect().await;
        let (send, mut changes) = unbounded_channel();
        let changes = Mutex::new(&mut changes);
        let follow = async |report: &dyn Fn(Option<u8>)| {
            follow(&connection, &dir, *changes.lock().await, report).await
        };
        beside(follow, async |mut states: States<u8>| {
            let path = "/org/freedesktop/login1/session/auto";
            let _logind = bus.serve("org.freedesktop.login1", path, Logind(dir.clone())).await;
            states.expect(Some(50)).await;
            send.send(Change::By(5)).unwrap();
            states.expect(Some(55)).await;
            // Keys pressed quickly add up.
            for _ in 0..3 {
                send.send(Change::By(-10)).unwrap();
            }
            states.expect(Some(25)).await;
            for percent in [30, 60, 80] {
                send.send(Change::To(percent)).unwrap();
            }
            states.expect(Some(80)).await;
            send.send(Change::To(0)).unwrap();
            states.expect(Some(1)).await;
        })
        .await;
        assert_eq!(number(&dir.join("a_raw/brightness")).unwrap(), 5);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn steps_always_move_but_never_to_zero() {
        let coarse = Screen { dir: PathBuf::new(), max: 7 };
        assert_eq!((coarse.step(3, 5), coarse.step(3, -5)), (4, 2));
        assert_eq!((coarse.step(7, 5), coarse.step(1, -5)), (7, 1));
        let fine = Screen { dir: PathBuf::new(), max: 1000 };
        assert_eq!((fine.step(500, 5), fine.step(30, -5), fine.step(0, -5)), (550, 1, 1));
    }

    #[test]
    fn a_computer_without_a_built_in_screen() {
        assert!(Screen::find(Path::new("/nonexistent")).is_none());
        assert!(Screen::find(&screens("none", &[("odd", "raw", 0, 0)])).is_none());
    }
}
