//! What a device says of its own firmware (DEV-4).

use sw_tree::live::{Model, Plan};
use sw_tree::typed::{Device, Value};
use wire_weaver::call::Error;
use ww_dfu::NodeInfoOwned;

/// What the device last said.
#[derive(Debug, Clone, Default)]
pub struct Firmware {
    /// The running image and how the device takes a new one.
    pub node: Option<NodeInfoOwned>,
}

impl Model for Firmware {
    async fn plan(_device: &Device) -> Result<Plan, Error> {
        Ok(Plan::new().call("device.dfu.node.node"))
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        if value.name == "device.dfu.node.node" {
            self.node = Some(value.read()?);
        }
        Ok(())
    }
}
