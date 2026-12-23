//! Networks, through NetworkManager.

use std::{
    collections::{BTreeMap, HashMap},
    fmt,
};

use tokio::sync::{Mutex, mpsc::UnboundedReceiver};
use zbus::{
    Connection, MatchRule, Message, ObjectPath, OwnedObjectPath, OwnedVariant, Variant,
    fdo::{ManagedObjects, ObjectManagerProxy},
    message::Type,
    proxy,
};

use crate::{
    objects::{flag, has, property},
    service,
    signals::Signals,
};

const SERVICE: &str = "org.freedesktop.NetworkManager";
const MANAGER: &str = "/org/freedesktop/NetworkManager";
const I_MANAGER: &str = "org.freedesktop.NetworkManager";
const I_DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const I_WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const I_ACCESS_POINT: &str = "org.freedesktop.NetworkManager.AccessPoint";
const I_ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const I_SAVED: &str = "org.freedesktop.NetworkManager.Settings.Connection";
/// Settings of a connection: sections with named values.
type Settings<V> = HashMap<String, HashMap<String, V>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Network {
    /// Connected by cable.
    pub wired: bool,
    /// `None` without an adapter.
    pub wifi: Option<Wifi>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wifi {
    pub enabled: bool,
    /// Those in reach: the one in use first, then the known ones, then by strength.
    pub networks: Vec<WifiNetwork>,
    /// Name of the network that the last attempt could not connect to.
    pub failed: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiNetwork {
    pub name: String,
    /// From 0 to 3. More detail would change all the time.
    pub strength: u8,
    pub security: Security,
    /// Was used before, so it needs no password.
    pub known: bool,
    pub link: Link,
}

/// The greatest is preferred if networks of one name differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Security {
    Open,
    /// Needs more than a password, or is too old to be safe.
    Other,
    Password,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    None,
    Connecting,
    Connected,
}

impl Network {
    /// The wireless network in use, or about to be.
    pub fn current(&self) -> Option<&WifiNetwork> {
        self.wifi.as_ref()?.networks.iter().find(|network| network.link != Link::None)
    }
}

/// Never shows itself, not even in logs.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Password(pub String);

impl fmt::Debug for Password {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("Password(...)")
    }
}

#[derive(Debug, Clone)]
pub enum Request {
    /// Turns the wireless adapters on or off.
    Enable(bool),
    /// Looks for networks. The answer comes as an ordinary update.
    Scan,
    /// Connects to a network by its name. A known one needs no password.
    Connect(String, Option<Password>),
    /// Leaves the wireless network.
    Disconnect,
}

#[proxy(
    interface = "org.freedesktop.NetworkManager",
    default_service = "org.freedesktop.NetworkManager",
    default_path = "/org/freedesktop/NetworkManager"
)]
trait Manager {
    fn activate_connection(
        &self,
        connection: &ObjectPath<'_>,
        device: &ObjectPath<'_>,
        specific: &ObjectPath<'_>,
    ) -> zbus::Result<OwnedObjectPath>;
    fn add_and_activate_connection(
        &self,
        settings: Settings<Variant<'_>>,
        device: &ObjectPath<'_>,
        specific: &ObjectPath<'_>,
    ) -> zbus::Result<(OwnedObjectPath, OwnedObjectPath)>;
    fn deactivate_connection(&self, active: &ObjectPath<'_>) -> zbus::Result<()>;
    #[zbus(property)]
    fn set_wireless_enabled(&self, enabled: bool) -> zbus::Result<()>;
}

#[proxy(
    interface = "org.freedesktop.NetworkManager.Device.Wireless",
    default_service = "org.freedesktop.NetworkManager"
)]
trait Wireless {
    fn request_scan(&self, options: HashMap<String, Variant<'_>>) -> zbus::Result<()>;
}

#[proxy(
    interface = "org.freedesktop.NetworkManager.Settings.Connection",
    default_service = "org.freedesktop.NetworkManager"
)]
trait Saved {
    fn get_settings(&self) -> zbus::Result<Settings<OwnedVariant>>;
    fn update(&self, settings: Settings<OwnedVariant>) -> zbus::Result<()>;
    fn delete(&self) -> zbus::Result<()>;
}

