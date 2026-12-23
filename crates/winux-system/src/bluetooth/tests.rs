use std::fs;

use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use zbus::{fdo::ObjectManager, interface};

use super::*;
use crate::testing::{Bus, States, beside};

const FAKE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fake_bluez.py");

async fn with_bus(
    switch: &Path,
    steps: impl AsyncFnOnce(&Bus, UnboundedSender<Request>, States<Bluetooth>),
) {
    let bus = Bus::new();
    let connection = bus.connect().await;
    let (send, mut requests) = unbounded_channel();
    let requests = Mutex::new(&mut requests);
    let follow = async |report: &dyn Fn(Option<Bluetooth>)| {
        follow(&connection, switch, *requests.lock().await, report).await
    };
    beside(follow, async |states| steps(&bus, send, states).await).await;
}

fn find<'a>(bluetooth: &'a Bluetooth, name: &str) -> &'a Device {
    bluetooth.devices.iter().find(|device| device.name == name).unwrap()
}

#[tokio::test]
async fn connects_and_disconnects_paired_devices() {
    with_bus(Path::new("/nonexistent"), async |bus, send, mut states| {
        let _service = bus.mock(&["--template", FAKE]);
        let all =
            |it: &Bluetooth| it.devices.len() == 3 && find(it, "Mouse").link == Link::Connected;
        let bluetooth = states.wait(all).await;
        let names: Vec<_> = bluetooth.devices.iter().map(|device| device.name.as_str()).collect();
        assert_eq!(names, ["Headphones", "Mouse", "Speaker"]);
        assert!(bluetooth.enabled);

        let id = |name| find(&bluetooth, name).id.clone();
        send.send(Request::Connect(id("Headphones"))).unwrap();
        states.wait(|it| find(it, "Headphones").link == Link::Connecting).await;
        states.wait(|it| find(it, "Headphones").link == Link::Connected).await;
        send.send(Request::Disconnect(id("Mouse"))).unwrap();
        states.wait(|it| find(it, "Mouse").link == Link::None).await;

        send.send(Request::Connect(id("Speaker"))).unwrap();
        let after = states.wait(|it| find(it, "Speaker").failed).await;
        assert_eq!(find(&after, "Speaker").link, Link::None);
        send.send(Request::Connect(id("Speaker"))).unwrap();
        let again = states.wait(|it| find(it, "Speaker").link == Link::Connecting).await;
        assert!(!find(&again, "Speaker").failed);
        // Whoever gives up has not failed.
        send.send(Request::Disconnect(id("Speaker"))).unwrap();
        let after = states.wait(|it| find(it, "Speaker").link == Link::None).await;
        assert!(!find(&after, "Speaker").failed);

        send.send(Request::Enable(false)).unwrap();
        let off = states.wait(|it| !it.enabled).await;
        assert!(off.devices.iter().all(|it| it.link == Link::None && !it.failed));
        assert_eq!(off.devices.len(), 3);
        send.send(Request::Enable(true)).unwrap();
        states.wait(|it| it.enabled).await;
    })
    .await;
}

/// Can only be turned on after something was written to the file.
struct Blocked(PathBuf, bool);

#[interface(name = "org.bluez.Adapter1")]
impl Blocked {
    #[zbus(property)]
    fn powered(&self) -> bool {
        self.1
    }

    #[zbus(property)]
    fn set_powered(&mut self, powered: bool) -> zbus::fdo::Result<()> {
        if fs::read(&self.0).unwrap() != [0, 0, 0, 0, 2, 3, 0, 0] {
            return Err(zbus::fdo::Error::Failed("blocked".into()));
        }
        self.1 = powered;
        Ok(())
    }
}

#[tokio::test]
async fn an_adapter_may_come_late_and_be_blocked() {
    let switch = std::env::temp_dir().join(format!("winux-rfkill-{}", std::process::id()));
    fs::write(&switch, "").unwrap();
    with_bus(&switch, async |bus, send, mut states| {
        let service = bus.serve("org.bluez", "/", ObjectManager).await;
        states.expect(None).await;
        let adapter = Blocked(switch.clone(), false);
        service.object_server().at("/org/bluez/hci0", adapter).await.unwrap();
        states.expect(Some(Bluetooth { enabled: false, devices: Vec::new() })).await;
        send.send(Request::Enable(true)).unwrap();
        states.expect(Some(Bluetooth { enabled: true, devices: Vec::new() })).await;
    })
    .await;
    fs::remove_file(switch).unwrap();
}
