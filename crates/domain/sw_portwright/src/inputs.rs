//! The button, the switch, the hub and the SWD session (TL-2).

use portwright_api::ButtonState;
use sw_tree::live::{Model, Plan};
use sw_tree::typed::{Device, Value};
use wire_weaver::call::Error;
use ww_si::Millis;

/// The shortest time between two values of one property.
const CHANGES_MIN: Millis<u32> = Millis::new(50);

/// What the inputs last said.
#[derive(Debug, Clone, Default)]
pub struct Inputs {
    /// The button.
    pub button: Option<ButtonState>,
}

impl Model for Inputs {
    async fn plan(_device: &Device) -> Result<Plan, Error> {
        Ok(Plan::new().follow("inputs", &["button"], CHANGES_MIN))
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        if value.name == "inputs.button" {
            self.button = Some(value.read()?);
        }
        Ok(())
    }
}
