//! What the dongle keeps over a power cycle (DEV-3).

use portwright_api::VbusMode;
use sw_tree::live::{Model, Plan};
use sw_tree::typed::{Device, Value};
use wire_weaver::call::Error;

/// What the settings last said.
#[derive(Debug, Clone, Default)]
pub struct Settings {
    /// The plug's VBUS after a power-up.
    pub plug_vbus_at_boot: Option<VbusMode>,
}

impl Model for Settings {
    async fn plan(_device: &Device) -> Result<Plan, Error> {
        Ok(Plan::new().read("device.settings.plug_vbus_at_boot"))
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        if value.name == "device.settings.plug_vbus_at_boot" {
            self.plug_vbus_at_boot = Some(value.read()?);
        }
        Ok(())
    }
}
