//! What the dongle is: firmware, board, last reset, label, counters (DEV-2).

use portwright_api::BoardVariant;
use sw_tree::live::{Model, Plan};
use sw_tree::typed::{Device, Value};
use wire_weaver::call::Error;

/// What the dongle last said.
#[derive(Debug, Clone, Default)]
pub struct Info {
    /// The board's variant.
    pub variant: Option<BoardVariant>,
}

impl Model for Info {
    async fn plan(_device: &Device) -> Result<Plan, Error> {
        Ok(Plan::new().read("device.variant"))
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        if value.name == "device.variant" {
            self.variant = Some(value.read()?);
        }
        Ok(())
    }
}
