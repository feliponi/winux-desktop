//! The battery, as UPower sums it up.

use std::collections::HashMap;

use zbus::{
    Connection, MatchRule, OwnedVariant, fdo::PropertiesProxy, message::Type, names::InterfaceName,
};

use crate::{service, signals::Signals};

const SERVICE: &str = "org.freedesktop.UPower";
/// Stands for all batteries of the computer together.
const DEVICE: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
const INTERFACE: InterfaceName<'_> =
    InterfaceName::from_static_str_unchecked("org.freedesktop.UPower.Device");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    /// Connected to power, whether or not it is charging at the moment.
    pub plugged: bool,
}

pub async fn follow(bus: &Connection, report: impl Fn(Option<Battery>)) -> zbus::Result<()> {
    service::follow(bus, SERVICE, |battery| report(battery.flatten()), watch).await
}

async fn watch(bus: &Connection, report: &dyn Fn(Option<Battery>)) -> zbus::Result<()> {
    let device = PropertiesProxy::builder(bus).destination(SERVICE).path(DEVICE).build().await?;
    let rule = MatchRule::builder().msg_type(Type::Signal).sender(SERVICE).path(DEVICE).build()?;
    let mut changes = Signals::listen(bus, rule, |_| Some(())).await?;
    let mut last = None;
    loop {
        // The signal need not contain the new values, so ask for them.
        let battery = battery(&device.get_all(INTERFACE).await?);
        // UPower also announces changes in energy, voltage and so on.
        if last != Some(battery) {
            last = Some(battery);
            report(battery);
        }
        if changes.next().await.is_none() {
            return Ok(());
        }
    }
}

fn battery(properties: &HashMap<String, OwnedVariant>) -> Option<Battery> {
    const BATTERY: u32 = 2;
    const CHARGING: u32 = 1;
    const FULL: u32 = 4;
    // Connected, but waiting, often to spare the battery.
    const PENDING_CHARGE: u32 = 5;
    let number = |name| properties.get(name).and_then(|value| u32::try_from(value).ok());
    let present = properties.get("IsPresent").and_then(|value| bool::try_from(value).ok())?;
    let percent = properties.get("Percentage").and_then(|value| f64::try_from(value).ok())?;
    (present && number("Type") == Some(BATTERY)).then(|| Battery {
        percent: percent.round().clamp(0.0, 100.0) as u8,
        plugged: matches!(number("State"), Some(CHARGING | FULL | PENDING_CHARGE)),
    })
}

#[cfg(test)]
mod tests {
    use zbus::Proxy;

    use super::*;
    use crate::testing::{Bus, States, beside};

    /// Changes the fake battery as UPower would.
    async fn set(mock: &Proxy<'_>, state: u32, percent: f64, present: bool) {
        // Kind, state, percentage, three energies, two times, present, icon and warning level.
        let all = (2_u32, state, percent, 0.0, 0.0, 0.0, 0_i64, 0_i64, present, "", 1_u32);
        mock.call_method("SetupDisplayDevice", &all).await.unwrap();
    }

    #[tokio::test]
    async fn follows_the_charge_and_the_cable() {
        let bus = Bus::new();
        let connection = bus.connect().await;
        let follow = async |report: &dyn Fn(Option<Battery>)| follow(&connection, report).await;
        beside(follow, async |mut states: States<Battery>| {
            let _upower = bus.mock(&["--template", "upower"]);
            // The fake starts without a battery, like a desktop computer.
            states.expect(None).await;
            let control = bus.connect().await;
            let mock = Proxy::new(
                &control,
                SERVICE,
                "/org/freedesktop/UPower",
                "org.freedesktop.DBus.Mock",
            );
            let mock = mock.await.unwrap();
            set(&mock, 2, 79.6, true).await;
            states.expect(Some(Battery { percent: 80, plugged: false })).await;
            set(&mock, 1, 81.0, true).await;
            states.expect(Some(Battery { percent: 81, plugged: true })).await;
            set(&mock, 0, 0.0, false).await;
            states.expect(None).await;
        })
        .await;
    }
}
