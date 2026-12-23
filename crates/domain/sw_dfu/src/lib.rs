//! Firmware update: what a device says of its firmware, and the steps of an update, each with what it left behind.
//!
//! A Portwright takes no image over its API: it restarts into the bootloader of its chip, and the image goes over USB
//! DFU from the PC. [FirmwareUpdater] is what a kind of device needs for that; the crate that has one submits it as a
//! [Linked]. [update] takes one device through the four [Step]s, [update_all] several, one after another.

pub mod failure;
pub mod node;
pub mod run;
pub mod updater;

pub use failure::{Cause, Failure, Flash, Refusal, Step};
pub use node::Firmware;
pub use run::{Progress, Run, Stage, Target, update, update_all};
pub use updater::{FirmwareUpdater, Linked, Release, linked, version_text};
// the version of a firmware, as the device and a release name it
pub use ww_firmware_info::VersionOwned;
