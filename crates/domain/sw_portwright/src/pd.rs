//! USB Power Delivery of the plug: what it offers and the contract in force (PWR-4).

use portwright_api::PdState;
use sw_tree::live::{Model, Plan};
use sw_tree::typed::{Device, Value};
use wire_weaver::call::Error;
use ww_si::Millis;

/// The shortest time between two values of one property.
const CHANGES_MIN: Millis<u32> = Millis::new(50);

/// What the plug's USB PD port last said.
#[derive(Debug, Clone, Default)]
pub struct Pd {
    /// Where the negotiation stands.
    pub state: Option<PdState>,
}

impl Model for Pd {
    async fn plan(_device: &Device) -> Result<Plan, Error> {
        Ok(Plan::new().follow("plug.pd", &["state"], CHANGES_MIN))
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        if value.name == "plug.pd.state" {
            self.state = Some(value.read()?);
        }
        Ok(())
    }
}