pub async fn follow(
    bus: &Connection,
    requests: &mut UnboundedReceiver<Request>,
    report: impl Fn(Option<Network>),
) -> zbus::Result<()> {
    let requests = Mutex::new(requests);
    let watch = async |bus: &Connection, report: &dyn Fn(Network)| {
        let mut requests = requests.lock().await;
        // Nobody wants to connect to what was chosen before the service went away.
        while requests.try_recv().is_ok() {}
        watch(bus, &mut requests, report).await
    };
    service::follow(bus, SERVICE, report, watch).await
}

async fn watch(
    bus: &Connection,
    requests: &mut UnboundedReceiver<Request>,
    report: &dyn Fn(Network),
) -> zbus::Result<()> {
    let rule = MatchRule::builder().msg_type(Type::Signal).sender(SERVICE).build()?;
    let mut signals = Signals::listen(bus, rule, kind).await?;
    let objects = ObjectManagerProxy::builder(bus)
        .destination(SERVICE)
        .path("/org/freedesktop")
        .build()
        .await?;
    let mut client = Client {
        bus,
        manager: ManagerProxy::new(bus).await?,
        names: HashMap::new(),
        view: View::default(),
        attempt: None,
        failed: None,
    };
    let mut last = None;
    loop {
        client.refresh(&objects.get_managed_objects().await?).await?;
        let network = client.view.network(client.failed.as_deref());
        if last.as_ref() != Some(&network) {
            last = Some(network.clone());
            report(network);
        }
        tokio::select! {
            request = requests.recv() => {
                let Some(request) = request else { return std::future::pending().await };
                client.handle(request).await;
            }
            change = signals.next() => match change {
                Some(Change::State) => {}
                Some(Change::Settings) => client.names.clear(),
                None => return Ok(()),
            },
        }
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Change {
    State,
    Settings,
}

/// NetworkManager also reports traffic, addresses, and when it last heard of each network.
fn kind(message: &Message) -> Option<Change> {
    let header = message.header();
    match header.member()?.as_str() {
        "InterfacesAdded" | "InterfacesRemoved" => Some(Change::State),
        "Updated" => Some(Change::Settings),
        "PropertiesChanged" => {
            let body = message.body();
            let (interface, changed, _): (String, HashMap<String, Variant<'_>>, Vec<String>) =
                body.deserialize().ok()?;
            let matters = match interface.as_str() {
                I_MANAGER | I_DEVICE | I_WIRELESS | I_ACTIVE => true,
                I_ACCESS_POINT => changed.keys().any(|name| name != "LastSeen"),
                _ => false,
            };
            matters.then_some(Change::State)
        }
        _ => None,
    }
}

struct Client<'a> {
    bus: &'a Connection,
    manager: ManagerProxy<'a>,
    /// Network names of the saved connections; `None` for those that are not wireless.
    names: HashMap<OwnedObjectPath, Option<String>>,
    view: View,
    attempt: Option<Attempt>,
    failed: Option<String>,
}

/// A connection that is being established because the user asked for it.
struct Attempt {
    name: String,
    active: OwnedObjectPath,
    /// The settings made for it. They must not stay if they turn out to be wrong.
    added: Option<OwnedObjectPath>,
}

impl Client<'_> {
    async fn refresh(&mut self, objects: &ManagedObjects) -> zbus::Result<()> {
        self.names.retain(|path, _| objects.contains_key(path));
        for path in objects.keys().filter(|path| has(objects, path, I_SAVED)) {
            if !self.names.contains_key(path) {
                let name = self.saved(path).await?.get_settings().await;
                let name = name.ok().and_then(|settings| {
                    let ssid = settings.get("802-11-wireless")?.get("ssid")?;
                    text(&bytes(ssid)?)
                });
                self.names.insert(path.clone(), name);
            }
        }
        self.view = View::new(objects, &self.names);

        if let Some(attempt) = &self.attempt {
            match number(objects, &attempt.active, I_ACTIVE, "State") {
                Some(ACTIVATING) => {}
                Some(ACTIVATED) => self.attempt = None,
                _ => {
                    let attempt = self.attempt.take().expect("just seen");
                    self.fail(attempt.name, attempt.added).await?;
                }
            }
        }
        Ok(())
    }

    async fn saved(&self, path: &OwnedObjectPath) -> zbus::Result<SavedProxy<'static>> {
        SavedProxy::builder(self.bus).path(path.clone()).build().await
    }

    async fn fail(&mut self, name: String, added: Option<OwnedObjectPath>) -> zbus::Result<()> {
        tracing::info!("could not connect to a wireless network");
        self.failed = Some(name);
        self.forget(added).await
    }

    /// Deletes the settings that were made for an attempt.
    async fn forget(&mut self, added: Option<OwnedObjectPath>) -> zbus::Result<()> {
        let Some(added) = added else { return Ok(()) };
        if let Err(err) = self.saved(&added).await?.delete().await {
            tracing::warn!("could not forget the settings that failed: {err}");
        }
        // Until the service has told, it would still count as known.
        self.names.remove(&added);
        for found in self.view.found.values_mut() {
            found.saved.take_if(|saved| *saved == added);
        }
        Ok(())
    }

    /// Ends an attempt because the user wants something else.
    async fn give_up(&mut self) {
        let added = self.attempt.take().and_then(|attempt| attempt.added);
        if let Err(err) = self.forget(added).await {
            tracing::warn!("could not give up connecting: {err}");
        }
    }

    async fn handle(&mut self, request: Request) {
        let result = match request {
            Request::Enable(enabled) => self.manager.set_wireless_enabled(enabled).await,
            Request::Scan => {
                self.failed = None;
                // It refuses if the last scan was a moment ago, which is as good.
                if let Err(err) = self.scan().await {
                    tracing::debug!("no scan: {err}");
                }
                Ok(())
            }
            Request::Disconnect => {
                let result = match &self.view.active {
                    Some(active) => self.manager.deactivate_connection(active).await,
                    None => Ok(()),
                };
                self.give_up().await;
                result
            }
            Request::Connect(name, password) => {
                self.failed = None;
                self.give_up().await;
                match self.connect(&name, password).await {
                    Ok(attempt) => {
                        self.attempt = attempt;
                        Ok(())
                    }
                    Err(err) => {
                        self.failed = Some(name);
                        Err(err)
                    }
                }
            }
        };
        if let Err(err) = result {
            tracing::warn!("NetworkManager refused: {err}");
        }
    }

    async fn scan(&self) -> zbus::Result<()> {
        let Some(device) = &self.view.device else { return Ok(()) };
        let device = WirelessProxy::builder(self.bus).path(device.clone()).build().await?;
        device.request_scan(HashMap::new()).await
    }

    async fn connect(
        &self,
        name: &str,
        password: Option<Password>,
    ) -> zbus::Result<Option<Attempt>> {
        const SECTION: &str = "802-11-wireless-security";
        let (Some(device), Some(found)) = (&self.view.device, self.view.found.get(name)) else {
            return Ok(None);
        };
        // The secured network was replaced by an open one of the same name.
        if password.is_some() && found.security == Security::Open {
            return Err(zbus::Error::Failure("this network takes no password".into()));
        }
        let name = name.to_string();
        if let Some(saved) = &found.saved {
            if let Some(Password(password)) = password {
                let saved = self.saved(saved).await?;
                let mut settings = saved.get_settings().await?;
                let security = settings.entry(SECTION.into()).or_default();
                security.insert("psk".into(), Variant::from(password).try_into()?);
                if !security.contains_key("key-mgmt") {
                    security.insert("key-mgmt".into(), Variant::from(found.keys).try_into()?);
                }
                saved.update(settings).await?;
            }
            let any = ObjectPath::from_static_str_unchecked("/");
            let active = self.manager.activate_connection(saved, device, &any).await?;
            return Ok(Some(Attempt { name, active, added: None }));
        }
        // NetworkManager fills in the rest from what it knows of the access point.
        let mut settings = Settings::new();
        if !found.keys.is_empty() {
            let mut security = HashMap::from([("key-mgmt".into(), Variant::from(found.keys))]);
            if let Some(Password(password)) = password {
                security.insert("psk".into(), Variant::from(password));
            }
            settings.insert(SECTION.into(), security);
        }
        let point = &found.access_point;
        let (added, active) =
            self.manager.add_and_activate_connection(settings, device, point).await?;
        Ok(Some(Attempt { name, active, added: Some(added) }))
    }
}

