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

/// Why the web build updates no device: a browser shows the version only.
pub const ELSEWHERE: &str = "The desktop app does the update.";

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

    /// Why this app cannot update the device; `None` when it can. `cannot` is why the session updates none, as
    /// `firmware.status` tells it.
    pub fn why_not<'a>(&self, cannot: Option<&'a str>) -> Option<&'a str> {
        if cfg!(target_arch = "wasm32") {
            Some(ELSEWHERE)
        } else if self.has_no_bootloader() {
            Some("This firmware cannot restart into its bootloader.")
        } else {
            cannot
        }
    }

    /// `plan` with what this reads of the device, for a model that holds a [Firmware] among others.
    #[must_use]
    pub fn wanted(plan: Plan) -> Plan {
        plan.call(NODE).read(SUMMARY)
    }
}

impl Model for Firmware {
    async fn plan(_device: &Device) -> Result<Plan, Error> {
        Ok(Self::wanted(Plan::new()))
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
    fn a_session_that_updates_nothing_says_why() {
        assert_eq!(Firmware::default().why_not(Some("no updater")), Some("no updater"));
        assert_eq!(Firmware::default().why_not(None), None);
    }

    #[test]
    fn a_value_of_another_type_is_an_error() {
        let wrong = Value::of(SUMMARY, None, &7_u8).expect("a byte");
        let mut firmware = Firmware::default();
        assert!(firmware.take(&wrong).is_err());
        assert!(firmware.version().is_none());
    }
}
