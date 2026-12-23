//! What a device says of its firmware (DEV-4).

use sw_tree::live::{Model, Plan};
use sw_tree::typed::{Device, Value};
use wire_weaver::call::Error;
use ww_dfu::NodeInfoOwned;
use ww_firmware_info::{FirmwareSummaryOwned, VersionOwned};

/// How the device takes a new image.
const NODE: &str = "device.dfu.node.node";
/// The name, version and build of the running firmware.
const SUMMARY: &str = "device.firmware.FIRMWARE";

/// The firmware of a device as it tells it.
///
/// A Portwright's node names no image, its images carry no descriptor. The running version is in the summary.
#[derive(Debug, Clone, Default)]
pub struct Firmware {
    /// How the device takes a new image.
    pub node: Option<NodeInfoOwned>,
    /// The firmware that runs.
    pub summary: Option<FirmwareSummaryOwned>,
}

impl Firmware {
    /// The version that runs; `None` until the device said it.
    pub fn version(&self) -> Option<&VersionOwned> {
        self.summary.as_ref().map(|summary| &summary.version)
    }

    /// Whether the device said that it cannot restart into its bootloader.
    pub fn has_no_bootloader(&self) -> bool {
        self.node.as_ref().is_some_and(|node| !node.offers.boot_control)
    }
}

impl Model for Firmware {
    async fn plan(_device: &Device) -> Result<Plan, Error> {
        Ok(Plan::new().call(NODE).read(SUMMARY))
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        match value.name.as_str() {
            NODE => self.node = Some(value.read()?),
            SUMMARY => self.summary = Some(value.read()?),
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_known_before_the_device_said_it() {
        let firmware = Firmware::default();
        assert!(firmware.version().is_none());
        assert!(!firmware.has_no_bootloader());
    }

    #[test]
    fn a_value_of_another_type_is_an_error() {
        let wrong = Value::of(SUMMARY, None, &7_u8).expect("a byte");
        let mut firmware = Firmware::default();
        assert!(firmware.take(&wrong).is_err());
        assert!(firmware.version().is_none());
    }
}
