//! What a tile follows of its dongle.

use super::Console;
use sw_dfu::Firmware;
use sw_portwright::power::Power;
use sw_tree::live::{Model, Plan};
use sw_tree::typed::{Device, Value};
use wire_weaver::call::Error;
use ww_si::Millis;
use ww_uart::RxChunkOwned;

/// What the console of the plug sends.
const CONSOLE: &str = "uart[0].rx";
/// The shortest time between two values of a tile in view, and the longest between two readings of its meter.
const NEAR: (Millis<u32>, Millis<u32>) = (Millis::new(50), Millis::new(500));
/// The same for a tile out of view.
const FAR: (Millis<u32>, Millis<u32>) = (Millis::new(1_000), Millis::new(4_000));

/// What a tile shows of its dongle.
#[derive(Debug, Clone, Default)]
pub struct Glance {
    /// The plug's switch and the meter.
    pub power: Power,
    /// The firmware that runs.
    pub firmware: Firmware,
    /// The last line of the plug's UART.
    pub console: Console,
}

/// The switch, the meter and the firmware, at the pace of `times`.
fn followed(times: (Millis<u32>, Millis<u32>)) -> Plan {
    let plan = Plan::new()
        .follow("plug", &["vbus", "vbus_mode"], times.0)
        .follow("plug.pd", &["source"], times.0)
        .follow_beating("meter", &["reading"], times);
    Firmware::wanted(plan)
}

impl Model for Glance {
    async fn plan(_device: &Device) -> Result<Plan, Error> {
        Ok(followed(NEAR).open(CONSOLE))
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        if value.name == CONSOLE {
            let chunk: RxChunkOwned = value.read()?;
            self.console.take(&chunk.bytes);
            return Ok(());
        }
        self.firmware.take(value)?;
        self.power.take(value)
    }
}

/// [Glance] of a tile out of view: what the counts and the buttons for all need, about once a second and without the
/// console.
#[derive(Debug, Clone, Default)]
pub struct Distant(Glance);

impl Model for Distant {
    async fn plan(_device: &Device) -> Result<Plan, Error> {
        Ok(followed(FAR))
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        self.0.take(value)
    }
}
