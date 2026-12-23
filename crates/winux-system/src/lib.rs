//! Talks to the services of the system over D-Bus, away from the thread that draws.

mod service;

use std::{io, thread};

use zbus::Connection;

pub use service::follow;

/// Runs `services` on a thread of its own, connected to the system bus. Without a bus there are no
/// services: that is logged and nothing else happens.
///
/// `DBUS_SYSTEM_BUS_ADDRESS` chooses another bus, which tests need: the real services would change
/// the settings of this computer.
pub fn start<F>(services: F) -> io::Result<()>
where
    F: AsyncFnOnce(Connection) + Send + 'static,
{
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    thread::Builder::new().name("system".into()).spawn(move || {
        runtime.block_on(async {
            match Connection::system().await {
                Ok(bus) => services(bus).await,
                Err(err) => tracing::warn!("no connection to the system's services: {err}"),
            }
        });
    })?;
    Ok(())
}
