//! Keeps up with a service that may be missing, crash or start late.

use std::{convert::Infallible, time::Duration};

use futures_util::StreamExt;
use tokio::time::{Instant, sleep};
use zbus::{Connection, fdo::DBusProxy, names::WellKnownName};

/// How long to wait before asking a service again that is there but gave an error. Doubles each time.
const SHORTEST_PAUSE: Duration = Duration::from_secs(1);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);

/// Runs `watch` whenever the service `name` is there, and starts it again if the service restarts.
///
/// `watch` reads the state, reports it, and then waits for the service's signals to report changes.
/// It is stopped when the service goes, and `None` is reported, so that its controls disappear.
/// Returns when the bus itself is gone.
pub async fn follow<T>(
    bus: &Connection,
    name: &'static str,
    report: impl Fn(Option<T>),
    watch: impl AsyncFn(&Connection, &dyn Fn(T)) -> zbus::Result<()>,
) -> zbus::Result<()> {
    let name = WellKnownName::try_from(name)?;
    let dbus = DBusProxy::new(bus).await?;
    // Listen first: a service that starts in between must not be missed.
    let mut owners = dbus.receive_name_owner_changed_with_args(&[(0, name.as_str())]).await?;
    // Some services only start when asked for. Not being installed is no mistake.
    if let Err(err) = dbus.start_service_by_name(name.clone(), 0).await {
        tracing::debug!("{name} is not available: {err}");
    }
    let mut present = dbus.name_has_owner(name.clone().into()).await?;
    loop {
        let change = if present {
            tokio::select! {
                change = owners.next() => change,
                never = keep_watching(bus, &name, &report, &watch) => match never {},
            }
        } else {
            owners.next().await
        };
        if present {
            report(None);
        }
        let Some(change) = change else { return Ok(()) };
        present = change.args()?.new_owner().is_some();
        tracing::debug!("{name} {}", if present { "started" } else { "ended" });
    }
}

/// Starts `watch` again after errors, less and less often.
async fn keep_watching<T>(
    bus: &Connection,
    name: &WellKnownName<'_>,
    report: &impl Fn(Option<T>),
    watch: &impl AsyncFn(&Connection, &dyn Fn(T)) -> zbus::Result<()>,
) -> Infallible {
    let mut pause = SHORTEST_PAUSE;
    loop {
        let start = Instant::now();
        let result = watch(bus, &|state| report(Some(state))).await;
        report(None);
        if start.elapsed() > LONGEST_PAUSE {
            pause = SHORTEST_PAUSE;
        }
        match result {
            Ok(()) => tracing::debug!("{name} has no more to say, asking again in {pause:?}"),
            Err(err) => tracing::warn!("{name} failed, trying again in {pause:?}: {err}"),
        }
        sleep(pause).await;
        pause = (pause * 2).min(LONGEST_PAUSE);
    }
}

#[cfg(test)]
mod tests;
