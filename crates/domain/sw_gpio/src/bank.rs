//! A GPIO bank as a panel shows it (GPIO-1). A device can have several: the panel's one is at [Device::path].

use sw_tree::live::{Model, Plan};
use sw_tree::typed::{Device, Value};
use wire_weaver::call::Error;
use ww_gpio::BankCapabilitiesOwned;

/// What the bank last said.
#[derive(Debug, Clone, Default)]
pub struct Bank {
    /// Its name: `header`.
    pub name: Option<String>,
    /// What the whole bank can do.
    pub capabilities: Option<BankCapabilitiesOwned>,
}

impl Model for Bank {
    async fn plan(device: &Device) -> Result<Plan, Error> {
        Ok(Plan::new().call(format!("{}.name", device.path())).call(format!("{}.capabilities", device.path())))
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        match value.element("gpio") {
            Some((_, "name")) => self.name = Some(value.read()?),
            Some((_, "capabilities")) => self.capabilities = Some(value.read()?),
            _ => {}
        }
        Ok(())
    }
}
