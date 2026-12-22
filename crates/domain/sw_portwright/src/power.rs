//! The power switches: VBUS of the plug and of the header, the relay (PWR-1).

use portwright_api::VbusState;
use sw_tree::live::{Model, Plan};
use sw_tree::typed::{Device, Value};
use wire_weaver::call::Error;
use ww_si::Millis;

/// The shortest time between two values of one property.
const CHANGES_MIN: Millis<u32> = Millis::new(50);

/// What the power switches last said.
#[derive(Debug, Clone, Default)]
pub struct Power {
    /// Whether the plug has VBUS.
    pub vbus: Option<VbusState>,
}

impl Model for Power {
    async fn plan(_device: &Device) -> Result<Plan, Error> {
        Ok(Plan::new().follow("plug", &["vbus"], CHANGES_MIN))
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        if value.name == "plug.vbus" {
            self.vbus = Some(value.read()?);
        }
        Ok(())
    }
}