const ACTIVATING: u32 = 1;
const ACTIVATED: u32 = 2;

/// What the objects of NetworkManager mean for us.
#[derive(Default)]
struct View {
    wired: bool,
    enabled: bool,
    /// The first wireless adapter, and the connection it has.
    device: Option<OwnedObjectPath>,
    active: Option<OwnedObjectPath>,
    /// Networks in reach by name.
    found: BTreeMap<String, Found>,
}

struct Found {
    /// The strongest one of those with the best security.
    access_point: OwnedObjectPath,
    strength: u8,
    security: Security,
    /// What NetworkManager calls the way to exchange keys. Empty for open networks.
    keys: &'static str,
    saved: Option<OwnedObjectPath>,
    link: Link,
}

impl View {
    fn new(objects: &ManagedObjects, names: &HashMap<OwnedObjectPath, Option<String>>) -> Self {
        const ETHERNET: u32 = 1;
        const WIFI: u32 = 2;
        const UNMANAGED: u32 = 10;
        const DEVICE_ACTIVATED: u32 = 100;
        let manager = ObjectPath::from_static_str_unchecked(MANAGER).into();
        let enabled = |name| flag(objects, &manager, I_MANAGER, name);
        let mut view = Self {
            enabled: enabled("WirelessEnabled") && enabled("WirelessHardwareEnabled"),
            ..Self::default()
        };
        let devices = objects.keys().filter(|path| has(objects, path, I_DEVICE));
        for path in devices {
            let state = number(objects, path, I_DEVICE, "State").unwrap_or(0);
            match number(objects, path, I_DEVICE, "DeviceType") {
                Some(ETHERNET) => view.wired |= state == DEVICE_ACTIVATED,
                // Always the same one, although the order of the objects may differ.
                Some(WIFI) if state > UNMANAGED => {
                    if view.device.as_ref().is_none_or(|other| path.as_str() < other.as_str()) {
                        view.device = Some(path.clone());
                    }
                }
                _ => {}
            }
        }
        let Some(device) = &view.device else { return view };

        for path in paths(objects, device, I_WIRELESS, "AccessPoints") {
            let value = |name| number(objects, &path, I_ACCESS_POINT, name).unwrap_or(0);
            let ssid = property(objects, &path, I_ACCESS_POINT, "Ssid").and_then(bytes);
            // Without a name it is hidden.
            let Some(name) = ssid.and_then(|ssid| text(&ssid)) else { continue };
            let strength = property(objects, &path, I_ACCESS_POINT, "Strength")
                .and_then(|value| u8::try_from(value).ok())
                .unwrap_or(0);
            let (security, keys) = security(value("Flags"), value("WpaFlags") | value("RsnFlags"));
            // Anybody can open a network with the name of a secured one, however strong.
            if view
                .found
                .get(&name)
                .is_some_and(|other| (other.security, other.strength) >= (security, strength))
            {
                continue;
            }
            let saved = names.iter().filter(|(_, other)| other.as_ref() == Some(&name));
            let saved =
                saved.map(|(path, _)| path.clone()).min_by(|a, b| a.as_str().cmp(b.as_str()));
            let found =
                Found { access_point: path, strength, security, keys, saved, link: Link::None };
            view.found.insert(name, found);
        }

        let actives = objects.keys().filter(|path| has(objects, path, I_ACTIVE));
        for path in actives {
            let link = match number(objects, path, I_ACTIVE, "State") {
                Some(ACTIVATING) => Link::Connecting,
                Some(ACTIVATED) => Link::Connected,
                _ => continue,
            };
            if !paths(objects, path, I_ACTIVE, "Devices").contains(device) {
                continue;
            }
            // A VPN lists the adapter that it goes through.
            let kind = property(objects, path, I_ACTIVE, "Type");
            if kind.is_some_and(|kind| <&str>::try_from(kind) != Ok("802-11-wireless")) {
                continue;
            }
            view.active = Some(path.clone());
            let connection = property(objects, path, I_ACTIVE, "Connection").and_then(object_path);
            let name = connection.and_then(|path| names.get(&path)?.clone());
            if let Some(found) = name.and_then(|name| view.found.get_mut(&name)) {
                found.link = link;
            }
        }
        view
    }

