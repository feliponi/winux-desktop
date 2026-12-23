use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use zbus::Proxy;

use super::*;
use crate::testing::{Bus, States, beside};

const FAKE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fake_networkmanager.py");

/// Runs the steps of a test beside the fake service.
async fn with_fake(
    arguments: &[&str],
    steps: impl AsyncFnOnce(&Bus, UnboundedSender<Request>, States<Network>),
) {
    let bus = Bus::new();
    let connection = bus.connect().await;
    let _service = bus.mock(&[&["--template", FAKE], arguments].concat());
    let (send, mut requests) = unbounded_channel();
    let requests = Mutex::new(&mut requests);
    let follow = async |report: &dyn Fn(Option<Network>)| {
        follow(&connection, *requests.lock().await, report).await
    };
    beside(follow, async |states| steps(&bus, send, states).await).await;
}

fn names(network: &Network) -> Vec<&str> {
    network.wifi.iter().flat_map(|wifi| &wifi.networks).map(|it| it.name.as_str()).collect()
}

fn current(network: &Network) -> Option<(&str, Link)> {
    network.current().map(|network| (network.name.as_str(), network.link))
}

fn failed(network: &Network) -> Option<&str> {
    network.wifi.as_ref()?.failed.as_deref()
}

fn connect(name: &str, password: Option<&str>) -> Request {
    Request::Connect(name.into(), password.map(|password| Password(password.into())))
}

#[tokio::test]
async fn lists_connects_and_leaves() {
    with_fake(&[], async |_, send, mut states| {
        let network = states.wait(|network| names(network).len() == 4).await;
        // Known first, then by strength. No hidden ones, and each name once.
        assert_eq!(names(&network), ["Phone", "Home", "Café", "Office"]);
        let list = network.wifi.unwrap().networks;
        let home = WifiNetwork {
            name: "Home".into(),
            strength: 3,
            security: Security::Password,
            known: false,
            link: Link::None,
        };
        assert_eq!(list[1], home);
        assert_eq!((list[0].known, list[2].security), (true, Security::Open));
        assert_eq!(list[3].security, Security::Other);

        send.send(connect("Home", Some("cassette"))).unwrap();
        states.wait(|network| current(network) == Some(("Home", Link::Connecting))).await;
        let network = states.wait(|it| current(it) == Some(("Home", Link::Connected))).await;
        assert!(network.current().unwrap().known);
        send.send(connect("Café", None)).unwrap();
        states.wait(|network| current(network) == Some(("Café", Link::Connected))).await;
        send.send(Request::Disconnect).unwrap();
        states.wait(|network| current(network).is_none()).await;
        // It is known now.
        send.send(connect("Home", None)).unwrap();
        states.wait(|network| current(network) == Some(("Home", Link::Connected))).await;
    })
    .await;
}

#[tokio::test]
async fn a_wrong_password_leaves_nothing_behind() {
    with_fake(&[], async |_, send, mut states| {
        states.wait(|network| names(network).len() == 4).await;
        send.send(connect("Home", Some("wrong horse"))).unwrap();
        let network = states.wait(|network| failed(network) == Some("Home")).await;
        assert_eq!(current(&network), None);
        let is_known = |network: &Network| {
            network
                .wifi
                .iter()
                .flat_map(|wifi| &wifi.networks)
                .any(|it| it.name == "Home" && it.known)
        };
        if is_known(&network) {
            states.wait(|network| !is_known(network)).await;
        }
        send.send(connect("Home", Some("cassette"))).unwrap();
        let network = states.wait(|it| current(it) == Some(("Home", Link::Connected))).await;
        assert_eq!(failed(&network), None);
    })
    .await;
}

#[tokio::test]
async fn giving_up_leaves_no_settings() {
    with_fake(&[], async |_, send, mut states| {
        states.wait(|network| names(network).len() == 4).await;
        for other in [Request::Disconnect, connect("Café", None)] {
            send.send(connect("Home", Some("wrong"))).unwrap();
            states.wait(|network| current(network) == Some(("Home", Link::Connecting))).await;
            send.send(other).unwrap();
            let home = |network: &Network| {
                let networks = &network.wifi.as_ref().unwrap().networks;
                networks.iter().find(|network| network.name == "Home").cloned().unwrap()
            };
            states.wait(|network| !home(network).known && home(network).link == Link::None).await;
        }
    })
    .await;
}

#[tokio::test]
async fn a_new_password_for_a_known_network() {
    with_fake(&[], async |_, send, mut states| {
        states.wait(|network| names(network).len() == 4).await;
        send.send(connect("Phone", None)).unwrap();
        let network = states.wait(|network| failed(network) == Some("Phone")).await;
        // The settings were there before, so they stay.
        assert!(network.wifi.unwrap().networks[0].known);
        send.send(connect("Phone", Some("cassette"))).unwrap();
        states.wait(|network| current(network) == Some(("Phone", Link::Connected))).await;
    })
    .await;
}

#[tokio::test]
async fn turned_off_and_on_again() {
    with_fake(&[], async |_, send, mut states| {
        states.wait(|network| names(network).len() == 4).await;
        send.send(Request::Enable(false)).unwrap();
        let network = states.wait(|it| !it.wifi.as_ref().unwrap().enabled).await;
        assert!(names(&network).is_empty());
        send.send(Request::Enable(true)).unwrap();
        states.wait(|network| names(network).len() == 4).await;
    })
    .await;
}

#[tokio::test]
async fn a_cable_and_no_adapter() {
    with_fake(&["--parameters", r#"{"empty": true}"#], async |bus, _send, mut states| {
        states.expect(Some(Network { wired: false, wifi: None })).await;
        let control = bus.connect().await;
        let mock = Proxy::new(&control, SERVICE, MANAGER, "org.freedesktop.DBus.Mock").await;
        let device = ("cable", "eth0", 100_i32);
        mock.unwrap().call_method("AddEthernetDevice", &device).await.unwrap();
        states.expect(Some(Network { wired: true, wifi: None })).await;
    })
    .await;
}

#[test]
fn kinds_of_security() {
    assert_eq!(security(0, 0), (Security::Open, ""));
    assert_eq!(security(1, 0x188), (Security::Password, "wpa-psk"));
    assert_eq!(security(1, 0x588), (Security::Password, "wpa-psk"));
    assert_eq!(security(1, 0x488), (Security::Password, "sae"));
    assert_eq!(security(0, 0x888), (Security::Open, "owe"));
    assert_eq!(security(1, 0x288), (Security::Other, ""));
    assert_eq!(security(1, 0), (Security::Other, ""));
}

#[test]
fn passwords_are_not_printed() {
    assert!(!format!("{:?}", connect("Home", Some("secret"))).contains("secret"));
}
