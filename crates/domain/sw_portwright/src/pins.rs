//! Who drives the pins: the plug's data and SBU lines, the header, the level of the I/O (PWR-3).

use portwright_api::SbuFunction;
use sw_tree::live::{Model, Plan};
use sw_tree::typed::{Device, Value};
use wire_weaver::call::Error;
use ww_si::Millis;

/// The shortest time between two values of one property.
const CHANGES_MIN: Millis<u32> = Millis::new(50);

/// What the pins last said.
#[derive(Debug, Clone, Default)]
pub struct Pins {
    /// Who has the SBU lines.
    pub sbu: Option<SbuFunction>,
}

impl Model for Pins {
    async fn plan(_device: &Device) -> Result<Plan, Error> {
        Ok(Plan::new().follow("sbu", &["function"], CHANGES_MIN))
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        if value.name == "sbu.function" {
            self.sbu = Some(value.read()?);
        }
        Ok(())
    }
}