    fn network(&self, failed: Option<&str>) -> Network {
        let mut networks: Vec<_> = self
            .found
            .iter()
            .map(|(name, found)| WifiNetwork {
                name: name.clone(),
                strength: (found.strength / 25).min(3),
                security: found.security,
                known: found.saved.is_some(),
                link: found.link,
            })
            .collect();
        // Stable, so equal ones stay in the order of their names.
        networks.sort_by_key(|it| (it.link == Link::None, !it.known, 3 - it.strength));
        let wifi = self.device.as_ref().map(|_| Wifi {
            enabled: self.enabled,
            networks: if self.enabled { networks } else { Vec::new() },
            failed: failed.map(Into::into),
        });
        Network { wired: self.wired, wifi }
    }
}

fn security(flags: u32, keys: u32) -> (Security, &'static str) {
    const PRIVACY: u32 = 0x1;
    const PSK: u32 = 0x100;
    const SAE: u32 = 0x400;
    const OWE: u32 = 0x800;
    match keys {
        _ if keys & PSK != 0 => (Security::Password, "wpa-psk"),
        _ if keys & SAE != 0 => (Security::Password, "sae"),
        _ if keys & OWE != 0 => (Security::Open, "owe"),
        // WEP.
        0 if flags & PRIVACY == 0 => (Security::Open, ""),
        _ => (Security::Other, ""),
    }
}

fn number(
    objects: &ManagedObjects,
    path: &OwnedObjectPath,
    interface: &str,
    name: &str,
) -> Option<u32> {
    u32::try_from(property(objects, path, interface, name)?).ok()
}

fn paths(
    objects: &ManagedObjects,
    path: &OwnedObjectPath,
    interface: &str,
    name: &str,
) -> Vec<OwnedObjectPath> {
    let value = property(objects, path, interface, name).and_then(|value| value.try_clone().ok());
    value.and_then(|value| value.try_into().ok()).unwrap_or_default()
}

fn object_path(value: &OwnedVariant) -> Option<OwnedObjectPath> {
    value.try_clone().ok()?.try_into().ok()
}

fn bytes(value: &OwnedVariant) -> Option<Vec<u8>> {
    value.try_clone().ok()?.try_into().ok()
}

fn text(ssid: &[u8]) -> Option<String> {
    let hidden = ssid.iter().all(|&byte| byte == 0);
    (!hidden).then(|| String::from_utf8_lossy(ssid).into_owned())
}

#[cfg(test)]
mod tests;
