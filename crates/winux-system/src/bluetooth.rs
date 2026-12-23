//! Bluetooth devices that are paired already, through BlueZ.

use std::{
    collections::{HashMap, HashSet},
    fs::OpenOptions,
    future::Future,
    io::{self, Write},
    path::{Path, PathBuf},
    pin::Pin,
    time::Duration,
};

use futures_util::{FutureExt, StreamExt, stream::FuturesUnordered};
use tokio::{
    sync::{Mutex, mpsc::UnboundedReceiver},
    time::sleep,
};
use zbus::{
    Connection, MatchRule, Message, MessageStream, OwnedObjectPath, Variant,
    fdo::{ManagedObjects, ObjectManagerProxy},
    message::Type,
    proxy,
};

use crate::{
    network::Link,
    objects::{flag, has, property},
    service,
};

const SERVICE: &str = "org.bluez";
const I_ADAPTER: &str = "org.bluez.Adapter1";
const I_DEVICE: &str = "org.bluez.Device1";
/// Changes come in groups. Wait this long for the rest of one.
const GROUP: Duration = Duration::from_millis(100);
/// Time for an adapter to come back after it was unblocked.
const UNBLOCKED: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bluetooth {
    pub enabled: bool,
    /// The paired ones by name, in reach or not.
    pub devices: Vec<Device>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub link: Link,
    /// The last attempt to connect did not succeed.
    pub failed: bool,
}

#[derive(Debug, Clone)]
pub enum Request {
    /// Turns the adapter on or off.
    Enable(bool),
    /// Connects to a device by its id.
    Connect(String),
    /// Also ends an attempt to connect.
    Disconnect(String),
}

#[proxy(interface = "org.bluez.Adapter1", default_service = "org.bluez")]
trait Adapter {
    #[zbus(property)]
    fn set_powered(&self, powered: bool) -> zbus::Result<()>;
}

#[proxy(interface = "org.bluez.Device1", default_service = "org.bluez")]
trait Device1 {
    fn connect(&self) -> zbus::Result<()>;
    fn disconnect(&self) -> zbus::Result<()>;
}

/// Where the kernel lets radios be unblocked. `WINUX_RFKILL` chooses another file, for tests.
pub fn default_switch() -> PathBuf {
    std::env::var_os("WINUX_RFKILL").map_or("/dev/rfkill".into(), PathBuf::from)
}

pub async fn follow(
    bus: &Connection,
    switch: &Path,
    requests: &mut UnboundedReceiver<Request>,
    report: impl Fn(Option<Bluetooth>),
) -> zbus::Result<()> {
    let requests = Mutex::new(requests);
    let report = &report;
    let watch = async |bus: &Connection, _: &dyn Fn(Bluetooth)| {
        let mut requests = requests.lock().await;
        // Nobody wants what was chosen before the service went away.
        while requests.try_recv().is_ok() {}
        // BlueZ may run without an adapter, which is the same to us as no BlueZ.
        watch(bus, switch, &mut requests, report).await
    };
    service::follow(bus, SERVICE, report, watch).await
}

/// What a call was for, if it was to connect, and how it ended.
type Call = (Option<Attempt>, zbus::Result<()>);
type Attempt = (String, u64);

async fn watch(
    bus: &Connection,
    switch: &Path,
    requests: &mut UnboundedReceiver<Request>,
    report: &dyn Fn(Option<Bluetooth>),
) -> zbus::Result<()> {
    let rule = MatchRule::builder().msg_type(Type::Signal).sender(SERVICE).build()?;
    let mut signals = MessageStream::for_match_rule(rule, bus, None).await?;
    let objects = ObjectManagerProxy::builder(bus).destination(SERVICE).path("/").build().await?;
    // Connecting may take half a minute, and must not hold up the rest.
    let mut calls = FuturesUnordered::<Pin<Box<dyn Future<Output = Call> + Send>>>::new();
    // BlueZ does not tell that it is connecting.
    let mut connecting = HashMap::<String, u64>::new();
    let mut failed = HashSet::<String>::new();
    let mut count = 0;
    let mut known = objects.get_managed_objects().await?;
    let mut last = None;
    loop {
        let adapter = adapter(&known);
        let state = adapter.as_ref().map(|path| view(&known, path, &connecting, &failed));
        if last.as_ref() != Some(&state) {
            last = Some(state.clone());
            report(state);
        }
        tokio::select! {
            request = requests.recv() => {
                let Some(request) = request else { return std::future::pending().await };
                let (bus, switch) = (bus.clone(), switch.to_path_buf());
                match request {
                    Request::Enable(enabled) => {
                        failed.clear();
                        let Some(adapter) = adapter else { continue };
                        calls.push(Box::pin(async move {
                            (None, enable(&bus, adapter, enabled, &switch).await)
                        }));
                    }
                    Request::Connect(id) => {
                        failed.remove(&id);
                        count += 1;
                        connecting.insert(id.clone(), count);
                        let attempt = (id.clone(), count);
                        calls.push(Box::pin(async move {
                            let result = async { device(&bus, id).await?.connect().await };
                            (Some(attempt), result.await)
                        }));
                    }
                    Request::Disconnect(id) => {
                        connecting.remove(&id);
                        calls.push(Box::pin(async move {
                            let result = async { device(&bus, id).await?.disconnect().await };
                            (None, result.await)
                        }));
                    }
                }
            }
            Some((attempt, result)) = calls.next() => {
                known = objects.get_managed_objects().await?;
                if let Err(err) = &result {
                    tracing::warn!("BlueZ refused: {err}");
                }
                // It may have been cancelled, or started again since.
                if let Some((id, number)) = attempt
                    && connecting.get(&id) == Some(&number)
                {
                    connecting.remove(&id);
                    if result.is_err() {
                        failed.insert(id);
                    }
                }
            }
            more = relevant(&mut signals) => {
                if more.is_none() {
                    return Ok(());
                }
                sleep(GROUP).await;
                while let Some(Some(_)) = signals.next().now_or_never() {}
                known = objects.get_managed_objects().await?;
            }
        }
    }
}

