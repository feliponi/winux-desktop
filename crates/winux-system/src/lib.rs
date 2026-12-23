//! Talks to the services of the system over D-Bus, away from the thread that draws.

mod battery;
mod brightness;
mod service;
#[cfg(test)]
mod testing;

use std::{io, thread};

use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use zbus::Connection;

pub use battery::Battery;

/// Something changed. `None` means that there is no such device or service, at least for now.
#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    Battery(Option<Battery>),
    /// Of the built-in screen, in percent.
    Brightness(Option<u8>),
}

/// For changing things. Requests to what is not there have no effect.
pub struct System {
    brightness: UnboundedSender<i8>,
}

impl System {
    /// Makes the built-in screen brighter or darker by some percent.
    pub fn change_brightness(&self, by: i8) {
        let _ = self.brightness.send(by);
    }
}

/// Follows the services on a thread of its own and reports what changes. Without a system bus there
/// are no services: that is logged and nothing else happens.
///
/// `DBUS_SYSTEM_BUS_ADDRESS` chooses another bus, which tests need: the real services would change
/// the settings of this computer.
pub fn start(report: impl Fn(Update) + Send + 'static) -> io::Result<System> {
    let (brightness, mut brightness_changes) = unbounded_channel();
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    thread::Builder::new().name("system".into()).spawn(move || {
        runtime.block_on(async {
            let bus = match Connection::system().await {
                Ok(bus) => bus,
                Err(err) => {
                    tracing::warn!("no connection to the system's services: {err}");
                    return;
                }
            };
            let dir = brightness::default_dir();
            let results = tokio::join!(
                battery::follow(&bus, |battery| report(Update::Battery(battery))),
                brightness::follow(&bus, &dir, &mut brightness_changes, |percent| {
                    report(Update::Brightness(percent));
                }),
            );
            for err in [results.0.err(), results.1.err()].into_iter().flatten() {
                tracing::error!("lost a service: {err}");
            }
        });
    })?;
    Ok(System { brightness })
}
