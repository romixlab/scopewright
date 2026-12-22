//! The channels of an analog-to-digital converter: names, units and ranges (ADC-1).

use sw_tree::live::{Model, Plan};
use sw_tree::typed::{Device, Value};
use wire_weaver::call::Error;
use ww_adc::AdcCapabilitiesOwned;

/// What the converter last said.
#[derive(Debug, Clone, Default)]
pub struct Channels {
    /// The channels it has.
    pub capabilities: Option<AdcCapabilitiesOwned>,
}

impl Model for Channels {
    async fn plan(_device: &Device) -> Result<Plan, Error> {
        Ok(Plan::new().call("adc.capabilities"))
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        if value.name == "adc.capabilities" {
            self.capabilities = Some(value.read()?);
        }
        Ok(())
    }
}
