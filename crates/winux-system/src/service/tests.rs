use std::{
    cell::Cell,
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
};

use tokio::{
    sync::mpsc::{UnboundedReceiver, unbounded_channel},
    time::timeout,
};
use zbus::{connection::Builder, interface, proxy};

use super::*;

const NAME: &str = "org.winux.Test";

/// A message bus for one test alone, so that nothing on this computer is touched.
struct Bus {
    daemon: Child,
    address: String,
}

impl Bus {
    fn new() -> Self {
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--nopidfile", "--print-address"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("the tests need dbus-daemon");
        let mut address = String::new();
        BufReader::new(daemon.stdout.take().unwrap()).read_line(&mut address).unwrap();
        Self { daemon, address: address.trim().into() }
    }

    async fn connect(&self) -> Connection {
        Builder::address(self.address.as_str()).build().await.unwrap()
    }

    /// Starts the fake service. It ends when the connection is closed.
    async fn serve(&self, level: u32) -> Connection {
        Builder::address(self.address.as_str())
            .serve_at("/test", Fake { level })
            .name(NAME)
            .build()
            .await
            .unwrap()
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

struct Fake {
    level: u32,
}

#[interface(name = "org.winux.Test")]
impl Fake {
    #[zbus(property)]
    fn level(&self) -> u32 {
        self.level
    }
}

#[proxy(interface = "org.winux.Test", default_service = "org.winux.Test", default_path = "/test")]
trait Test {
    #[zbus(property)]
    fn level(&self) -> zbus::Result<u32>;
}

async fn watch_level(bus: &Connection, report: &dyn Fn(u32)) -> zbus::Result<()> {
    let proxy = TestProxy::new(bus).await?;
    let mut changes = proxy.receive_level_changed().await;
    report(proxy.level().await?);
    while let Some(change) = changes.next().await {
        report(change.get().await?);
    }
    Ok(())
}

/// Waits for a state, skipping others: the same one may be reported more than once.
async fn expect(states: &mut UnboundedReceiver<Option<u32>>, wanted: Option<u32>) {
    let wait = async { while states.recv().await.expect("still following") != wanted {} };
    timeout(Duration::from_secs(10), wait).await.unwrap_or_else(|_| panic!("no {wanted:?}"));
}

/// Runs `follow` beside the steps of a test.
async fn beside(
    bus: &Bus,
    watch: impl AsyncFn(&Connection, &dyn Fn(u32)) -> zbus::Result<()>,
    steps: impl AsyncFnOnce(UnboundedReceiver<Option<u32>>),
) {
    let (send, states) = unbounded_channel();
    let connection = bus.connect().await;
    let report = move |state| {
        let _ = send.send(state);
    };
    tokio::select! {
        result = follow(&connection, NAME, report, watch) => panic!("ended early: {result:?}"),
        () = steps(states) => {}
    }
}

#[tokio::test]
async fn a_service_may_start_late_change_and_come_back() {
    let bus = Bus::new();
    beside(&bus, watch_level, async |mut states| {
        // Nothing to report as long as the service is missing.
        assert!(timeout(Duration::from_millis(300), states.recv()).await.is_err());
        let service = bus.serve(1).await;
        expect(&mut states, Some(1)).await;

        let fake = service.object_server().interface::<_, Fake>("/test").await.unwrap();
        fake.get_mut().await.level = 2;
        fake.get().await.level_changed(fake.signal_emitter()).await.unwrap();
        expect(&mut states, Some(2)).await;

        drop(fake);
        service.close().await.unwrap();
        expect(&mut states, None).await;
        let _service = bus.serve(3).await;
        expect(&mut states, Some(3)).await;
    })
    .await;
}

#[tokio::test]
async fn a_service_with_an_error_is_asked_again_after_a_pause() {
    let bus = Bus::new();
    let _service = bus.serve(7).await;
    let tries = Cell::new(0);
    let watch = async |bus: &Connection, report: &dyn Fn(u32)| {
        tries.set(tries.get() + 1);
        if tries.get() == 1 {
            return Err(zbus::Error::Failure("not ready".into()));
        }
        watch_level(bus, report).await
    };
    let start = Instant::now();
    beside(&bus, watch, async |mut states| expect(&mut states, Some(7)).await).await;
    assert_eq!(tries.get(), 2);
    assert!(start.elapsed() >= SHORTEST_PAUSE);
}

#[tokio::test]
async fn following_ends_with_the_bus() {
    let mut bus = Bus::new();
    let _service = bus.serve(1).await;
    let connection = bus.connect().await;
    bus.daemon.kill().unwrap();
    let following = follow(&connection, NAME, |_| {}, watch_level);
    assert!(timeout(Duration::from_secs(10), following).await.is_ok());
}
