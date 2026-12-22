//! The log of a device as a panel shows it (LOG-1).

use sw_tree::live::{Model, Plan};
use sw_tree::typed::{Device, Value};
use wire_weaver::call::Error;
use ww_log::DefmtInfoOwned;

/// What the device last said.
#[derive(Debug, Clone, Default)]
pub struct Log {
    /// Which firmware the frames belong to and how they are encoded.
    pub defmt: Option<DefmtInfoOwned>,
}

impl Model for Log {
    async fn plan(_device: &Device) -> Result<Plan, Error> {
        Ok(Plan::new().read("device.log.defmt"))
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        if value.name == "device.log.defmt" {
            self.defmt = Some(value.read()?);
        }
        Ok(())
    }
}