/// Waits for a signal that matters. `None` at the end.
async fn relevant(signals: &mut MessageStream) -> Option<()> {
    loop {
        if signals.next().await?.is_ok_and(|message| matters(&message) == Some(true)) {
            return Some(());
        }
    }
}

/// While another program looks for devices, BlueZ reports the signal strength of each all the time.
fn matters(message: &Message) -> Option<bool> {
    let header = message.header();
    Some(match header.member()?.as_str() {
        "InterfacesAdded" | "InterfacesRemoved" => true,
        "PropertiesChanged" => {
            let body = message.body();
            let (interface, changed, _): (String, HashMap<String, Variant<'_>>, Vec<String>) =
                body.deserialize().ok()?;
            let names: &[&str] = match interface.as_str() {
                I_ADAPTER => &["Powered"],
                I_DEVICE => &["Alias", "Connected", "Paired"],
                _ => &[],
            };
            names.iter().any(|name| changed.contains_key(*name))
        }
        _ => false,
    })
}

/// Always the same one, although the order of the objects may differ.
fn adapter(objects: &ManagedObjects) -> Option<OwnedObjectPath> {
    let adapters = objects.keys().filter(|path| has(objects, path, I_ADAPTER));
    adapters.min_by(|a, b| a.as_str().cmp(b.as_str())).cloned()
}

fn view(
    objects: &ManagedObjects,
    adapter: &OwnedObjectPath,
    connecting: &HashMap<String, u64>,
    failed: &HashSet<String>,
) -> Bluetooth {
    let enabled = flag(objects, adapter, I_ADAPTER, "Powered");
    let inside = format!("{}/", adapter.as_str());
    let devices = objects.keys().filter(|path| {
        path.as_str().starts_with(&inside) && flag(objects, path, I_DEVICE, "Paired")
    });
    let mut devices: Vec<_> = devices
        .map(|path| {
            let id = path.as_str().to_string();
            let name = property(objects, path, I_DEVICE, "Alias");
            let name =
                name.and_then(|name| <&str>::try_from(name).ok()).unwrap_or("Unknown device");
            let link = if !enabled {
                Link::None
            } else if flag(objects, path, I_DEVICE, "Connected") {
                Link::Connected
            } else if connecting.contains_key(&id) {
                Link::Connecting
            } else {
                Link::None
            };
            let failed = enabled && link == Link::None && failed.contains(&id);
            Device { name: name.into(), link, failed, id }
        })
        .collect();
    devices.sort_by_cached_key(|device| (device.name.to_lowercase(), device.id.clone()));
    Bluetooth { enabled, devices }
}

async fn device(bus: &Connection, id: String) -> zbus::Result<Device1Proxy<'static>> {
    Device1Proxy::builder(bus).path(OwnedObjectPath::try_from(id)?).build().await
}

async fn enable(
    bus: &Connection,
    adapter: OwnedObjectPath,
    enabled: bool,
    switch: &Path,
) -> zbus::Result<()> {
    let adapter = AdapterProxy::builder(bus).path(adapter).build().await?;
    let result = adapter.set_powered(enabled).await;
    let Err(err) = result else { return Ok(()) };
    if !enabled {
        return Err(err);
    }
    // GNOME turns Bluetooth off by blocking the radio, and then BlueZ cannot turn it on.
    if let Err(blocked) = unblock(switch) {
        tracing::warn!("cannot unblock Bluetooth: {blocked}");
        return Err(err);
    }
    sleep(UNBLOCKED).await;
    adapter.set_powered(true).await
}

/// Writes a `struct rfkill_event` of the kernel. Whoever sits at the computer may do that.
fn unblock(switch: &Path) -> io::Result<()> {
    const BLUETOOTH: u8 = 2;
    const CHANGE_ALL: u8 = 3;
    // Any number for the device, the kind, the operation, and neither kind of block.
    let event = [0, 0, 0, 0, BLUETOOTH, CHANGE_ALL, 0, 0];
    OpenOptions::new().write(true).open(switch)?.write_all(&event)
}

#[cfg(test)]
mod tests;
