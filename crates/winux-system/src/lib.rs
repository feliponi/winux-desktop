//! Talks to the services of the system over D-Bus, away from the thread that draws.

mod battery;
pub mod bluetooth;
mod brightness;
pub mod network;
pub mod notifications;
mod objects;
mod pause;
mod service;
mod signals;
pub mod sound;
#[cfg(test)]
mod testing;

use std::{io, thread, time::Duration};

use bluetooth::Bluetooth;
use network::Network;
use sound::Sound;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use zbus::{Connection, connection::Builder};

pub use battery::Battery;

/// Something changed. `None` means that there is no such device or service, at least for now.
#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    Battery(Option<Battery>),
    /// Of the built-in screen, in percent.
    Brightness(Option<u8>),
    Sound(Option<Sound>),
    Network(Option<Network>),
    Bluetooth(Option<Bluetooth>),
    /// From a program, not from the system.
    Notification(notifications::Event),
}

/// What to be to other programs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Receive {
    /// The one that shows notifications. There can be only one.
    Notifications,
    Nothing,
}

/// For changing things. Requests to what is not there have no effect.
pub struct System {
    brightness: UnboundedSender<brightness::Change>,
    sound: sound::Requests,
    network: UnboundedSender<network::Request>,
    bluetooth: UnboundedSender<bluetooth::Request>,
    notifications: UnboundedSender<notifications::Request>,
}

impl System {
    /// Makes the built-in screen brighter or darker by some percent.
    pub fn change_brightness(&self, by: i8) {
        let _ = self.brightness.send(brightness::Change::By(by));
    }

    pub fn set_brightness(&self, percent: u8) {
        let _ = self.brightness.send(brightness::Change::To(percent));
    }

    pub fn bluetooth(&self, request: bluetooth::Request) {
        let _ = self.bluetooth.send(request);
    }

    /// For answers from another thread.
    pub fn notifications(&self) -> UnboundedSender<notifications::Request> {
        self.notifications.clone()
    }

    pub fn notification(&self, request: notifications::Request) {
        let _ = self.notifications.send(request);
    }

    pub fn network(&self, request: network::Request) {
        let _ = self.network.send(request);
    }

    pub fn sound(&self, request: sound::Request) {
        self.sound.send(request);
    }
}

/// A service that takes longer to answer hangs. Connecting to Bluetooth devices takes a while.
const ANSWER: Duration = Duration::from_secs(90);

/// Follows the services on threads of its own and reports what changes. Without a system bus there
/// are no services: that is logged and nothing else happens.
///
/// `DBUS_SYSTEM_BUS_ADDRESS` chooses another bus, which tests need: the real services would change
/// the settings of this computer. For sound the variable is `PULSE_SERVER`.
pub fn start(
    receive: Receive,
    report: impl Fn(Update) + Clone + Send + 'static,
) -> io::Result<System> {
    let report_sound = report.clone();
    let sound = sound::start(None, move |sound| report_sound(Update::Sound(sound)))?;
    let (brightness, mut brightness_changes) = unbounded_channel();
    let (network, mut network_requests) = unbounded_channel();
    let (bluetooth, mut bluetooth_requests) = unbounded_channel();
    let (notifications, mut notification_requests) = unbounded_channel();
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    thread::Builder::new().name("system".into()).spawn(move || {
        let services = async {
            let bus = match Builder::system().method_timeout(ANSWER).build().await {
                Ok(bus) => bus,
                Err(err) => {
                    tracing::warn!("no connection to the system's services: {err}");
                    return;
                }
            };
            let dir = brightness::default_dir();
            let switch = bluetooth::default_switch();
            let results = tokio::join!(
                battery::follow(&bus, |battery| report(Update::Battery(battery))),
                brightness::follow(&bus, &dir, &mut brightness_changes, |percent| {
                    report(Update::Brightness(percent));
                }),
                network::follow(&bus, &mut network_requests, |network| {
                    report(Update::Network(network));
                }),
                bluetooth::follow(&bus, &switch, &mut bluetooth_requests, |bluetooth| {
                    report(Update::Bluetooth(bluetooth));
                }),
            );
            let errors = [results.0.err(), results.1.err(), results.2.err(), results.3.err()];
            for err in errors.into_iter().flatten() {
                tracing::error!("lost a service: {err}");
            }
        };
        let programs = async {
            if receive == Receive::Nothing {
                return;
            }
            let result = async {
                let bus = Connection::session().await?;
                let requests = &mut notification_requests;
                notifications::serve(&bus, requests, |event| report(Update::Notification(event)))
                    .await
            };
            if let Err(err) = result.await {
                tracing::warn!("cannot receive notifications: {err}");
            }
        };
        runtime.block_on(async { tokio::join!(services, programs) });
    })?;
    Ok(System { brightness, sound, network, bluetooth, notifications })
}
