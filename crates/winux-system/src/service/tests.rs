use std::{cell::Cell, time::Duration};

use tokio::time::timeout;
use zbus::{interface, proxy};

use super::*;
use crate::testing::{Bus, States};

const NAME: &str = "org.winux.Test";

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

async fn serve(bus: &Bus, level: u32) -> Connection {
    bus.serve(NAME, "/test", Fake { level }).await
}

/// Runs `follow` beside the steps of a test.
async fn beside(
    bus: &Bus,
    watch: impl AsyncFn(&Connection, &dyn Fn(u32)) -> zbus::Result<()>,
    steps: impl AsyncFnOnce(States<u32>),
) {
    let connection = bus.connect().await;
    let follow =
        async |report: &dyn Fn(Option<u32>)| follow(&connection, NAME, report, &watch).await;
    crate::testing::beside(follow, steps).await;
}

#[tokio::test]
async fn a_service_may_start_late_change_and_come_back() {
    let bus = Bus::new();
    beside(&bus, watch_level, async |mut states| {
        // Nothing to report as long as the service is missing.
        assert!(timeout(Duration::from_millis(300), states.0.recv()).await.is_err());
        let service = serve(&bus, 1).await;
        states.expect(Some(1)).await;

        let fake = service.object_server().interface::<_, Fake>("/test").await.unwrap();
        fake.get_mut().await.level = 2;
        fake.get().await.level_changed(fake.signal_emitter()).await.unwrap();
        states.expect(Some(2)).await;

        drop(fake);
        service.close().await.unwrap();
        states.expect(None).await;
        let _service = serve(&bus, 3).await;
        states.expect(Some(3)).await;
    })
    .await;
}

#[tokio::test]
async fn a_service_with_an_error_is_asked_again_after_a_pause() {
    let bus = Bus::new();
    let _service = serve(&bus, 7).await;
    let tries = Cell::new(0);
    let watch = async |bus: &Connection, report: &dyn Fn(u32)| {
        tries.set(tries.get() + 1);
        if tries.get() == 1 {
            return Err(zbus::Error::Failure("not ready".into()));
        }
        watch_level(bus, report).await
    };
    let start = Instant::now();
    beside(&bus, watch, async |mut states| states.expect(Some(7)).await).await;
    assert_eq!(tries.get(), 2);
    assert!(start.elapsed() >= crate::pause::SHORTEST);
}

#[tokio::test]
async fn following_ends_with_the_bus() {
    let mut bus = Bus::new();
    let _service = serve(&bus, 1).await;
    let connection = bus.connect().await;
    bus.daemon.0.kill().unwrap();
    let following = follow(&connection, NAME, |_| {}, watch_level);
    assert!(timeout(Duration::from_secs(10), following).await.is_ok());
}
